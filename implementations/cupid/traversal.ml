open Value

let length a b incl = Z.add (Z.abs (Z.sub b a)) (if incl then Z.one else Z.zero)
let range_item a b i = match b with
  | Some stop when Z.lt stop a -> Z.sub a i
  | _ -> Z.add a i
let drop_front v = V.slice v 1 (V.length v)

let stream ctx p step = Stream {step;ended=false;saved=V.empty;site=at ctx p}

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
      let x=List.hd (Unicode.units ~first_only:true s) in
      let n=String.length x in
      Some(Str x,Str(String.sub s n (String.length s-n)))
  | Members t | Dictionary t ->
      (match Order.min_binding_opt t.entries with
       | None -> None
       | Some (_,(k,v)) ->
           let rest=remove t (key ctx p k) in
           (match xs with Members _ -> Some(k,Members rest)
            | _ -> Some(list [k;v],Dictionary rest)))
  | Interval(a,None,_) -> Some(Int a,Interval(Z.succ a,None,false))
  | Interval(a,Some b,c) ->
      let n=length a b c in
      if Z.equal n Z.zero then None else
      let tail=if Z.equal n Z.one then Interval(b,Some b,false)
        else Interval(range_item a (Some b) Z.one,Some b,c) in
      Some(Int a,tail)
  | Stream s ->
      if V.length s.saved<>0 then
        Some(V.get s.saved 0,Stream{s with saved=drop_front s.saved})
      else if s.ended then None else (
        let local=enter_stream ctx p s.site in
        let yield x step = Some(x,Stream{s with step}) in
        let pull xs = probe apply local s.site xs in
        let call f x = apply local s.site f [x] in
        match s.step with
        | Unfold(f,state) ->
            (match call f state with
             | Nil -> None
             | Seq pair when V.length pair=2 ->
                 yield (V.get pair 0) (Unfold(f,V.get pair 1))
             | _ -> error local s.site "Pattern")
        | Select(kind,f,xs) ->
            let rec next rest = match pull rest with
              | None -> None
              | Some(x,tail) ->
                  match select local s.site kind x (call f x) with
                  | None -> next tail
                  | Some v -> yield v (Select(kind,f,tail)) in
            next xs
        | Flatten(f,outer,inner) ->
            let rec next outer inner = match pull inner with
              | Some(x,tail) -> yield x (Flatten(f,outer,tail))
              | None ->
                  match pull outer with
                  | None -> None
                  | Some(x,tail) -> next tail (group local s.site (call f x)) in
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
      let rec walk x =
        if not (Z.equal x b) then (
          f (Int x); walk (if dir=1 then Z.succ x else Z.pred x))
        else if c then f (Int x) in
      walk a
  | Interval(a,None,_) ->
      let rec walk x = f (Int x); walk (Z.succ x) in walk a
  | Stream s ->
      V.iter f s.saved;
      if not s.ended then (
        let local=enter_stream ctx p s.site in
        let visit=iter apply local s.site in
        let call fn x=apply local s.site fn [x] in
        match s.step with
        | Unfold(fn,seed) ->
            let rec next state = match call fn state with
              | Nil -> ()
              | Seq v when V.length v=2 ->
                  f (V.get v 0); next (V.get v 1)
              | _ -> error local s.site "Pattern" in
            next seed
        | Select(kind,fn,input) ->
            let transform=Numeric.unary apply local s.site fn in
            visit (fun x -> Option.iter f (select local s.site kind x (transform x))) input
        | Flatten(fn,outer,inner) ->
            visit f inner;
            visit (fun x -> visit f (group local s.site (call fn x))) outer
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
            let step=Numeric.unary apply local s.site fn in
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

(* A single per-domain UTF-8 offset index. Small temporary slices do not
   displace their parent. At most 256 KiB of text and 256k offsets survive
   a call. ASCII with no CRLF needs no offset array. *)
let previous = Domain.DLS.new_key (fun () -> ref ("",None))
let segments s =
  let cache=Domain.DLS.get previous in
  let key,offsets= !cache in
  if key==s then offsets else
  let offsets =
    if String.for_all (fun ch -> ch<'\128' && ch<>'\r') s then None
    else
      let units=Unicode.units s in
      let v=Array.make (List.length units+1) 0 in
      List.iteri (fun i x -> v.(i+1)<-v.(i)+String.length x) units;
      Some v in
  if String.length s>=64 && String.length s<=262144 then cache:=(s,offsets);
  offsets
let unit_count s = function None -> String.length s | Some v -> Array.length v-1
let substring s offsets lo hi =
  let idx i=match offsets with None -> i | Some v -> v.(i) in
  if hi<=lo then Str "" else Str(String.sub s (idx lo) (idx hi - idx lo))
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
      iter apply ctx p (fun x ->
        if Z.equal (Z.of_int (Queue.length suffix)) keep then ignore(Queue.take suffix);
        Queue.add x suffix) xs;
      if Z.equal (Z.of_int (Queue.length suffix)) keep then Queue.peek suffix else Nil
  | Stream _,Int i ->
      let left=ref i in
      let exception Found of value in
      (try iter apply ctx p (fun x ->
         if Z.equal !left Z.zero then raise_notrace (Found x);
         left:=Z.pred !left) xs; Nil
       with Found x -> x)
  | _ -> error ctx p "Type"
