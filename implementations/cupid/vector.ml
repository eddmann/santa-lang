(* Persistent list storage. Joining two AVL trees only rebuilds their inner
   spines. Dropping an item and appending to an accumulator are logarithmic. *)
type 'a t =
  | Empty
  | One of 'a
  | Leaf of 'a array
  | Fill of int * 'a
  | Page of int * int * (int -> 'a)
  | Join of int * int * 'a t * 'a t

let empty=Empty
let singleton x=One x
let width=32
let make n x =
  if n<0 then invalid_arg "vector size" else
  if n=0 then Empty else if n=1 then One x else Fill(n,x)
let uniform = function Fill(_,x) | One x -> Some x | _ -> None
(* The owner of each sealed page supplies a pure decoder. A slice retains
   at most one extra page at each end, never the original page table. *)
let page n f =
  if n<=0 || n>1024 then invalid_arg "vector page size";
  Page(0,n,f)
let length = function
  | Empty -> 0 | One _ -> 1 | Leaf a -> Array.length a
  | Fill(n,_) | Page(_,n,_) | Join(n,_,_,_) -> n
let height = function Empty -> 0 | One _ | Leaf _ | Fill _ | Page _ -> 1 | Join(_,h,_,_) -> h
let node a b = match a,b with
  | Empty,x | x,Empty -> x
  | _ ->
      let n=length a + length b in
      if n<0 then raise Out_of_memory;
      Join(n,1 + max (height a) (height b),a,b)

let balance a b = match a,b with
  | Join(_,_,x,y),_ when height a>height b+1 ->
      (match y with
       | Join(_,_,u,v) when height y>height x -> node (node x u) (node v b)
       | _ -> node x (node y b))
  | _,Join(_,_,x,y) when height b>height a+1 ->
      (match x with
       | Join(_,_,u,v) when height x>height y -> node (node a u) (node v y)
       | _ -> node (node a x) y)
  | _ -> node a b

(* Leaves are immutable once published. Pack especially the two common
   concatenations [x] + xs and xs + [x], without flattening shared trees. *)
let rec push tree x = match tree with
  | Empty -> One x
  | One y -> Leaf [|y;x|]
  | Leaf a when Array.length a<width ->
      let n=Array.length a in
      let b=Array.make (n+1) x in Array.blit a 0 b 0 n; Leaf b
  | Leaf _ | Fill _ | Page _ -> node tree (One x)
  | Join(_,_,l,r) -> balance l (push r x)

let rec prepend x = function
  | Empty -> One x
  | One y -> Leaf [|x;y|]
  | Leaf a when Array.length a<width ->
      let n=Array.length a in
      let b=Array.make (n+1) x in Array.blit a 0 b 1 n; Leaf b
  | (Leaf _ | Fill _ | Page _) as tree -> node (One x) tree
  | Join(_,_,l,r) -> balance (prepend x l) r

let rec append a b = match a,b with
  | Empty,v | v,Empty -> v
  | _,One x -> push a x
  | One x,_ -> prepend x b
  | Leaf x,Leaf y when Array.length x+Array.length y<=width -> Leaf(Array.append x y)
  | Join(_,_,x,y),_ when height a>height b+1 -> balance x (append y b)
  | _,Join(_,_,x,y) when height b>height a+1 -> balance (append a x) y
  | _ -> node a b

let block a i n =
  if n=0 then Empty else if n=1 then One a.(i) else Leaf(Array.sub a i n)

let of_array a =
  Memory.room_for (Array.length a) 1;
  let rec build i n =
    if n<=width then block a i n
    else let k=n/2 in node (build i k) (build (i+k) (n-k))
  in build 0 (Array.length a)

let of_list = function
  | [] -> Empty | [x] -> One x
  | xs ->
      let a=Array.of_list xs in
      if Array.length a<=width then Leaf a else of_array a

let rec get tree i = match tree with
  | Join(_,_,l,r) -> if i<length l then get l i else get r (i-length l)
  | Leaf a -> a.(i)
  | One x when i=0 -> x
  | Fill(n,x) when i>=0 && i<n -> x
  | Page(start,n,f) when i>=0 && i<n -> f (start+i)
  | _ -> invalid_arg "vector index"

let rec slice tree lo hi =
  if lo>=hi || hi<=0 || lo>=length tree then Empty
  else if lo<=0 && hi>=length tree then tree
  else match tree with
    | Join(_,_,l,r) ->
        append (slice l lo hi) (slice r (lo-length l) (hi-length l))
    | Leaf a ->
        let i=max 0 lo in block a i (min hi (Array.length a)-i)
    | Fill(n,x) -> make (min n hi - max 0 lo) x
    | Page(start,n,f) -> Page(start+max 0 lo,min n hi - max 0 lo,f)
    | _ -> tree

let rec set tree i x = match tree with
  | Join(n,h,l,r) ->
      if i<length l then (
        let v=set l i x in
        if height v=height l then Join(n,h,v,r) else append v r)
      else (
        let v=set r (i-length l) x in
        if height v=height r then Join(n,h,l,v) else append l v)
  | Leaf a -> let b=Array.copy a in b.(i)<-x; Leaf b
  | One _ when i=0 -> One x
  | (Fill(n,_) | Page(_,n,_)) when i>=0 && i<n ->
      (* Split once per edited block. The untouched regions share the
         original fill or page. Only the new leaf receives the write. *)
      let lo=i-i mod width in
      let count=min width (n-lo) in
      let a=Array.init count (fun j -> get tree (lo+j)) in
      a.(i-lo)<-x;
      append (append (slice tree 0 lo) (Leaf a)) (slice tree (lo+count) n)
  | _ -> invalid_arg "vector index"

let rec reverse = function
  | Join(n,h,l,r) -> Join(n,h,reverse r,reverse l)
  | Leaf a ->
      Memory.tick ();
      let n=Array.length a in Leaf(Array.init n (fun i -> a.(n-1-i)))
  | Page(start,n,f) -> Memory.tick (); Leaf(Array.init n (fun i -> f (start+n-1-i)))
  | v -> v

let rec iter f = function
  | Empty -> ()
  | One x -> f x
  | Leaf a -> Array.iter f a
  | Fill(n,x) -> for _=1 to n do f x done
  | Page(start,n,read) -> for i=start to start+n-1 do f (read i) done
  | Join(_,_,l,r) -> iter f l; iter f r

let to_list tree =
  Memory.room_for (length tree) 3;
  let rec loop tree acc = match tree with
    | Empty -> acc
    | One x -> x::acc
    | Leaf a -> Array.fold_right List.cons a acc
    | Fill(n,_) | Page(_,n,_) ->
        let out=ref acc in
        for i=n-1 downto 0 do out:=get tree i :: !out done;
        !out
    | Join(_,_,l,r) -> loop l (loop r acc)
  in loop tree []

let to_array = function
  | Empty -> [||]
  | v ->
      Memory.room_for (length v) 1;
      let a=Array.make (length v) (get v 0) and i=ref 0 in
      iter (fun x -> a.(!i)<-x; incr i) v; a

let equal eq a b =
  length a=length b && (
    let stack=ref [b] and block=ref Empty and i=ref 0 in
    let rec next () =
      if !i<length !block then (let x=get !block !i in incr i; x)
      else match !stack with
        | Join(_,_,l,r)::xs -> stack:=l::r::xs; next ()
        | One x::xs -> stack:=xs; x
        | (Leaf _ | Fill _ | Page _ as t)::xs -> stack:=xs; block:=t; i:=1; get t 0
        | _ -> assert false in
    let exception Unequal in
    try iter (fun x -> if not (eq x (next ())) then raise Unequal) a; true
    with Unequal -> false)

module Builder = struct
  type 'a builder = {mutable out:'a t; mutable buf:'a array; mutable n:int}
  let create out = {out;buf=[||];n=0}
  let add b x =
    if b.n=0 then b.buf<-Array.make width x else b.buf.(b.n)<-x;
    b.n<-b.n+1;
    if b.n=width then (
      Memory.tick ();
      b.out<-append b.out (Leaf b.buf);
      b.buf<-[||]; b.n<-0)
  (* Share a long vector instead of copying its items. *)
  let splice b xs =
    if length xs<=width then iter (add b) xs
    else (b.out<-append (append b.out (block b.buf 0 b.n)) xs; b.buf<-[||]; b.n<-0)
  (* A partial buffer stays private even if the builder is used again. *)
  let finish b = append b.out (block b.buf 0 b.n)
end
