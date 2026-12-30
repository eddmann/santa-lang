open Syntax
module Names = Map.Make(String)
module Order = Map.Make(Int)
module V = Vector

(* This projection doubles as a hashability check. Canonicalize nested sets,
   but retain the actual key object in the insertion order index. *)
type key =
  | KNil | KBool of bool | KInt of Z.t | KDec of float | KStr of string
  | KList of key list | KSet of key list
module Keys = Map.Make(struct type t = key let compare = Stdlib.compare end)

(* Memo lookups never need insertion order. Hash the same canonical keys as
   ordinary collections, including sorted sets. The default polymorphic hash
   stops after ten nodes and misses much of a typical nested argument list.
   Always compare the full key, even on a collision. *)
module MemoKeys = Hashtbl.MakeSeeded(struct
  type t = key
  let equal a b = Stdlib.compare a b = 0
  let seeded_hash seed k = Hashtbl.seeded_hash_param 128 512 seed k
end)

(* Locations hold only an identity token, never a link to an undo log. *)
type epoch = unit ref
let base_epoch=ref ()
type snapshot = { epoch:epoch; mutable undo:(unit -> unit) list }
type journal = snapshot option

type value =
  | Nil | Bool of bool | Int of Z.t | Dec of float | Str of string
  | Seq of value V.t | Members of table | Dictionary of table
  | Interval of Z.t * Z.t option * bool
  | Stream of cursor
  | Fn of callable
and table = { index:int Keys.t; entries:(value * value) Order.t; next:int; count:int }
and cursor = {
  step:producer; ended:bool; saved:value V.t; site:pos
}
and producer =
  | Text of string * int
  | Unfold of value * value
  | Select of string * value * value
  | Flatten of value * value * value
  | Limit of Z.t * value
  | Skip of Z.t * value
  | Iterate of bool * value * value
  | Cycle of value V.t * int
  | Zip of value list
and callable = {
  target:target; minimum:int; maximum:int option; slots:value option list
}
and target =
  | Module of (context -> value)
  | Primitive of string
  | User of closure
  | Compose of value * value
  | Memo of value * memo
and closure = {
  title:string; standard:bool; bundled:bool; visible:env; forward:cell option Names.t;
  params:pattern list; body:expr; direct:bool
}
and memo_layer = { entries_by_key:value MemoKeys.t; parent:memo_layer option }
and memo = { mutable cache:memo_layer; mutable cached_in:epoch }
and cell = {
  writable:bool; builtin:bool; mutable contents:value option; mutable delayed:value Lazy.t option; mutable saved_in:epoch
}
and env = cell Names.t
and context = {
  store:store; current:string; callers:frame list; library:library_site option
}
and store = {
  emit:string -> unit;
  read:string -> string option;
  mutable log: journal
}
and frame = string * pos
(* A delayed contract belongs to the constructor. A user callback's
   caller is the consumer, even through multiple nested stream stages. *)
and library_site = {anchor:pos; caller:pos}
let at ctx p = match ctx.library with None -> p | Some site -> site.anchor
let caller ctx p = match ctx.library with None -> p | Some site -> site.caller
let enter_library ctx p = match ctx.library with
  | Some _ -> ctx
  | None -> {ctx with library=Some {anchor=p;caller=p}}
let enter_stream ctx p anchor = {ctx with library=Some {anchor;caller=caller ctx p}}
let frames ctx p = (ctx.current,at ctx p)::ctx.callers
exception Break_value of value * context * pos
exception Error of string * pos * string * frame list
let error ctx p ?message code =
  let message=match message,code with
    | Some msg,_ -> msg
    | _, "Type" -> "Incompatible argument or operand types"
    | _, "Arity" -> "Too many arguments"
    | _, "Pattern" -> "Value does not match the required pattern"
    | _, "Hash" -> "Value cannot be used as a key"
    | _, "Numeric" -> "Decimal outside finite binary64 range"
    | _, "ZeroDivision" -> "Division by zero"
    | _, "Domain" -> "Argument outside allowed domain"
    | _, "Empty" -> "Operation requires a nonempty input"
    | _, "Regex" -> "Invalid regular expression"
    | _, "Resource" -> "Storage or recursion limit exceeded"
    | _ -> code^" error"
  in raise (Error(code,at ctx p,message,frames ctx p))

(* A new cell or memo belongs to the current branch. Only the first write
   to a location inherited from outside the branch needs rollback. Nested
   snapshots restore the previous owner as well as the old value. *)
let epoch store = match store.log with None -> base_epoch | Some log -> log.epoch
let memo_layer parent = {entries_by_key=MemoKeys.create ~random:true 8;parent}
let fresh_memo store = {cache=memo_layer None;cached_in=epoch store}
let find_memo memo k =
  let rec lookup layer =
    match MemoKeys.find_opt layer.entries_by_key k,layer.parent with
    | None, Some parent -> lookup parent
    | value, _ -> value
  in lookup memo.cache

(* Delayed materialisation is pure. A completed private edit session may
   never be observed again. Snapshot both representations on first write. *)
let read_cell cell = match cell.delayed with
  | None -> cell.contents
  | Some delayed ->
      cell.contents<-Some (Lazy.force delayed);
      cell.delayed<-None;
      cell.contents

let save_cell store cell =
  (match store.log with
   | Some log when cell.saved_in != log.epoch ->
       let previous=cell.saved_in and old=cell.contents and saved=cell.delayed in
       log.undo<-(fun () -> cell.contents<-old; cell.delayed<-saved; cell.saved_in<-previous)::log.undo;
       cell.saved_in<-log.epoch
   | _ -> ())

let write_cell store cell v =
  save_cell store cell;
  cell.delayed<-None;
  cell.contents<-Some v

let defer_cell store cell delayed =
  save_cell store cell;
  cell.contents<-None;
  cell.delayed<-Some delayed

let write_memo store memo k v =
  (match store.log with
   | Some log when memo.cached_in != log.epoch ->
       let previous=memo.cached_in and old=memo.cache in
       log.undo<-(fun () -> memo.cache<-old; memo.cached_in<-previous)::log.undo;
       (* Keep inherited entries readable but never mutate them. A branch
          pays only for new writes and rollback drops this whole layer. *)
       memo.cache<-memo_layer (Some old);
       memo.cached_in<-log.epoch
   | _ -> ());
  MemoKeys.replace memo.cache.entries_by_key k v

let isolated store f =
  let previous=store.log and log={epoch=ref ();undo=[]} in
  store.log<-Some log;
  Fun.protect f ~finally:(fun () ->
    List.iter (fun undo -> undo ()) log.undo;
    store.log<-previous)

let literal = function
  | LNil -> Nil | LBool b -> Bool b | LInt i -> Int i
  | LDec d -> Dec (if d=0. then 0. else d) | LStr s -> Str s
let tag = function
  | Nil -> "Nil" | Bool _ -> "Boolean" | Int _ -> "Integer"
  | Dec _ -> "Decimal" | Str _ -> "String" | Seq _ -> "List"
  | Members _ -> "Set" | Dictionary _ -> "Dictionary"
  | Interval(_,None,_) -> "UnboundedRange" | Interval _ -> "BoundedRange"
  | Stream _ -> "LazySequence" | Fn _ -> "Function"
let truth = function
  | Nil | Bool false | Dec 0. | Str "" -> false
  | Seq v -> V.length v<>0
  | Int n -> not (Z.equal n Z.zero)
  | Members t | Dictionary t -> not (Keys.is_empty t.index)
  | _ -> true
let list xs = Seq(V.of_list xs)
let integer i = Int(Z.of_int i)
let require_int ctx p = function Int n -> n | _ -> error ctx p "Type"
let require_string ctx p = function Str s -> s | _ -> error ctx p "Type"
let require_fn ctx p = function Fn f -> f | _ -> error ctx p "Type"

(* Host limits surface as exceptions. Report them where the work began, with
   the Santa frames that led there. *)
let resource ctx p = error ctx p "Resource"
let within ctx p f = try f () with Stack_overflow | Out_of_memory -> resource ctx p

(* Large Strings and Integers bypass the minor heap, and a few outweigh many
   small steps. Count them towards the memory budget as they appear. *)
let huge i = not (Obj.is_int (Obj.repr i)) && Z.size i*Memory.word>Memory.large
let whole i = if huge i then Memory.check 0; Int i

(* GMP aborts the process when it cannot allocate. Its scratch space for a
   product, a division or a conversion is several times its operands. *)
let scratch i = if huge i then Memory.room_for (Z.size i) 8
let digits i = scratch i; Z.to_string i

let weigh x =
  (match x with
   | Str s when String.length s>Memory.large -> Memory.check 0
   | Int i when huge i -> Memory.check 0
   | _ -> ());
  x

let rec project ctx p = function
  | Nil -> KNil | Bool b -> KBool b | Int n -> KInt n | Dec d -> KDec d
  | Str s -> KStr s | Seq xs -> KList (List.map (project ctx p) (V.to_list xs))
  | Members t ->
      Memory.room_for t.count 9;
      KSet (List.map fst (Keys.bindings t.index))
  | _ -> error ctx p "Hash"
let key ctx p x =
  try project ctx p x with Stack_overflow | Out_of_memory -> resource ctx p

let empty = {index=Keys.empty;entries=Order.empty;next=0;count=0}
let insert t k x v =
  Memory.tick ();
  match Keys.find_opt k t.index with
  | Some i ->
      let first,_=Order.find i t.entries in
      {t with entries=Order.add i (first,v) t.entries}
  | None ->
      let i=t.next in
      {index=Keys.add k i t.index;entries=Order.add i (x,v) t.entries;next=i+1;count=t.count+1}
let lookup t k =
  Option.map (fun i -> snd (Order.find i t.entries)) (Keys.find_opt k t.index)
let merge ctx p a b =
  Order.fold (fun _ (x,v) t -> insert t (key ctx p x) x v) b.entries a
let remove t k =
  match Keys.find_opt k t.index with
  | None -> t
  | Some i -> {t with index=Keys.remove k t.index;entries=Order.remove i t.entries;count=t.count-1}

let rec equal a b = a==b || match a,b with
  | Bool a,Bool b -> a=b
  | Int a,Int b -> Z.equal a b
  | Dec a,Dec b -> a=b
  | Str a,Str b -> String.equal a b
  | Interval(a,b,c),Interval(x,y,z) -> Z.equal a x && Option.equal Z.equal b y && c=z
  | Seq a,Seq b -> V.equal equal a b
  | Members a,Members b -> Keys.equal (fun _ _ -> true) a.index b.index
  | Dictionary a,Dictionary b ->
      Keys.equal (fun i j ->
        equal (snd (Order.find i a.entries)) (snd (Order.find j b.entries))) a.index b.index
  | Fn a, Fn b -> a==b
  | Stream a, Stream b -> a==b
  | _ -> false

let order ctx p a b = match a,b with
  | Str x,Str y -> String.compare x y
  | Int x,Int y -> Z.compare x y
  | Dec x,Dec y -> Float.compare x y
  | Int x,Dec y -> Q.compare (Q.of_bigint x) (Q.of_float y)
  | Dec x,Int y -> Q.compare (Q.of_float x) (Q.of_bigint y)
  | _ -> error ctx p "Type"

(* Try successive precisions, with exact rational arithmetic to round at a
   given decimal place. A power-of-two boundary can have asymmetric rounding
   intervals, so also consider the other neighbour. *)
let decimal_string d =
  if d=0. then "0.0" else
  let x=abs_float d in
  let q=Q.of_float x in
  let num=Q.num q and den=Q.den q in
  let digits n=String.length (Z.to_string n) in
  let scale e =
    if e>0 then num,Z.mul den (Z.pow (Z.of_int 10) e)
    else Z.mul num (Z.pow (Z.of_int 10) (-e)),den in
  let rec choose e =
    let a,b=scale e in
    let l,r=Z.ediv_rem a b in
    let h=Z.succ l in
    let cmp=Z.compare (Z.shift_left r 1) b in
    let first,second=if cmp<0 || cmp=0 && not (Z.testbit l 0) then l,h else h,l in
    let works n=float_of_string (Z.to_string n^"e"^string_of_int e)=x in
    if works first then first,e
    else if works second then second,e
    else choose (e-1)
  in
  let n,e=choose (digits num - digits den) in
  let s=Z.to_string n in
  let k=String.length s+e in
  let unsigned=if e>=0 then s^String.make e '0'^".0"
    else if k<=0 then "0."^String.make (-k) '0'^s
    else String.sub s 0 k^"."^String.sub s k (-e) in
  if d<0. then "-"^unsigned else unsigned

let escape = function
  | '"' -> "\\\"" | '\\' -> "\\\\" | '\n' -> "\\n" | '\r' -> "\\r"
  | '\t' -> "\\t" | '\b' -> "\\b" | _ -> "\\f"
let add_quoted b s =
  let start=ref 0 in
  Memory.add b "\"";
  for i=0 to String.length s-1 do
    match s.[i] with
    | '"' | '\\' | '\n' | '\r' | '\t' | '\b' | '\012' as c ->
        Memory.add_sub b s !start (i- !start);
        Memory.add b (escape c);
        start:=i+1
    | _ -> ()
  done;
  Memory.add_sub b s !start (String.length s- !start);
  Memory.add b "\""

(* One buffer serves all levels. Joining the text of each level would copy
   the innermost items once per enclosing collection. *)
let rec add_display b x =
  let add=Memory.add b in
  let items opening iter show =
    let first=ref true in
    add opening;
    iter (fun x -> if !first then first:=false else add ", "; show x) in
  match x with
  | Nil -> add "nil" | Bool x -> add (string_of_bool x) | Int i -> add (digits i)
  | Dec d -> add (decimal_string d) | Str s -> add_quoted b s
  | Interval(lo,hi,c) ->
      add (digits lo); add (if c then "..=" else "..");
      Option.iter (fun hi -> add (digits hi)) hi
  | Fn _ -> add "<Function>" | Stream _ -> add "<LazySequence>"
  | Seq xs -> items "[" (fun f -> V.iter f xs) (add_display b); add "]"
  | Members t ->
      items "#[" (fun f -> Order.iter (fun _ (k,_) -> f k) t.entries) (add_display b); add "]"
  | Dictionary t ->
      items "#{" (fun f -> Order.iter (fun _ kv -> f kv) t.entries)
        (fun (k,v) -> add_display b k; add ": "; add_display b v);
      add "}"
let display x = let b=Buffer.create 80 in add_display b x; Memory.contents b
let text = function Str s -> s | Int i -> digits i | x -> display x
let concat a b =
  Memory.tick ();
  Memory.room (String.length a+String.length b);
  a^b

let finite ctx p x =
  if not (Float.is_finite x) then error ctx p "Numeric";
  if x=0. then 0. else x
let decimal ctx p d = Dec (finite ctx p d)
let as_float ctx p = function
  | Int i -> finite ctx p (Z.to_float i)
  | Dec d -> d
  | _ -> error ctx p "Type"
let repeat ctx p append zero xs n =
  if Z.sign n<0 then error ctx p "Domain";
  let rec loop acc power n =
    if Z.equal n Z.zero then acc else
    let acc=if Z.testbit n 0 then append acc power else acc in
    if Z.equal n Z.one then acc else loop acc (append power power) (Z.shift_right n 1)
  in loop zero xs n

(* Bound the operations that can demand an arbitrarily large result. *)
let max_bits = 1 lsl 28
let multiply ctx p a b =
  if not (Z.fits_int a && Z.fits_int b) && Z.numbits a+Z.numbits b>max_bits then resource ctx p;
  scratch a; scratch b;
  Z.mul a b
let divide a b = scratch a; Z.fdiv a b
let shift_left ctx p a n =
  if Z.sign a=0 then a
  else if Z.gt n (Z.of_int (max_bits-Z.numbits a)) then resource ctx p
  else (Memory.room (Z.to_int n/8); Z.shift_left a (Z.to_int n))

(* Allocate the result at once. Doubling would fill most of the memory before
   an oversized request could fail. *)
let repeat_text ctx p s n =
  if Z.sign n<0 then error ctx p "Domain";
  let size=String.length s in
  if Z.gt (Z.mul (Z.of_int size) n) (Z.of_int Sys.max_string_length) then resource ctx p;
  if size=0 then "" else
  let total=size*Z.to_int n in
  Memory.room total;
  let out=Bytes.create total in
  let rec fill known =
    if known<total then (
      Bytes.blit out 0 out known (min known (total-known)); fill (2*known)) in
  if total>0 then (Bytes.blit_string s 0 out 0 size; fill size);
  Bytes.unsafe_to_string out

let operator ctx p op a b =
  try match op,a,b with
  | "==",_,_ -> Bool(equal a b)
  | "!=",_,_ -> Bool(not (equal a b))
  | "<",_,_ -> Bool(order ctx p a b < 0)
  | "<=",_,_ -> Bool(order ctx p a b <= 0)
  | ">",_,_ -> Bool(order ctx p a b > 0)
  | ">=",_,_ -> Bool(order ctx p a b >= 0)
  | "+", Str s,x -> Str(concat s (text x))
  | "+", Seq a,Seq b -> Memory.tick (); Seq(V.append a b)
  | "+", Members a,Members b -> Members(merge ctx p a b)
  | "+", Dictionary a,Dictionary b -> Dictionary(merge ctx p a b)
  | "-", Members a,Members b -> Members(Keys.fold (fun k _ a -> remove a k) b.index a)
  | "*", Seq xs, Int n when V.length xs=1 && Z.geq n (Z.of_int 32) ->
      if not (Z.fits_int n) then resource ctx p;
      Seq(V.make (Z.to_int n) (V.get xs 0))
  | "*", Seq xs, Int n -> Seq(repeat ctx p V.append V.empty xs n)
  | "*", Str s, Int n -> Str(repeat_text ctx p s n)
  | ("/"|"%"),Int _,Int b when Z.equal b Z.zero -> error ctx p "ZeroDivision"
  | "+",Int a,Int b -> whole (Z.add a b)
  | "-",Int a,Int b -> whole (Z.sub a b)
  | "*",Int a,Int b -> whole (multiply ctx p a b)
  | "/",Int a,Int b -> whole (divide a b)
  | "%",Int a,Int b -> whole (Z.sub a (Z.mul b (divide a b)))
  | ("+"|"-"|"*"|"/"),(Int _|Dec _),(Int _|Dec _) ->
      if op="/" && not (truth b) then error ctx p "ZeroDivision";
      let x=as_float ctx p a in let y=as_float ctx p b in
      decimal ctx p (match op with "+" -> x+.y | "-" -> x-.y | "*" -> x*.y | _ -> x/.y)
  | _ -> error ctx p "Type"
  with Stack_overflow | Out_of_memory -> resource ctx p
