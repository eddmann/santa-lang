open Syntax
open Lexer

type context = {body:bool; before_block:bool; trailing:bool}
let inside = {body=false;before_block=false;trailing=false}
let statement = {inside with body=true}
let operators = ["+";"-";"*";"/";"%";"==";"!=";"<";"<=";">";">="]
let tags = ["Nil";"Boolean";"Integer";"Decimal";"String";"List";"Set";"Dictionary";
            "BoundedRange";"UnboundedRange";"LazySequence";"Function"]
let make loc node = Memory.tick (); {start=loc;loc;node}
let int s = Z.of_string_base 10 s

let unavailable p path = raise (Static ("Import",p,"No resolver for "^path))
let parse ?file ?(module_key=unavailable) source =
  let tokens = lex ?file source and i = ref 0 in
  let peek () = tokens.(!i) in
  let kind () = (peek ()).kind and pos () = (peek ()).pos in
  let next () = tokens.(min (!i+1) (Array.length tokens-1)) in
  let take () = let t=peek () in if t.kind<>"eof" then incr i; t in
  let accept k = if kind ()=k then (incr i;true) else false in
  let fail msg = syntax (pos ()) msg in
  let expect k = if not (accept k) then fail ("Expected "^k) in
  let name () = if kind ()<>"name" then fail "Expected a name"; (take ()).data in
  let sep () = while accept ";" do () done in
  let comma stop f =
    let rec loop acc =
      if accept stop then List.rev acc
      else let x=f () in
        if accept "," then loop (x::acc)
        else (expect stop; List.rev (x::acc))
    in loop [] in
  let number () =
    let neg=accept "-" in
    let t=take () in
    match t.kind with
    | "integer" -> LInt (if neg then Z.neg (int t.data) else int t.data)
    | "decimal" -> let d=float_of_string t.data in LDec (if neg then -.d else d)
    | _ -> syntax t.pos "Expected a number" in
  let literal () = match kind () with
    | "str" -> LStr (take ()).data
    | "true"|"false" -> LBool ((take ()).kind="true")
    | "nil" -> incr i; LNil
    | "-"|"integer"|"decimal" -> number ()
    | _ -> fail "Expected a literal" in
  let pattern_group matching params =
    let names=Hashtbl.create 8 in
    let bind p n =
      if Hashtbl.mem names n then syntax p ("Duplicate binding "^n);
      Hashtbl.add names n (); n in
    let rest () = if accept "_" then None
      else let p=pos () in Some (bind p (name ())) in
    let rec pattern () =
      let at=pos () in
      let pat=match kind () with
        | "_" -> incr i; Wild
        | "name" ->
            let n=name () in
            if accept "(" then (
              if not (List.mem n tags) then syntax at ("Unknown tag "^n);
              let p=pattern () in expect ")"; Tag(n,p))
            else Bind (bind at n)
        | "[" -> incr i; Array (patterns "]" false)
        | "#{" ->
            incr i;
            let keys=Hashtbl.create 8 and tail=ref None in
            let fields=comma "}" (fun () ->
              if Option.is_some !tail then fail "Rest field must be last";
              if accept ".." then (tail:=Some (rest ()); None)
              else (
                let at=pos () and quoted=kind ()="str" in
                let key=if quoted then (take ()).data else name () in
                if Hashtbl.mem keys key then syntax at "Duplicate key";
                Hashtbl.add keys key ();
                let p=if accept ":" then pattern ()
                  else if quoted then fail "Expected :"
                  else {at;pat=Bind (bind at key)} in
                Some(key,p))) in
            Fields (List.filter_map Fun.id fields,Option.join !tail)
        | _ when matching ->
            (match literal () with
             | LInt a when kind ()=".." || kind ()="..=" ->
                 let incl=(take ()).kind="..=" in
                 let b=if incl || kind ()="-" || kind ()="integer" then
                   let p=pos () in match number () with LInt b -> Some b
                    | _ -> syntax p "Expected integer endpoint"
                   else None in PRange(a,b,incl)
             | l -> Literal l)
        | _ -> fail "Expected a binding pattern"
      in {at;pat}
    and patterns stop last =
      let seen=ref false in
      comma stop (fun () ->
        if last && !seen then fail "Rest parameter must be last";
        let at=pos () in
        if accept ".." then (
          if !seen then syntax at "Duplicate rest pattern";
          seen:=true; {at;pat=Rest(rest ())})
        else pattern ())
    in if params then patterns "|" true else [pattern ()] in
  let pattern m = List.hd (pattern_group m false) in

  (* Subregions are lifted by their own productions. Walk only across
     edges that remain part of the same placeholder expression. *)
  let fresh=ref 0 in
  let lift e =
    let args=ref [] in
    let rec visit e =
      let node=match e.node with
        | Hole ->
            incr fresh;
            let n="$"^string_of_int !fresh in
            args:={at=e.loc;pat=Bind n}::!args; Name n
        | Unary(op,x) -> Unary(op,visit x)
        | Binary(_ ,">>",_) -> e.node
        | Binary(a,"|>",b) -> Binary(visit a,"|>",b)
        | Binary(a,op,b) -> let a=visit a in Binary(a,op,visit b)
        | Infix(a,op,p,b) -> let a=visit a in Infix(a,op,p,visit b)
        | Range(a,b,c) -> let a=visit a in Range(a,Option.map visit b,c)
        | Call(f,xs) -> Call(visit f,xs)
        | Index(xs,k) -> Index(visit xs,k)
        | _ -> e.node in {e with node}
    in let x=visit e in
    if !args=[] then x else make x.start (Syntax.lambda (List.rev !args) x) in
  let continues ctx = not (ctx.body && (peek ()).newline)
      || List.mem (kind ()) ["|>";">>";"??"] in
  let can_start ctx = continues ctx &&
    match kind () with
    | "{" -> not ctx.before_block
    | "("|"["|"#{"|"if"|"match"|"import"|"name"|"integer"|"decimal"|"str"|"nil"
    | "true"|"false"|"!"|"_"|"|"|"||" -> true
    | k -> List.mem k operators in
  (* A single bar only ever delimits lambda parameters, whose commas do not
     separate arguments. *)
  let minus_call () =
    let rec check j depth params = match tokens.(j).kind with
      | "eof" -> false
      | "["|"("|"{"|"#{" -> check (j+1) (depth+1) params
      | "]"|")"|"}" -> if depth=0 then false else check (j+1) (depth-1) params
      | "|" when depth=0 -> check (j+1) depth (not params)
      | "," when depth=0 && not params -> true
      | _ -> check (j+1) depth params
    in kind ()="(" && (List.mem (next ()).kind [")";".."] || check (!i+1) 0 false) in
  let power = function
    | "??" -> 1 | "||" -> 2 | "&&" -> 3 | "=="|"!=" -> 4
    | "<"|"<="|">"|">=" -> 5 | "|>" -> 6 | ">>" -> 7 | ".."|"..=" -> 8
    | "+"|"-" -> 9 | "*"|"/"|"%"|"\096" -> 10 | _ -> 0 in
  let braces=Hashtbl.create 16 in
  let rec expr ctx =
    let p=pos () in
    if accept "let" then (
      let mut=accept "mut" in
      let pat=pattern false in expect "=";
      make p (Let(mut,pat,region ctx)))
    else if kind ()="name" && (next ()).kind="=" && not (ctx.body && (next ()).newline)
    then (let n=name () in incr i; make p (Assign(n,region ctx)))
    else binary ctx 1
  and region ctx = lift (expr ctx)
  and binary ctx min_power =
    let rec loop left =
      let op=kind () and prec=power (kind ()) in
      if prec<min_power || not (continues ctx) || (op="|>" && ctx.trailing)
      then left
      else (
        let loc=(take ()).pos in
        let node = match op with
          | "\096" ->
              let p=pos () in let n=name () in expect "\096";
              Infix(left,n,p,binary ctx 11)
          | ".."|"..=" ->
              let c=op="..=" in
              let infix=List.mem (power (kind ())) [2;3;4;5] in
              let b=if c || (can_start ctx && not infix)
                then Some(binary ctx 9) else None in
              Range(left,b,c)
          | _ ->
              let right=binary ctx (if op="??" then prec else prec+1) in
              let a=if op=">>" then lift left else left in
              let b=if op=">>" || op="|>" then lift right else right in
              Binary(a,op,b)
        in loop {loc;start=left.start;node})
    in loop (prefix ctx)
  and prefix ctx =
    let p=pos () in
    if accept "!" then make p (Unary("!",prefix ctx))
    else if accept "-" then (
      if can_start ctx && not (minus_call ()) then make p (Unary("-",prefix ctx))
      else postfix ctx (make p (Name "-")) false)
    else postfix ctx (primary ctx) false
  and postfix ctx e just_called =
    if not (continues ctx) then e else
    let p=pos () in
    if accept "(" then (
      let args=items inside true ")" in
      let loc=match e.node with Name n when List.mem n operators -> e.loc | _ -> e.start in
      postfix ctx {start=e.start;loc;node=Call(e,args)} true)
    else if accept "[" then (
      let key=region inside in expect "]";
      postfix ctx {start=e.start;loc=p;node=Index(e,key)} false)
    else if kind ()="|" then (
      let arg=false,lambda {ctx with trailing=true} in
      let call=match e.node with
        | Call(f,args) when just_called -> {e with node=Call(f,args@[arg])}
        | _ -> make e.start (Call(e,[arg])) in
      postfix ctx call false)
    else e
  and primary ctx =
    let p=pos () in match kind () with
    | "integer"|"decimal"|"true"|"false"|"nil"|"str" -> make p (Lit (literal ()))
    | "import" ->
        incr i;
        if kind () <> "str" then fail "Expected a literal module path";
        let key = module_key p (take ()).data in
        make p (Call(make p (Name key),[]))
    | "name" -> make p (Name (name ()))
    | "_" -> incr i; make p Hole
    | op when List.mem op operators -> incr i; make p (Name op)
    | "(" ->
        incr i; let x=expr inside in expect ")"; {x with start=p}
    | "[" -> incr i; make p (List (items inside false "]"))
    | "{" ->
        (* Reuse nested brace decisions, including failures, when the outer
           parse falls back from Set to Block. Reparsing would be exponential. *)
        (match Hashtbl.find_opt braces !i with
         | Some (Ok e,after) -> i:=after; e
         | Some (Error failure,_) -> raise failure
         | None ->
             let old= !i in incr i;
             let e=try Ok (make p (Set (items statement false "}")))
               with Static(_,r,_) as bad_set ->
                 i:=old; (try Ok (block ()) with Static(_,q,_) as bad_block ->
                   Error (if r>q then bad_set else bad_block)) in
             Hashtbl.add braces old (e,!i);
             match e with Ok e -> e | Error failure -> raise failure)
    | "#{" ->
        incr i;
        let entries=comma "}" (fun () ->
          if kind ()="name" && List.mem (next ()).kind [",";"}"] then (
            let p=pos () in let n=name () in make p (Lit (LStr n)),make p (Name n))
          else let key=region inside in expect ":"; key,region inside) in
        make p (Dict entries)
    | "|"|"||" -> lambda ctx
    | "if" ->
        incr i;
        let pat=if accept "let" then (let pat=pattern false in expect "=";Some pat)
          else None in
        let cond=region {ctx with before_block=true} in
        let yes=block () in
        let no=if accept "else" then Some (if kind ()="if" then primary ctx else block ())
          else None in make p (If(pat,cond,yes,no))
    | "match" ->
        incr i;
        let subject=region {ctx with before_block=true} in
        expect "{";
        let rec arms acc =
          if accept "}" then List.rev acc else
          let pat=pattern true in
          let guard=if accept "if" then Some(region {inside with before_block=true}) else None in
          let arm=block () in ignore (accept ","); arms ((pat,guard,arm)::acc)
        in make p (Match(subject,arms []))
    | _ -> fail "Expected an expression"
  and items ctx call stop =
    comma stop (fun () ->
      let start=pos () in
      let spread=accept ".." in
      let x=expr ctx in
      match x.node with
      | Hole when spread -> syntax x.loc "A placeholder cannot be spread"
      | Hole when call -> false,x
      | _ ->
          (* A spread requests its elements at "..". Keep the original
             expression's loc for errors while evaluating the operand. *)
          let x=lift x in
          spread,(if spread then {x with start} else x))
  and lambda ctx =
    let p=pos () in
    let params=if accept "||" then [] else (expect "|"; pattern_group false true) in
    make p (Syntax.lambda params (suite ctx))
  and suite ctx = if kind ()="{" then block () else region ctx
  and block () = let p=pos () in expect "{"; make p (Block (body "}"))
  and body stop =
    let rec loop acc =
      sep ();
      if kind ()=stop then (incr i; List.rev acc)
      else (
        let p=pos () in
        let x=if accept "return" then make p (Return(region statement))
          else if accept "break" then make p (Break(region statement))
          else if kind ()="@" || kind ()="name" && (next ()).kind=":" && not (next ()).newline then (
            let attr=if accept "@" then (let a=name () in sep ();Some a) else None in
            let n=name () in expect ":"; make p (Section(attr,n,suite statement)))
          else region statement in
        if kind ()<>stop && kind ()<>";" && not (peek ()).newline then
          fail "Expected a statement separator";
        loop (x::acc))
    in loop []
  in
  let program=
    try body "eof" with Stack_overflow ->
      raise (Static ("Resource",pos (),"Source is nested too deeply")) in
  Array.iter (fun t ->
    if t.kind="decimal" && not (Float.is_finite (float_of_string t.data)) then
      raise (Static("Numeric",t.pos,"Decimal literal outside binary64 range"))) tokens;
  program
