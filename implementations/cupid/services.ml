open Value

let shape f =
  if f.slots=[] then f.minimum,f.maximum
  else
    let holes=List.fold_left (fun n x -> if Option.is_none x then n+1 else n) 0 f.slots in
    holes,Option.map (fun m -> m-List.length f.slots+holes) f.maximum
let function_value target (minimum,maximum) = Fn {target;minimum;maximum;slots=[];label=None}
let wrapper target f = function_value target (shape f)

let from_text s =
  let n=String.length s in
  let rec trim i left right =
    if i=n then left,right
    else let u,j=Unicode.decode s i in
      if Unicode.space u then trim j left right
      else trim j (min i left) j in
  let l,r=trim 0 n 0 in
  let rec digits i=i=r || (Lexer.digit s.[i] && digits (i+1)) in
  if l>=r then Nil else
  let start=if s.[l]='+' || s.[l]='-' then l+1 else l in
  if start>=r || not (digits start) then Nil else
  let ()=Memory.room (4*(r-start)) in
  let x=Z.of_string_base 10 (String.sub s start (r-start)) in
  Int(if s.[l]='-' then Z.neg x else x)

(* KMP over UTF-8 is equivalent to matching literal scalar substrings. *)
let iter_split separator s emit =
  let m=String.length separator in
  if m=0 then Unicode.iter_units s emit else
  let table=Array.make m 0 in
  let rec next j c =
    if separator.[j]=c then j+1
    else if j=0 then 0 else next table.(j-1) c in
  for i=1 to m-1 do table.(i)<-next table.(i-1) separator.[i] done;
  let rec loop start i j =
    if i=String.length s then emit start (i-start)
    else let j=next j s.[i] in
      if j=m then (emit start (i+1-m-start); loop (i+1) (i+1) 0)
      else loop start (i+1) j in
  loop 0 0 0

let codes = ["Type";"Arity";"Pattern";"Domain";"Empty";"Hash";
             "Numeric";"ZeroDivision";"Regex"]
let opt_str = function None -> Nil | Some s -> Str s

(* A service called by the program describes itself like a library function. *)
let refuse ctx p f args code = error (enter_library ctx p f args) p code

let invoke ctx p (f:callable) name args =
  match name,args with
  | "int",[Int _ as x] -> x
  | "int",[Bool x] -> integer (Bool.to_int x)
  | "int",[Dec x] -> Int(Z.of_float (Float.round x))
  | "int",[Str s] -> from_text s
  | "memoize",[Fn f as x] ->
      wrapper (Memo(x,fresh_memo ctx.store)) f
  | "unfold",[state;(Fn _ as step)] ->
      Traversal.stream (enter_library ctx p f args) p (Unfold(step,state))
  | "require",[Bool ok;Str code] ->
      if not (List.mem code codes) then refuse ctx p f args "Domain";
      if not ok then
        if ctx.library=None then error ctx p code ~message:"A `require` check failed."
        else error ctx p code;
      Nil
  | "split",[Str sep;Str s] ->
      Memory.room (String.length s);
      let out=V.Builder.create V.empty in
      iter_split sep s (fun i n -> V.Builder.add out (Str(String.sub s i n)));
      Seq(V.Builder.finish out)
  | "upper",[Str s] -> Str (Unicode.upper s)
  | "lower",[Str s] -> Str (Unicode.lower s)
  | "md5",[Str s] -> Str (Digest.to_hex (Digest.string s))
  | ("regex_match"|"regex_match_all"),[Str pat;Str s] ->
      (try list (List.map opt_str (Regex.run ~all:(name="regex_match_all") pat s))
       with Regex.Invalid -> refuse ctx p f args "Regex"
       | Regex.Exhausted ->
           error ctx p "Resource" ~message:"The search for this pattern takes too many steps.")
  | "read",[Str path] -> opt_str (ctx.store.read path)
  | "puts",xs ->
      let words=List.map text xs in
      Memory.room (List.fold_left (fun n s -> n+String.length s) 0 words);
      if xs<>[] then ctx.store.emit (String.concat " " words);
      Nil
  | op,[x;y] when List.mem op Parser.operators -> operator true ctx p op x y
  | _ -> refuse ctx p f args "Type"

let install name shape env =
  let value=function_value (Primitive name) shape in
  Names.add name {writable=false;builtin=true;delayed=None;contents=Some value;saved_in=base_epoch} env
let fixed n env name = install name (n,Some n) env
let initial () =
  let env=List.fold_left (fixed 1) Names.empty
    ["int";"memoize";"breakable";"upper";"lower";"md5"] in
  let env=List.fold_left (fixed 2) env
    ("split"::"require"::"regex_match"::"regex_match_all"::Parser.operators) in
  fixed 2 env "unfold"
let externals env = env |> install "puts" (0,None) |> install "read" (1,Some 1)
