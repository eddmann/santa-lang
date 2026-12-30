(* Specializations of the exact bundled source. Called after ordinary
   application (including holes and partial arguments). None requests the
   original Santa body and is returned only before any effect or pull. *)
open Value
open Traversal

let lazy_input = function Interval _ | Stream _ -> true | _ -> false
let iterable = function
  | Seq _ | Members _ | Dictionary _ | Str _ | Interval _ | Stream _ -> true
  | _ -> false

let push ctx p x = function
  | Seq v -> Seq(V.push v x)
  | Members t -> Members(insert t (key ctx p x) x Nil)
  | Dictionary t ->
      (match x with
       | Seq v when V.length v=2 ->
           let k=V.get v 0 in Dictionary(insert t (key ctx p k) k (V.get v 1))
       | _ -> error ctx p "Pattern")
  | Str s -> Str(concat s (text x))
  | _ -> error ctx p "Type"

let into apply ctx p target xs =
  match target,xs with
  | Seq a,Seq b -> Seq(V.append a b)
  | Str s,_ ->
      let buf=Buffer.create 80 in
      Memory.add buf s;
      iter apply ctx p (fun x -> Memory.add buf (text x)) xs;
      Str(Memory.contents buf)
  | Seq v,_ ->
      let out=V.Builder.create v in
      iter apply ctx p (V.Builder.add out) xs;
      Seq(V.Builder.finish out)
  | (Members _|Dictionary _),_ ->
      let acc=ref target in
      iter apply ctx p (fun x -> acc:=push ctx p x !acc) xs;
      !acc
  | _ -> error ctx p "Type"

let visit apply ctx p f = function
  | Dictionary t -> Order.iter (fun _ (_,v) -> f v) t.entries
  | xs -> iter apply ctx p f xs

let transform apply ctx p kind f xs =
  if lazy_input xs then stream ctx p (Select(kind,f,xs)) else
  let call=Numeric.unary apply ctx p f in
  let one x=select ctx p kind x (call x) in
  match xs with
  | Dictionary t ->
      Dictionary(Order.fold (fun _ (k,v) out ->
        match one v with
        | None -> out
        | Some y -> insert out (key ctx p k) k y) t.entries empty)
  | Members _ ->
      let out=ref (Members empty) in
      iter apply ctx p (fun x -> match one x with
        | None -> () | Some y -> out:=push ctx p y !out) xs;
      !out
  | _ ->
      let out=V.Builder.create V.empty in
      iter apply ctx p (fun x -> Option.iter (V.Builder.add out) (one x)) xs;
      Seq(V.Builder.finish out)

(* Integer ranges have neither effects nor intermediate Decimal rounding.
   The last term respects both descending order and exclusive endpoints. *)
let range_sum a b incl =
  let n=length a b incl in
  let last=range_item a (Some b) (Z.pred n) in
  Z.divexact (Z.mul n (Z.add a last)) (Z.of_int 2)

(* A later decimal changes the addition mode for earlier terms too. Track
   both sums in source order and defer any non-finite result until the last
   validation. A producer error, Break or nonnumeric item takes priority. *)
let sum apply ctx p xs =
  (match xs with Str _ -> error ctx p "Type" | _ -> ());
  let whole=ref Z.zero and real=ref 0. and promoted=ref false in
  visit apply ctx p (function
    | Int i ->
        if not !promoted then (
          whole:=Z.add !whole i;
          if huge i then Memory.check 0);
        real:= !real +. Z.to_float i
    | Dec v -> promoted:=true; real:= !real +. v
    | _ -> error ctx p "Type") xs;
  if !promoted then decimal ctx p !real else Int !whole

let reduce apply ctx p seed f xs =
  let call=Numeric.binary apply ctx p f in
  let result=ref seed in
  try
    visit apply ctx p (fun x -> match !result with
      | None -> result:=Some x
      | Some acc -> result:=Some(call acc x)) xs;
    match !result with None -> error ctx p "Empty" | Some acc -> acc
  with Break_value(v,_,_) -> v

let find apply ctx p kind f xs =
  let call=Numeric.unary apply ctx p f in
  let exception Found of value in
  try
    visit apply ctx p (fun x ->
      let y=call x in
      match kind with
      | "find_map" -> if y<>Nil then raise (Found y)
      | "find" -> if truth y then raise (Found x)
      | "all?" -> if not (truth y) then raise (Found (Bool false))
      | _ -> if truth y then raise (Found (Bool true))) xs;
    match kind with "all?" -> Bool true | "any?" -> Bool false | _ -> Nil
  with Found v -> v

(* Validate against the original vector before entering user code. The
   callback may publish or rebind any alias, including the source itself. *)
let edit ctx p v i change =
  let n=Z.of_int (V.length v) in
  let i=normalize n i in
  if Z.sign i<0 then error ctx p "Domain";
  if Z.lt i n then (
    let j=Z.to_int i in
    Seq(V.set v j (change (V.get v j))))
  else (
    let x=change Nil in
    let padding=repeat ctx p V.append V.empty (V.singleton Nil) (Z.sub i n) in
    Seq(V.push (V.append v padding) x))

let join apply ctx p sep xs =
  let buf=Buffer.create 80 and first=ref true in
  iter apply ctx p (fun x ->
    if !first then first:=false else Memory.add buf sep;
    Memory.add buf (text x)) xs;
  Str(Memory.contents buf)

(* Reuse the primitive's literal split boundaries. Empty patterns also
   insert at the leading and trailing boundaries, once for empty input. *)
let replace old replacement s =
  Memory.room (String.length s);
  let buf=Buffer.create (String.length s) and first=ref (old<>"") in
  Services.iter_split old s (fun i n ->
    if !first then first:=false else Memory.add buf replacement;
    Memory.add_sub buf s i n);
  if old="" then Memory.add buf replacement;
  Str(Memory.contents buf)

let chunk ctx p n xs =
  if Z.sign n<=0 then error ctx p "Domain";
  let out=V.Builder.create V.empty in
  let emit=V.Builder.add out in
  (match xs with
   | Seq v ->
       let len=V.length v in
       let width=clipped (Z.of_int len) n in
       let rec loop i =
         if i<len then (
           let stop=i+min (len-i) width in
           emit (Seq(V.slice v i stop)); loop stop) in
       loop 0
   | Str s ->
       Memory.room (String.length s);
       let start=ref 0 and count=ref 0 in
       let width=clipped (Z.of_int (String.length s)) n in
       let flush stop =
         emit (Str(String.sub s !start (stop- !start)));
         start:=stop;count:=0 in
       Unicode.iter_units s (fun i len ->
         incr count;
         if !count=width then flush (i+len));
       if !count>0 then flush (String.length s)
   | _ -> assert false);
  Seq(V.Builder.finish out)

(* Match the library's bottom-up merges and exact callback order, even if
   the comparison is effectful or inconsistent. Both arrays are private. *)
let sort apply ctx p f v =
  let n=V.length v in
  if n<2 then Seq v else
  let call=Numeric.binary apply ctx p f in
  let right_first b a=match call b a with
    | Bool x -> x | Int i -> Z.sign i<0 | _ -> error ctx p "Type" in
  let rec pass src dst width =
    if width>=n then Seq(V.of_array src) else (
      let start=ref 0 in
      while !start<n do
        let middle=min n (!start+width) in
        let stop=min n (middle+width) in
        let i=ref !start and j=ref middle in
        for k= !start to stop-1 do
          if !i=middle || (!j<stop && right_first src.(!j) src.(!i))
          then (dst.(k)<-src.(!j); incr j)
          else (dst.(k)<-src.(!i); incr i)
        done;
        start:=stop
      done;
      pass dst src (width*2))
  in
  Memory.room_for n 2;
  pass (V.to_array v) (Array.make n Nil) 1

let run apply ctx p name args =
  let empty_list=Seq V.empty in
  let count f xs =
    let n=ref Z.zero in
    visit apply ctx p (fun x -> if f x then n:=Z.succ !n) xs;
    Int !n in
  match name,args with
  | "id",[x] -> Some x
  | "seq",[xs] when iterable xs -> Some(stream ctx p (Skip(Z.zero,xs)))
  | "uncons",[xs] ->
      Some(match probe apply ctx p xs with
        | Some(x,tail) -> list [x;tail] | None -> Nil)
  | "get",[k;xs] -> Some(index apply ctx p xs k)
  | "lazy?",[xs] -> Some(Bool(lazy_input xs))
  | "iterable?",[xs] -> Some(Bool(iterable xs))
  | "size",[Seq v] -> Some(integer (V.length v))
  | "size",[(Members t|Dictionary t)] -> Some(integer t.count)
  | "size",[Str s] -> Some(integer (unit_count s (segments s)))
  | "size",[Interval(a,Some b,c)] -> Some(Int(length a b c))
  | "size",[xs] -> Some(count (fun _ -> true) xs)
  | ("includes?"|"excludes?"),[(Members t|Dictionary t);k] ->
      let found=Keys.mem (key ctx p k) t.index in
      Some(Bool(if name="includes?" then found else not found))
  | ("includes?"|"excludes?"),[((Seq _|Stream _) as xs);x] ->
      let found=try
        iter apply ctx p (fun v -> if equal x v then raise Exit) xs;
        false
      with Exit -> true in
      Some(Bool(if name="includes?" then found else not found))
  | "push",[x;xs] -> Some(push ctx p x xs)
  | "assoc",[k;x;Dictionary t] -> Some(Dictionary(insert t (key ctx p k) k x))
  | "assoc",[Int i;x;Seq v] ->
      let n=V.length v in
      let j=normalize (Z.of_int n) i in
      if Z.sign j<0 then error ctx p "Domain";
      if Z.geq j (Z.of_int max_int) then error ctx p "Resource";
      let j=Z.to_int j in
      Some(Seq(if j<n then V.set v j x
        else V.push (V.append v (V.make (j-n) Nil)) x))
  | "update",[Int i;(Fn _ as f);Seq v] ->
      Some(edit ctx p v i (fun old -> apply ctx p f [old]))
  | "update",[k;(Fn _ as f);Dictionary t] ->
      let checked=key ctx p k in
      let old=Option.value ~default:Nil (lookup t checked) in
      let x=apply ctx p f [old] in
      Some(Dictionary(insert t checked k x))
  | "join",[Str sep;((Str _|Members _|Seq _|Interval _|Stream _) as xs)] ->
      Some(join apply ctx p sep xs)
  | ("take"|"skip"),[Int n;Seq v] ->
      if Z.sign n<0 then error ctx p "Domain";
      let len=V.length v in
      let k=clipped (Z.of_int len) n in
      Some(Seq(if name="take" then V.slice v 0 k else V.slice v k len))
  | "skip",[Int n;Interval(a,Some b,incl)] ->
      if Z.sign n<0 then error ctx p "Domain";
      Some(if Z.geq n (length a b incl) then Interval(b,Some b,false)
        else Interval(range_item a (Some b) n,Some b,incl))
  | "skip",[Int n;((Stream _|Interval(_,None,_)) as xs)] ->
      if Z.sign n<0 then error ctx p "Domain";
      Some(stream ctx p (Skip(n,xs)))
  | "take",[Int n;((Stream _|Interval _|Members _) as xs)] ->
      if Z.sign n<0 then error ctx p "Domain";
      Some(into apply ctx p empty_list (stream ctx p (Limit(n,xs))))
  | "reverse",[Seq v] -> Some(Seq(V.reverse v))
  | "reverse",[Str s] ->
      let n=String.length s in
      Memory.room n;
      let out=Bytes.create n in
      Unicode.iter_units s (fun i len -> Bytes.blit_string s i out (n-i-len) len);
      Some(Str(Bytes.to_string out))
  | "replace",[Str old;Str replacement;Str s] -> Some(replace old replacement s)
  | "chunk",[Int n;((Seq _|Str _) as xs)] -> Some(chunk ctx p n xs)
  | "rotate",[Int n;Seq v] ->
      let len=V.length v in
      if len=0 then Some empty_list else
      let k=len-Z.to_int (Z.erem n (Z.of_int len)) in
      Some(Seq(V.append (V.slice v k len) (V.slice v 0 k)))
  | "sort",[(Fn _ as f);Seq v] when V.length v<=Sys.max_array_length ->
      Some(sort apply ctx p f v)
  | "bit_and",[Int a;Int b] -> Some(Int(Z.logand a b))
  | "bit_or",[Int a;Int b] -> Some(Int(Z.logor a b))
  | "bit_xor",[Int a;Int b] -> Some(Int(Z.logxor a b))
  | "bit_not",[Int a] -> Some(Int(Z.lognot a))
  | "bit_shift_right",[Int a;Int n] when Z.sign n>=0 ->
      Some(Int(Z.shift_right a (clipped (Z.of_int (Z.numbits a)) n)))
  | "bit_shift_left",[Int a;Int n] when Z.sign n>=0 -> Some(Int(shift_left ctx p a n))
  | "into",[target;xs] -> Some(into apply ctx p target xs)
  | "sum",[Interval(a,Some b,c)] -> Some(Int(range_sum a b c))
  | "sum",[xs] -> Some(sum apply ctx p xs)
  | ("min"|"max"),[Interval(a,Some b,c)] ->
      let n=length a b c in
      if Z.equal n Z.zero then Some Nil else
      let last=range_item a (Some b) (Z.pred n) in
      Some(Int(if name="min" then Z.min a last else Z.max a last))
  | ("min"|"max"),x::more ->
      let best=ref None in
      let compare v=match !best with
        | None -> best:=Some v
        | Some current ->
            let cmp=order ctx p v current in
            if (if name="min" then cmp<0 else cmp>0) then best:=Some v in
      (match x,more with
       | Str _,[] -> error ctx p "Type"
       | _,[] -> visit apply ctx p compare x
       | _,_ -> compare x; List.iter compare more);
      Some(Option.value ~default:Nil !best)
  | "fold",[Int seed;Fn {slots=[]; target=Primitive "+";_};Interval(a,Some b,c)] ->
      Some(Int(Z.add seed (range_sum a b c)))
  | "reduce",[Fn {slots=[]; target=Primitive "+";_};Interval(a,Some b,c)] ->
      if not c && Z.equal a b then error ctx p "Empty";
      Some(Int(range_sum a b c))
  | "fold",[seed;(Fn _ as f);xs] -> Some(reduce apply ctx p (Some seed) f xs)
  | "reduce",[(Fn _ as f);xs] -> Some(reduce apply ctx p None f xs)
  | "each",[(Fn _ as f);xs] ->
      if not (Numeric.each ctx.store f xs) then (
        let call=Numeric.unary apply ctx p f in
        try visit apply ctx p (fun x -> ignore(call x)) xs
        with Break_value _ -> ());
      Some Nil
  | "count",[(Fn _ as f);xs] ->
      let call=Numeric.unary apply ctx p f in
      Some(count (fun x -> truth (call x)) xs)
  | ("find"|"find_map"|"any?"|"all?"),[(Fn _ as f);xs] -> Some(find apply ctx p name f xs)
  | ("map"|"filter"|"filter_map"|"transform"),[(Fn _ as f);xs] ->
      Some(transform apply ctx p name f xs)
  | "flat_map",[(Fn _ as f);xs] ->
      if lazy_input xs then Some(stream ctx p (Flatten(f,xs,empty_list))) else (
        let out=ref empty_list in
        visit apply ctx p (fun x ->
          let group=group ctx p (apply ctx p f [x]) in
          out:=into apply ctx p !out group) xs;
        Some !out)
  | "iterate",[(Fn _ as f);seed] -> Some(stream ctx p (Iterate(true,f,seed)))
  | "cycle",[xs] ->
      (match xs with Dictionary _ -> error ctx p "Type" | _ -> ());
      (match into apply ctx p empty_list xs with
       | Seq v -> Some(stream ctx p (Cycle(v,0))) | _ -> assert false)
  | "limit",[Int n;xs] when iterable xs ->
      if Z.sign n<0 then error ctx p "Domain";
      Some(stream ctx p (Limit(n,xs)))
  | "zip",sources ->
      List.iter (function Dictionary _ -> error ctx p "Type"
        | xs -> if not (iterable xs) then error ctx p "Type") sources;
      let rows=stream ctx p (Zip sources) in
      Some(if List.exists lazy_input sources then rows else into apply ctx p empty_list rows)
  | _ -> None
