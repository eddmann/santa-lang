(* Compile a closed, effect-free subset of range callbacks to native OCaml
   thunks. State is speculative until the last iteration. A failed guard
   discards it and the ordinary evaluator runs from the original arguments.
   Do not admit callbacks, escapes or arbitrary writes in this compiler. *)
open Syntax
open Value

exception Decline
let skip () = raise_notrace Decline
let require ok = if not ok then skip ()

(* Leave room for addition/subtraction and for four distinct sentinels.
   Arbitrary-precision operations outside this window use the interpreter. *)
let absent = min_int
let nil = min_int + 1
let no = min_int + 2
let yes = min_int + 3
let low = min_int / 2
let high = max_int / 2
let checked x = if x < low || x > high then skip (); x
let number x = if x < low then skip (); x
let narrow i = if not (Z.fits_int i) then skip (); checked (Z.to_int i)
let encode = function
  | Int i -> narrow i | Nil -> nil | Bool false -> no | Bool true -> yes
  | _ -> skip ()
let decode x =
  if x=nil then Nil else if x=no then Bool false else if x=yes then Bool true
  else integer x
let truthy x = x<>0 && x<>nil && x<>no
let bool b = if b then yes else no

(* Private sparse pages avoid allocating a flat table for an isolated high
   index. The journal of first insertions retains dictionary order even for
   keys with nil values. Shared pages are immutable slices of the source
   vector. No editable page can alias an input or another run. *)
type page = Unused | Shared of value V.t | Small of bytes | Wide of int array
type buffer = {
  dict:bool; mutable size:int; mutable pages:page array;
  fill:int; filled:int; source:value V.t;
  mutable keys:int array; mutable dirty:bool; mutable budget:int
}
let page_bits = 10
let page_size = 1 lsl page_bits
let limit = 1 lsl 26
(* Four int32 codes are reserved for the scalar sentinels. A collision
   with a real integer widens just this page, preserving all old entries.
   Bytes are unscanned by the OCaml GC. On a 32-bit host use word pages. *)
let smallest=Int32.to_int Int32.min_int
let largest=Int32.to_int Int32.max_int
let[@inline always] fits x = x<low || (x>smallest+3 && x<=largest)
let[@inline always] pack x = if x<low then smallest+(x-absent) else x
let[@inline always] unpack i =
  if i>smallest+3 then i else absent+(i-smallest)
let[@inline always] read page i = match page with
  | Small a -> unpack (Int32.to_int (Bytes.get_int32_ne a (4*i)))
  | Wide a -> a.(i)
  | Shared v -> if i<V.length v then encode (V.get v i) else absent
  | Unused -> assert false

(* The index grows with the highest page touched, so that preparing a loop
   does not depend on the size of an untouched List. *)
let reserve b p =
  let n=Array.length b.pages in
  if p>=n then (
    let pages=Array.make (max (p+1) (2*n)) Unused in
    Array.blit b.pages 0 pages 0 n;
    b.pages<-pages)

(* A private page costs about as much as [step_cost] ordinary edits. A loop
   that scatters its writes over more pages than its length can repay is
   cheaper in the interpreter. The memory of a page has no such bound, as one
   written slot costs a full page. A loop that runs out also starts over in
   the interpreter, which stores just the entries. *)
let step_cost = 8
let alloc b p =
  require (b.budget>0);
  b.budget<-b.budget-1;
  Memory.tick ();
  reserve b p;
  (* Only the original extent is filled. Extension gaps are always nil. *)
  let count=min page_size (b.filled-p*page_size) in
  let page=
    if Sys.word_size=64 && fits b.fill then (
      let a=Bytes.create (4*page_size) in
      let initial=pack b.fill and padding=pack absent in
      for i=0 to page_size-1 do
        Bytes.set_int32_ne a (i*4) (Int32.of_int (if i<count then initial else padding))
      done;
      Small a)
    else (
      let page=Array.make page_size (if count=page_size then b.fill else absent) in
      if count>0 && count<page_size then Array.fill page 0 count b.fill;
      Wide page) in
  b.pages.(p)<-page; page

let write b p page j v =
  match page with
  | Small a when fits v -> Bytes.set_int32_ne a (4*j) (Int32.of_int (pack v))
  | Wide a -> a.(j)<-v
  | Small _ ->
      let a=Array.init page_size (read page) in
      a.(j)<-v; b.pages.(p)<-Wide a
  | Shared _ | Unused -> assert false

(* Resolve a slice once per touched page. Decoding a non-scalar value
   declines the speculative loop without committing any of its writes. *)
let borrow b p =
  let lo=p*page_size in
  let page=Shared (V.slice b.source lo (lo+page_size)) in
  reserve b p; b.pages.(p)<-page; page

let writable b p =
  let lo=p*page_size in
  if lo>=V.length b.source then alloc b p else (
    let source=match if p<Array.length b.pages then b.pages.(p) else Unused with
      | Shared v -> v | _ -> V.slice b.source lo (lo+page_size) in
    ignore (alloc b p);
    let index=ref 0 in
    V.iter (fun x ->
      write b p b.pages.(p) !index (encode x); incr index) source;
    b.pages.(p))

let get b i =
  let i=if i>=0 || b.dict then i else b.size+i in
  let p=i lsr page_bits in
  if i<0 then nil else
  let page=if p<Array.length b.pages then b.pages.(p) else Unused in
  let page=if page=Unused && i<V.length b.source then borrow b p else page in
  if page=Unused then (if i<b.filled then b.fill else nil)
  else
    let x=read page (i land (page_size-1)) in
    if x=absent then nil else x

let set b i v =
  let i=if i>=0 || b.dict then i else b.size+i in
  require (i>=0 && i<limit);
  let p=i lsr page_bits and j=i land (page_size-1) in
  let page=match if p<Array.length b.pages then b.pages.(p) else Unused with
    | Unused | Shared _ -> writable b p | page -> page in
  if b.dict then (
    if read page j=absent then (
      if b.size=Array.length b.keys then (
        Memory.room_for b.size 2;
        let a=Array.make (2*b.size) 0 in
        Array.blit b.keys 0 a 0 b.size; b.keys<-a);
      b.keys.(b.size)<-i;
      b.size<-b.size+1))
  else if i>=b.size then b.size<-i+1;
  write b p page j v;
  b.dirty<-true

let copy ?(budget=max_int) x =
  let dict=match x with Dictionary _ -> true | Seq _ -> false | _ -> skip () in
  let filled,fill=match x with
    | Seq v ->
        require (V.length v<=limit);
        (match V.uniform v with Some x -> V.length v,encode x | None -> 0,nil)
    | _ -> 0,nil in
  let source=match x with Seq v when filled=0 -> v | _ -> V.empty in
  let size=filled+V.length source in
  let b={dict;size;fill;filled;source;pages=[||];keys=Array.make 16 0;dirty=false;budget} in
  (match x with
   | Dictionary t -> Order.iter (fun _ (k,v) ->
       set b (number (encode k)) (encode v)) t.entries
   | Seq _ -> ()
   | _ -> assert false);
  b.dirty<-false; b

let freeze b =
  if b.dict then (
    let t=ref empty in
    for j=0 to b.size-1 do
      let k=b.keys.(j) in
      t:=insert !t (KInt (Z.of_int k)) (integer k) (decode (get b k))
    done;
    Dictionary !t)
  else (
    (* No further writes are possible after publication. Each closure holds
       one sealed array, so slicing off a page can release it immediately. *)
    let v=ref V.empty and cursor=ref 0 in
    let preserve stop =
      let lo= !cursor in
      if lo<stop then (
        let chunk,count=
          if b.filled<>0 then (
            let count=max 0 (min stop b.filled-lo) in
            V.make count (decode b.fill),count)
          else (
            let chunk=V.slice b.source lo stop in chunk,V.length chunk) in
        v:=V.append !v (V.append chunk (V.make (stop-lo-count) Nil))) in
    Array.iteri (fun p page -> match page with
      | Unused | Shared _ -> ()
      | Small _ | Wide _ ->
          let start=p*page_size in
          preserve start;
          let n=min page_size (b.size-start) in
          let chunk=V.page n (fun j ->
            let x=read page j in if x=absent then Nil else decode x) in
          v:=V.append !v chunk;
          cursor:=start+n) b.pages;
    preserve b.size;
    Seq !v)

type binding =
  | Scalar of bool * int ref
  | Collection of bool * buffer
  | Table of table
  | Library of string

let field env n = match Names.find_opt n env with Some x -> x | None -> skip ()
(* A Dictionary that costs more to copy than the loop can repay stays in its
   own index. Such a binding is read-only. *)
let find t i = match lookup t (KInt (Z.of_int i)) with Some x -> encode x | None -> nil
let reader env n = match field env n with
  | Collection(_,b) -> get b | Table t -> find t | _ -> skip ()
let library env n expected =
  match field env n with Library actual when actual=expected -> () | _ -> skip ()

(* Only simple expressions are allowed as operands. In particular, no
   mutation can occur while computing an index or an update value. *)
let rec expr ?second env param e =
  let sub=expr ?second env param in
  match e.node with
  | Lit l -> let x=encode (literal l) in fun () -> x
  | Name n -> (match field env n with Scalar (_,v) -> fun () -> !v | _ -> skip ())
  | Slot 0 -> (fun () -> !param)
  | Slot 1 -> (match second with Some v -> (fun () -> !v) | None -> skip ())
  | Block [x] -> sub x
  | Unary("-",x) -> let f=sub x in fun () -> checked (-(number (f ())))
  | Unary("!",x) -> let f=sub x in fun () -> bool (not (truthy (f ())))
  | Binary({node=Call({node=Name iter;_},
        [false,{node=Lambda([_],{node=Index({node=Name n;_},{node=Slot 0;_});_},
          {direct=true;_});_};false,seed]);_},"|>",
        {node=Call({node=Name getter;_},[false,k]);_}) ->
      (* The k-th element of an iterate over a direct indexed projection
         follows k links. No general callback or producer may be elided. *)
      library env iter "iterate";
      library env getter "get";
      let read=reader env n and start=sub seed and count=sub k in
      (fun () ->
         let x=ref (start ()) in
         let steps=number (count ()) in
         require (steps>=0);
         for _=1 to steps do x:=read (number !x) done;
         !x)
  | Binary(a,op,b) ->
      let f=sub a and g=sub b in
      (match op with
       | "??" -> fun () -> let x=f () in if x=nil then g () else x
       | "||" -> fun () -> bool (truthy (f ()) || truthy (g ()))
       | "&&" -> fun () -> bool (truthy (f ()) && truthy (g ()))
       | "==" -> fun () -> bool (f ()=g ())
       | "!=" -> fun () -> bool (f ()<>g ())
       | "+" -> fun () -> checked (number (f ()) + number (g ()))
       | "-" -> fun () -> checked (number (f ()) - number (g ()))
       | "*" -> fun () -> narrow (Z.mul (Z.of_int (number (f ()))) (Z.of_int (number (g ()))))
       | "/" | "%" ->
           fun () ->
             let a=number (f ()) and b=number (g ()) in
             if b=0 then skip ();
             let q=a/b and r=a mod b in
             let adjust=r<>0 && (a<0)<>(b<0) in
             if op="/" then checked (if adjust then q-1 else q)
             else if adjust then r+b else r
       | "<" -> fun () -> bool (number (f ()) < number (g ()))
       | ">" -> fun () -> bool (number (f ()) > number (g ()))
       | "<=" -> fun () -> bool (number (f ()) <= number (g ()))
       | ">=" -> fun () -> bool (number (f ()) >= number (g ()))
       | _ -> skip ())
  | If(None,c,t,f) ->
      let test=sub c and a=sub t and b=match f with None -> (fun () -> nil) | Some x -> sub x in
      (fun () -> if truthy (test ()) then a () else b ())
  | Index({node=Name n;_},{node=Name k;_}) ->
      (match field env n,field env k with
       | Collection(_,b),Scalar(_,i) -> (fun () -> get b (number !i))
       | Table t,Scalar(_,i) -> (fun () -> find t (number !i))
       | _ -> skip ())
  | Index({node=Name n;_},k) ->
      let index=sub k in
      (match field env n with
       | Collection(_,b) -> (fun () -> get b (number (index ())))
       | Table t -> (fun () -> find t (number (index ())))
       | _ -> skip ())
  | Call({node=Name fn;_},[false,k;false,({node=Name _;_} as xs)]) ->
      library env fn "get"; sub {e with node=Index(xs,k)}
  | Call({node=Name fn;_},[false,{node=Name n;_}]) ->
      library env fn "size";
      (match field env n with
       | Collection(_,b) -> (fun () -> b.size) | Table t -> (fun () -> t.count)
       | _ -> skip ())
  | _ -> skip ()

(* A terminal traversal may call the same user expression many times.
   Compile scalar operands once per traversal and guard every argument.
   Only immutable scalar captures may cross a pull: another stage can
   mutate captured cells before this callback is reached. On a miss, send
   the current item (and all later items) through ordinary application. *)
let scalar closure =
  require (Names.is_empty closure.forward);
  Names.map (fun c ->
    require (not c.writable);
    match c.contents with
    | Some v -> Scalar(false,ref (encode v))
    | None -> skip ()) closure.visible

let unary apply ctx p fn =
  let general x=apply ctx p fn [x] in
  match fn with
  | Fn {slots=[];target=User {bundled=true; title="id";_};_} -> Fun.id
  | Fn {slots=[];target=User ({direct=true;standard=false;params=[_];_} as c);_} ->
      (try
         let x=ref nil and active=ref true in
         let run=expr (scalar c) x c.body in
         (fun item ->
            if not !active then general item else
            try x:=encode item; decode (run ())
            with Decline -> active:=false; general item)
       with Decline -> general)
  | _ -> general

let binary apply ctx p fn =
  let general a b=apply ctx p fn [a;b] in
  match fn with
  | Fn {slots=[];target=Primitive op;_} when List.mem op Parser.operators ->
      operator true ctx p op
  | Fn {slots=[];target=User ({direct=true;standard=false;params=[_;_];_} as c);_} ->
      (try
         let x=ref nil and y=ref nil and active=ref true in
         let run=expr ~second:y (scalar c) x c.body in
         (fun a b ->
            if not !active then general a b else
            try x:=encode a; y:=encode b; decode (run ())
            with Decline -> active:=false; general a b)
       with Decline -> general)
  | _ -> general

let updates env param name b e =
  let rec build e =
    match e.node with
    | Name n when n=name -> fun () -> ()
    | Binary(xs,"|>",{node=Call({node=Name f;_},[false,k;false,v]);_})
    | Call({node=Name f;_},[false,k;false,v;false,xs]) ->
        library env f "assoc";
        let key=expr env param k and value=expr env param v in
        (* Every argument reads the entry version of the cell. Compute all
           indices and values before the first write, then edit in order. *)
        (match xs.node with
         | Name n when n=name -> (fun () -> set b (number (key ())) (value ()))
         | _ ->
             let prior=build xs in
             (fun () -> let i=number (key ()) and x=value () in prior (); set b i x))
    | _ -> skip () in
  build e

let rec statement env param e =
  let sub=expr env param in
  match e.node with
  | Block items ->
      let rec block env = function
        | [] -> (fun () -> ())
        | item::rest ->
            let env,run=match item.node with
              | Let(mut,{pat=Bind n;_},init) ->
                  let v=ref nil and f=expr env param init in
                  Names.add n (Scalar(mut,v)) env,(fun () -> v:=f ())
              | _ -> env,statement env param item in
            let next=block env rest in
            fun () -> run ();next () in
      block env items
  | Assign(n,rhs) ->
      (match field env n with
       | Scalar(true,v) -> let f=sub rhs in fun () -> v:=f ()
       | Collection(true,b) -> updates env param n b rhs
       | _ -> skip ())
  | If(None,c,t,f) ->
      let test=sub c and a=statement env param t
      and b=match f with Some e -> statement env param e | None -> (fun () -> ()) in
      (fun () -> if truthy (test ()) then a () else b ())
  | _ -> let f=sub e in (fun () -> ignore (f ()))

(* [steps] is the length of the loop, or 0 if it is unknown. *)
let captures ~steps closure =
  let writes=ref [] in
  require (Names.is_empty closure.forward);
  let env=Names.map (fun c ->
    match c.contents with
    | Some (Fn {slots=[];target=User {bundled=true;title;_};_}) when not c.writable ->
        Library title
    (* A List is borrowed page by page, but a Dictionary is converted entry
       by entry. A callback may run once per row of a much larger table. *)
    | Some (Dictionary t) when t.count>steps -> Table t
    | Some ((Dictionary _ | Seq _) as x) ->
        let b=copy ~budget:(8+steps/step_cost) x in
        if c.writable then writes:=(c,fun () -> if b.dirty then Some (freeze b) else None)::!writes;
        Collection(c.writable,b)
    | Some x ->
        let v=ref (encode x) in
        if c.writable then writes:=(c,fun () -> Some (decode !v))::!writes;
        Scalar(c.writable,v)
    | None -> skip ()) closure.visible in
  env,!writes

let each store f xs = match f,xs with
  | Fn {slots=[];target=User ({params=[p];_} as closure);_},Interval(a,Some b,incl) ->
      (try
         let first=narrow a and last=narrow b in
         let distance=abs (last-first) in
         require (distance>=64);
         let env,writes=captures ~steps:distance closure and i=ref first in
         let env=match p.pat with
           | Wild -> env
           | Bind name -> Names.add name (Scalar(false,i)) env
           | _ -> skip () in
         let run=statement env i closure.body in
         let step=if first<=last then 1 else -1 in
         while !i<>last do run (); i:= !i+step done;
         if incl then run ();
         (* Nothing is visible before every result exists. *)
         let results=List.filter_map (fun (c,value) ->
           Option.map (fun v -> c,v) (value ())) writes in
         List.iter (fun (c,v) -> write_cell store c v) results;
         true
       with Decline | Out_of_memory -> false)
  | _ -> false

(* A private list can also follow a self-tail transfer. Require a nonescaping
   first argument built solely by appending, and scalar return paths. Compute
   all recursive arguments before mutating that buffer or any parameter. *)
let tail_loop closure args =
  match closure.params,args,closure.body.node with
  | {pat=Bind xs;_}::ps,(Seq v as seed)::scalars,Block items
    when V.length v<=32 && not closure.direct && not closure.standard && List.length ps=List.length scalars ->
      (try
         let self=closure.title in
         let reserved n = require (n<>self && n<>xs) in
         let call,steps=match List.rev items with
           | {node=Call({node=Name f;_},(false,arg)::tail);_}::steps
             when f=self && List.length tail=List.length ps -> (arg,tail),steps
           | _ -> skip () in
         let c=field closure.visible self in
         (match c.contents with
          | Some (Fn {target=User target;slots=[];_}) when target==closure && not c.writable -> ()
          | _ -> skip ());
         require (self<>xs);
         let env,_=captures ~steps:0 {closure with visible=Names.remove self closure.visible} in
         let b=copy seed and unused=ref nil in
         let slots=List.map2 (fun p x -> match p.pat with
           | Bind n -> reserved n; n,ref (encode x)
           | _ -> skip ()) ps scalars in
         let env=List.fold_left (fun env (n,v) -> Names.add n (Scalar(false,v)) env)
           (Names.add xs (Collection(false,b)) env) slots in
         let arg,tail=call in
         let steps,append,alias=match arg.node,steps with
           | Name n,{node=Let(false,{pat=Bind x;_},body);_}::rest when n=x ->
               reserved n; rest,body,Some n
           | _ -> steps,arg,None in
         let exception Stop of int in
         let rec prepare env = function
           | [] ->
               let rec grow e = match e.node with
                 | Block [x] -> grow x
                 | If(None,c,x,Some y) ->
                     let test=expr env unused c and t=grow x and f=grow y in
                     (fun () -> if truthy (test ()) then t () else f ())
                 | Binary({node=Name n;_},"+",{node=List items;_}) when n=xs ->
                     let rec stage = function
                       | [] -> (fun () -> ())
                       | (false,x)::rest ->
                           let f=expr env unused x and earlier=stage rest in
                           (fun () -> let v=f () in earlier ();set b b.size v)
                       | _ -> skip () in
                     stage (List.rev items)
                 | Call({node=Name fn;_},[false,x;false,{node=Name n;_}]) when n=xs ->
                     library env fn "push";
                     let f=expr env unused x in fun () -> set b b.size (f ())
                 | _ -> skip () in
               let write=grow append in
               (* A let holding the next list hides any older scalar of
                  that name. Refuse further reads, including as a callee. *)
               let env=match alias with None -> env | Some n -> Names.remove n env in
               List.fold_left2 (fun rest (_,slot) (spread,e) ->
                 require (not spread);
                 let f=expr env unused e in
                 fun () -> let v=f () in rest ();slot:=v) write slots tail
           | {node=Let(false,{pat=Bind n;_},e);_}::rest ->
               reserved n;
               let f=expr env unused e and v=ref nil in
               let next=prepare (Names.add n (Scalar(false,v)) env) rest in
               (fun () -> v:=f (); next ())
           | {node=If(None,c,{node=Block [{node=Return x;_}];_},None);_}::rest ->
               let test=expr env unused c and result=expr env unused x and next=prepare env rest in
               (fun () -> if truthy (test ()) then raise_notrace (Stop (result ())); next ())
           | _ -> skip () in
         let run=prepare env (List.rev steps) in
         (try while true do run () done; None with Stop x -> Some (decode x))
       with Decline -> None)
  | _ -> None
