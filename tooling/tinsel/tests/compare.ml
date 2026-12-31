open Santa_lang
open Syntax
let rec patt p =
  let pat = match p.pat with
    | Tag (s,p) -> Tag (s,patt p)
    | Array ps -> Array (List.map patt ps)
    | Fields (xs,r) -> Fields (List.map (fun (key,p)-> key,patt p) xs,r)
    | (Bind _|Wild|Rest _|Literal _|PRange _) as other -> other
  in {at=origin; pat}
let rec expr e =
  let item (sp,x)=sp,expr x in
  let node=match e.node with
  | (Lit _|Name _|Slot _|Hole) as v -> v
  | Lambda (ps,x,c) -> Lambda (List.map patt ps,expr x,c)
  | Call (f,xs) -> Call (expr f,List.map item xs)
  | Index (a,b) -> Index(expr a,expr b)
  | Unary (s,x) -> Unary (s,expr x)
  | Binary(a,s,b) -> Binary(expr a,s,expr b)
  | Infix(a,s,_,b) -> Infix(expr a,s,origin,expr b)
  | Range (a,b,f) -> Range(expr a,Option.map expr b,f)
  | List xs -> List (List.map item xs)
  | Set xs -> Set (List.map item xs)
  | Dict xs -> Dict (List.map (fun (k,v) -> expr k,expr v) xs)
  | Let (m,p,x) -> Let (m,patt p,expr x)
  | Assign(n,x) -> Assign(n,expr x)
  | Return x -> Return (expr x)
  | Break x -> Break (expr x)
  | If (p,a,b,c) -> If(Option.map patt p,expr a,expr b,Option.map expr c)
  | Match(x,arms) -> Match(expr x,List.map (fun (p,g,y) -> patt p,Option.map expr g,expr y) arms)
  | Block xs -> Block(List.map expr xs)
  | Section(a,n,x) -> Section(a,n,expr x)
 in {start=origin;loc=origin;node}
let parse file =
  Parser.parse ~module_key:(fun _ ~raw:_ path -> "$import:" ^ path)
    (In_channel.with_open_bin file In_channel.input_all) |> List.map expr

(* Optional independent oracle. Keep spans out of the comparison, including
   those inside bindings, match arms, lambdas and backtick applications. *)
let () =
  for i = 1 to (Array.length Sys.argv - 1) / 2 do
    let input = Sys.argv.(i * 2 - 1) and output = Sys.argv.(i * 2) in
    try
      if parse input <> parse output then failwith ("changed tree: " ^ input)
    with Static (code, pos, message) ->
      Printf.ksprintf failwith "%s: %s %i:%i %s" input code pos.line pos.column message
  done
