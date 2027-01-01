open Value

let length a b incl = Z.add (Z.abs (Z.sub b a)) (if incl then Z.one else Z.zero)
let range_item a b i = match b with
  | Some stop when Z.lt stop a -> Z.sub a i
  | _ -> Z.add a i
let drop_front v = V.slice v 1 (V.length v)

let stream ctx p step =
  let site=match ctx.library with Some site -> site.origin | None -> {anchor=p;name=""} in
  Stream {step;ended=false;saved=V.empty;site}
(* A producer holds a String as an offset into the original text. Dropping
   the first grapheme would copy the rest for each item. *)
let text_input site = function
  | Str s -> Stream {step=Text(s,0);ended=false;saved=V.empty;site}
  | xs -> xs

let select ctx p kind item v =
  match kind,v with
  | "map",_ -> Some v
  | "filter",_ -> if truth v then Some item else None
  | ("transform"|"filter_map"),Nil -> None
  | "filter_map",_ -> Some v
  | "transform",Seq v when V.length v=1 -> Some(V.get v 0)
  | _ -> error ctx p "Pattern"

let group ctx p = function
  | (Seq _ | Stream _ | Interval _) as xs -> xs
  | _ -> error ctx p "Type"

(* A stream is a persistent continuation. 'saved' is only populated by a
   captured match remainder that has already been inspected by another arm. *)
let rec probe apply ctx p xs =
  match xs with
  | Seq v when V.length v=0 -> None
  | Str "" -> None
  | Seq v -> Some(V.get v 0,Seq(drop_front v))
  | Str s ->
      let n=Unicode.next s 0 in
      Memory.room (String.length s);
      Some(Str(String.sub s 0 n),Str(String.sub s n (String.length s-n)))
  | Members t | Dictionary t ->
      (match Order.min_binding_opt t.entries with
       | None -> None
       | Some (_,(k,v)) ->
           let rest=remove t (key ctx p k) in
           (match xs with Members _ -> Some(k,Members rest)
            | _ -> Some(list [k;v],Dictionary rest)))
  | Interval(a,None,_) -> Some(whole a,Interval(Z.succ a,None,false))
  | Interval(a,Some b,c) ->
      let n=length a b c in
      if Z.equal n Z.zero then None else
      let tail=if Z.equal n Z.one then Interval(b,Some b,false)
        else Interval(range_item a (Some b) Z.one,Some b,c) in
      Some(whole a,tail)
  | Stream s ->
      if V.length s.saved<>0 then
        Some(V.get s.saved 0,Stream{s with saved=drop_front s.saved})
      else if s.ended then None else (
        let local=enter_stream ctx p s.site and anchor=s.site.anchor in
        let yield x step = Some(x,Stream{s with step}) in
        let pull xs = probe apply local anchor (text_input s.site xs) in
        let call f x = apply local anchor f [x] in
        match s.step with
        | Text(s,i) ->
            if i=String.length s then None else
            let j=Unicode.next s i in
            yield (Str(String.sub s i (j-i))) (Text(s,j))
        | Unfold(f,state) ->
            (match call f state with
             | Nil -> None
             | Seq pair when V.length pair=2 ->
                 yield (V.get pair 0) (Unfold(f,V.get pair 1))
             | _ -> error local anchor "Pattern")
        | Select(kind,f,xs) ->
            let rec next rest = match pull rest with
              | None -> None
              | Some(x,tail) ->
                  match select local anchor kind x (call f x) with
                  | None -> next tail
                  | Some v -> yield v (Select(kind,f,tail)) in
            next xs
        | Flatten(f,outer,inner) ->
            let rec next outer inner = match pull inner with
              | Some(x,tail) -> yield x (Flatten(f,outer,tail))
              | None ->
                  match pull outer with
                  | None -> None
                  | Some(x,tail) -> next tail (group local anchor (call f x)) in
            next outer inner
        | Limit(n,xs) ->
            if Z.equal n Z.zero then None else
            (match pull xs with None -> None
             | Some(x,tail) -> yield x (Limit(Z.pred n,tail)))
        | Skip(n,xs) ->
            let rec next left xs =
              match pull xs with
              | None -> None
              | Some(x,tail) ->
                  if Z.equal left Z.zero then yield x (Skip(Z.zero,tail))
                  else next (Z.pred left) tail in
            next n xs
        | Iterate(start,f,x) ->
            let v=if start then x else call f x in
            yield v (Iterate(false,f,v))
        | Cycle(v,i) ->
            let n=V.length v in
            if n=0 then None else yield (V.get v i) (Cycle(v,if i+1=n then 0 else i+1))
        | Zip sources ->
            let rec row items tails = function
              | [] -> yield (list (List.rev items)) (Zip(List.rev tails))
              | xs::rest -> match pull xs with
                  | None -> None
                  | Some(x,tail) -> row (x::items) (tail::tails) rest in
            row [] [] sources)
  | _ -> error ctx p "Type"

(* Every item of a range that starts at a huge Integer is itself huge. *)
let items f a = if huge a then (fun x -> f (weigh x)) else f

(* Terminal consumers do not observe intermediate cursors. Thread their
   visitors through each producer instead of allocating a stream and a
   head/tail pair per stage and per item. No traversal state escapes this
   invocation. In particular, replay starts with the original cursor. *)
let rec iter apply ctx p f xs =
  let rec loop rest = match probe apply ctx p rest with
    | None -> ()
    | Some(x,tail) -> f x; loop tail in
  match xs with
  | Seq v -> V.iter f v
  | Str s -> Unicode.iter_units s (fun i n -> f (Str(String.sub s i n)))
  | Members t -> Order.iter (fun _ (x,_) -> f x) t.entries
  | Dictionary t -> Order.iter (fun _ (x,v) -> f (list [x;v])) t.entries
  | Interval(a,Some b,c) ->
      let dir=if Z.lt b a then -1 else 1 in
      let f=items f a in
      let rec walk x =
        if not (Z.equal x b) then (
          f (Int x); walk (if dir=1 then Z.succ x else Z.pred x))
        else if c then f (Int x) in
      walk a
  | Interval(a,None,_) ->
      let f=items f a in
      let rec walk x = f (Int x); walk (Z.succ x) in walk a
  | Stream s ->
      V.iter f s.saved;
      if not s.ended then (
        let local=enter_stream ctx p s.site and anchor=s.site.anchor in
        let visit=iter apply local anchor in
        let call fn x=apply local anchor fn [x] in
        match s.step with
        | Text(s,start) ->
            Unicode.iter_units ~start s (fun i n -> f (Str(String.sub s i n)))
        | Unfold(fn,seed) ->
            let rec next state = match call fn state with
              | Nil -> ()
              | Seq v when V.length v=2 ->
                  f (V.get v 0); next (V.get v 1)
              | _ -> error local anchor "Pattern" in
            next seed
        | Select(kind,fn,input) ->
            let transform=Numeric.unary apply local anchor fn in
            visit (fun x -> Option.iter f (select local anchor kind x (transform x))) input
        | Flatten(fn,outer,inner) ->
            visit f inner;
            visit (fun x -> visit f (group local anchor (call fn x))) outer
        | Limit(n,input) ->
            if Z.sign n>0 then (
              let left=ref n in
              (* Generative, so a surrounding limit keeps its own boundary.
                 Stop before the next upstream probe, including an End. *)
              let exception Enough in
              try visit (fun x ->
                f x;
                left:=Z.pred !left;
                if Z.equal !left Z.zero then raise_notrace Enough) input
              with Enough -> ())
        | Skip(n,input) ->
            let left=ref n in
            visit (fun x -> if Z.equal !left Z.zero then f x else left:=Z.pred !left) input
        | Iterate(start,fn,seed) ->
            let step=Numeric.unary apply local anchor fn in
            let rec next x = f x; next (step x) in
            next (if start then seed else step seed)
        | Cycle(v,i) ->
            let n=V.length v in
            let rec next i =
              f (V.get v i); next (if i+1=n then 0 else i+1) in
            if n<>0 then next i
        | Zip _ ->
            (* Zip interleaves probes and may stop mid-row. Retain its
               pull cursor after delivering any inspected pattern prefix. *)
            loop (Stream {s with saved=V.empty}))
  | _ -> loop xs

let normalize n i = if Z.sign i<0 then Z.add n i else i
let clipped n i = Z.to_int (Z.min n (Z.max Z.zero i))
let bounds len a b c =
  let n=Z.of_int len in
  let lo=clipped n (normalize n a) in
  let hi=match b with
    | None -> len
    | Some i -> clipped n (Z.add (normalize n i) (if c then Z.one else Z.zero)) in
  lo,hi
let slice v a b c =
  let lo,hi=bounds (V.length v) a b c in V.slice v lo hi

(* Text without CRLF or non-ASCII scalars has one byte per grapheme. Test
   eight bytes at a time. Subtracting ones finds a zero byte, here a CR. *)
let single_bytes s =
  let open Int64 in
  let n=String.length s in
  let rec bytes i = i=n || (s.[i]<'\128' && s.[i]<>'\r' && bytes (i+1)) in
  let rec words i =
    if i+8>n then bytes i else
    let w=String.get_int64_ne s i in
    let r=logxor w 0x0d0d0d0d0d0d0d0dL in
    let cr=logand (sub r 0x0101010101010101L) (lognot r) in
    logand (logor w cr) 0x8080808080808080L=0L && words (i+8) in
  words 0

(* Offsets of recently indexed Strings, by physical identity. Eight entries
   let a comparison alternate between Strings, whatever their size. An
   ephemeron drops its index together with the String. *)
type recent = {
  entries:(string,int array option) Ephemeron.K1.t array;
  mutable last:int
}
let recent = Domain.DLS.new_key (fun () ->
  {entries=Array.init 8 (fun _ -> Ephemeron.K1.make "" None);last=0})
let segments s =
  if String.length s<256 && single_bytes s then None else
  let cache=Domain.DLS.get recent in
  let slots=Array.length cache.entries in
  let rec find n =
    let i=(cache.last+n) mod slots in
    match Ephemeron.K1.query cache.entries.(i) s with
    | Some offsets -> cache.last<-i; offsets
    | None when n+1<slots -> find (n+1)
    | None ->
        let offsets=
          if single_bytes s then None
          else (
            Memory.room_for (String.length s+1) 1;
            let v=Array.make (String.length s+1) 0 and n=ref 0 in
            Unicode.iter_units s (fun i len -> incr n; v.(!n)<-i+len);
            Some (Array.sub v 0 (!n+1))) in
        let i=(cache.last+1) mod slots in
        cache.entries.(i)<-Ephemeron.K1.make s offsets; cache.last<-i;
        offsets in
  find 0
let unit_count s = function None -> String.length s | Some v -> Array.length v-1
let substring s offsets lo hi =
  let idx i=match offsets with None -> i | Some v -> v.(i) in
  if hi<=lo then Str "" else (
    let start=idx lo in
    let n=idx hi-start in
    Memory.room n; Str(String.sub s start n))
let index apply ctx p xs k =
  let position v i =
    let n=Z.of_int (V.length v) in
    let j=normalize n i in
    if Z.sign j<0 || Z.geq j n then Nil else V.get v (Z.to_int j)
  in match xs,k with
  | Dictionary t,k -> Option.value ~default:Nil (lookup t (key ctx p k))
  | Members t,k -> if Keys.mem (key ctx p k) t.index then k else Nil
  | Seq v,Interval(a,b,c) -> Seq(slice v a b c)
  | Str s,Interval(a,b,c) ->
      let offsets=segments s in
      let lo,hi=bounds (unit_count s offsets) a b c in
      substring s offsets lo hi
  | Seq v,Int i -> position v i
  | Str s,Int i ->
      let offsets=segments s in
      let n=Z.of_int (unit_count s offsets) in
      let j=normalize n i in
      if Z.sign j<0 || Z.geq j n then Nil else
        let k=Z.to_int j in substring s offsets k (k+1)
  | Interval(a,Some b,c),Int i ->
      let n=length a b c in
      let j=normalize n i in
      if Z.sign j<0 || Z.geq j n then Nil else Int(range_item a (Some b) j)
  | Interval(a,None,_),Int i when Z.sign i>=0 -> Int(Z.add a i)
  | (Stream _ | Interval(_,None,_)),Int i when Z.sign i<0 ->
      (* Only the last -i elements can contribute, even for a producer
         with observable effects at End. Grow on demand for large indices. *)
      let suffix=Queue.create () and keep=Z.neg i in
      within ctx p (fun () -> iter apply ctx p (fun x ->
        Memory.tick ();
        if Z.equal (Z.of_int (Queue.length suffix)) keep then ignore(Queue.take suffix);
        Queue.add x suffix) xs);
      if Z.equal (Z.of_int (Queue.length suffix)) keep then Queue.peek suffix else Nil
  | Stream _,Int i ->
      let left=ref i in
      let exception Found of value in
      (try iter apply ctx p (fun x ->
         if Z.equal !left Z.zero then raise_notrace (Found x);
         left:=Z.pred !left) xs; Nil
       with Found x -> x)
  | _ when ctx.library=None ->
      error ctx p "Type" ~message:(Printf.sprintf "Cannot look up %s in %s." (kind k) (kind xs))
  | _ -> error ctx p "Type"
