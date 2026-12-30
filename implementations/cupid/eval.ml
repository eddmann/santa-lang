open Syntax
open Value
open Services

(* Captures have two distinct maps. Ordinary lookups use visible names first.
   A forward reference is only a fallback, so an inner declaration can
   override it even though it did not exist when the outer lambda was made. *)
type scope = {
  mutable visible:env; slots:value list;
  inherited:cell option Names.t;
  mutable later:cell option Names.t;
  in_function:bool; bundled:bool
}
let root ?(bundled=false) visible = {visible;slots=[];bundled;inherited=Names.empty;later=Names.empty;in_function=false}
let cell ?(born=base_epoch) writable contents = {contents;delayed=None;writable;builtin=false;saved_in=born}
let extend ?(born=base_epoch) env writable pairs =
  List.fold_left (fun e (n,v) -> Names.add n (cell ~born writable (Some v)) e) env pairs
(* Look for a similar name only when the error is reported. *)
let unknown name = Printf.sprintf "Unknown name `%s`." name
let resolve ctx scope p name =
  let c=match Names.find_opt name scope.visible with
    | Some c -> Some c
    | None -> Option.join (Names.find_opt name scope.inherited) in
  match c,Option.bind c read_cell with
  | Some c,Some v -> c,v
  | None,_ -> error ctx p "Name" ~message:(unknown name)
  | _ -> error ctx p "Name" ~message:(Printf.sprintf "`%s` has no value yet." name)
let lookup ctx scope p n = snd (resolve ctx scope p n)

let lambda ctx scope title self params body {refs;direct} =
  let capture (visible,forward) n =
    let binding=if n=title && Option.is_some self then self
      else Names.find_opt n scope.visible in
    match binding with
    | Some c -> Names.add n c visible,forward
    | None ->
        let candidate=match Names.find_opt n scope.later with
          | Some near -> near
          | None -> Option.join (Names.find_opt n scope.inherited) in
        match candidate with
        | Some c -> visible,Names.add n (Some c) forward
        | None -> visible,forward in
  let visible,forward=List.fold_left capture (Names.empty,Names.empty) refs in
  (* Optimize only the shipped definition, never a dynamic replacement. *)
  let target=User {title;bundled=scope.bundled;standard=Option.is_some ctx.library;params;body;visible;forward;direct} in
  let shape=match List.rev params with
    | {pat=Rest _;_}::ps -> List.length ps,None
    | _ -> let n=List.length params in n,Some n in
  function_value target shape
let memo_candidate = function
  | {node=Call({node=Name "memoize";_},[false,({node=Lambda _;_} as f)]);_} -> Some f
  | _ -> None
let candidate e = match e.node with Lambda _ -> true | _ -> Option.is_some (memo_candidate e)

(* Scan the direct declarations backwards. A non-function binding is a
   barrier. A possible memoized binding is confirmed only when reached. *)
let reserve store items =
  let add (later,plan) e = match e.node with
    | Section _ -> later,plan
    | Let(mut,{pat=Bind name;_},init) when candidate init ->
        let c=cell ~born:(epoch store) mut None in
        Names.add name (Some c) later,(e,later,Some c)::plan
    | Let(_,pat,_) ->
        let extended=List.fold_left (fun env n -> Names.add n None env)
          later (pattern_names [] pat) in
        extended,(e,later,None)::plan
    | _ -> later,(e,later,None)::plan in
  snd (List.fold_left add (Names.empty,[]) (List.rev items))

exception Return_value of value
exception Tail of context * pos * value * value option list

let rec name_of (f:callable) = match f.label,f.target with
  | Some(name,_),_ | None,Primitive name -> Some name
  | None,User {title;_} when title<>"<lambda>" -> Some title
  | None,Memo(Fn f,_) -> name_of f
  | _ -> None
let excess ctx p (f:callable) max got =
  let left=max-List.length (List.filter Option.is_some f.slots) in
  error ctx p "Arity" ~message:(Printf.sprintf "%s takes %s, but got %d."
    (Option.fold ~none:"This function" ~some:(Printf.sprintf "`%s`") (name_of f))
    (match left with 0 -> "no arguments" | 1 -> "1 argument" | n -> Printf.sprintf "%d arguments" n) got)
let cannot_use ctx p op x =
  error ctx p "Type" ~message:(Printf.sprintf "Cannot use `%s` on %s." op (kind x))
let not_callable ctx p x =
  if ctx.library=None then error ctx p "Type" ~message:(Printf.sprintf "Cannot call %s." (kind x))
  else error ctx p "Type"

let supply ctx p (f:callable) actual =
  match f.slots,f.minimum,actual with
  | [],0,[] -> Ok []
  | [],1,[Some a] -> Ok [a]
  | [],2,[Some a;Some b] -> Ok [a;b]
  | [],3,[Some a;Some b;Some c] -> Ok [a;b;c]
  | _ ->
      let rec fill acc old args=match old,args with
        | [],_ -> List.rev_append acc args
        | _,[] -> List.rev_append acc old
        | None::rest,x::xs -> fill (x::acc) rest xs
        | x::rest,_ -> fill (x::acc) rest args in
      let slots=fill [] f.slots actual in
      let n=List.length slots in
      (match f.maximum with
       | Some max when n>max -> excess ctx p f max (List.length actual)
       | _ -> ());
      if n<f.minimum then Result.Error (Fn{f with slots=slots @ List.init (f.minimum-n) (fun _ -> None)})
      else if List.exists Option.is_none slots then Result.Error (Fn{f with slots})
      else Ok (List.map Option.get slots)

(* One trampoline per non-tail call. Dynamic handlers and outstanding memo
   writes are explicit data and survive elimination of Santa call frames. *)
type action =
  | Done of value
  | Again of context * pos * bool * value * value option list
  | Cache of memo * key * value * value option list
  | Protect of value

type pending = Write of memo * key | Handler
let actuals args=List.map Option.some args
let finish store waiting result =
  List.iter (function
    | Handler -> ()
    | Write(cache,k) -> write_memo store cache k result) waiting;
  result
let rec handle store pending v ctx p = match pending with
  | [] -> raise (Break_value(v,ctx,p))
  | Write _::rest -> handle store rest v ctx p
  | Handler::rest -> finish store rest v

(* Library callbacks already have concrete arguments. If there are no
   stored slots and the minimum arity is met exactly, no option list or
   supply pass is needed. Retain the trampoline even on this path. *)
let rec apply ctx p fn args =
  match fn with
  | Fn ({slots=[];minimum;_} as f) when List.length args=minimum ->
      ready [] false ctx p f args
  | _ -> dispatch [] false ctx p fn (actuals args)
and call tail ctx p fn slots =
  if tail then raise (Tail(ctx,p,fn,slots));
  dispatch [] false ctx p fn slots
and dispatch pending tail ctx p fn args =
  let f=match fn with Fn f -> f | x -> not_callable ctx p x in
  match supply ctx p f args with
  | Error partial -> finish ctx.store pending partial
  | Ok args -> ready pending tail ctx p f args
and ready pending tail ctx p f args =
  match step tail ctx p f args with
  | Done v | exception Return_value v -> finish ctx.store pending v
  | Again(ctx,p,tail,fn,args) -> dispatch pending tail ctx p fn args
  | Cache(cache,k,target,args) ->
      dispatch (Write(cache,k)::pending) tail ctx p target args
  | Protect body -> dispatch (Handler::pending) tail ctx p body []
  | exception Tail(ctx,p,fn,args) -> dispatch pending true ctx p fn args
  | exception Break_value(v,origin,site) -> handle ctx.store pending v origin site
  | exception (Stack_overflow | Out_of_memory | Z.Overflow) -> resource ctx p
and step tail ctx p (f:callable) args =
  Memory.tick ();
  match f.target,args with
  | Module force,_ -> Done (force ctx)
  | Primitive "breakable",[Fn _ as body] -> Protect body
  | Primitive n,_ -> Done (weigh (Services.invoke ctx p f n args))
  | Compose(a,b),_ ->
      let ctx=if f.label=None then ctx else enter_library ctx p f args in
      let v=apply ctx p a args in Again(ctx,p,tail,b,[Some v])
  | Memo(target,cache),_ ->
      let k=KList (List.map (key ctx p) args) in
      (match find_memo cache k with
       | Some x -> Done x
       | None -> Cache(cache,k,target,actuals args))
  | User closure,_ ->
      let local=if closure.standard then enter_library ctx p f args
        else (
          let callers=if tail && ctx.library=None && ctx.current<>"<top-level>"
            then ctx.callers else (ctx.current,caller ctx p)::ctx.callers in
          {ctx with current=closure.title;callers;library=None}) in
      let fast=if closure.bundled then Fast.run apply local p closure.title args
        (* A loop declined at its entry would decline at every later step. *)
        else if tail && ctx.current=closure.title then None
        else Numeric.tail_loop closure args in
      match fast with Some v -> Done (weigh v) | None ->
      let rec bind env ps args=match ps,args with
        | [],[] -> env
        | [{pat=Rest n;_}],rest ->
            (match n with Some name -> extend env false [name,list rest] | None -> env)
        | {pat=Bind name;_}::ps,x::xs ->
            bind (Names.add name (cell false (Some x)) env) ps xs
        | {pat=Wild;_}::ps,_::xs -> bind env ps xs
        | pat::ps,x::xs ->
            let pairs=Pattern.binding apply local pat x in
            bind (extend env false pairs) ps xs
        | _ -> assert false in
      let visible=if closure.direct then closure.visible
        else bind closure.visible closure.params args in
      let slots=if closure.direct then args else [] in
      let scope={visible;slots;inherited=closure.forward;later=Names.empty;in_function=true;bundled=false} in
      Done(eval local scope true closure.body)
and body ctx scope tail items =
  let rec loop result = function
    | [] -> result
    | (e,later,reservation)::rest ->
        scope.later<-later;
        let tail=tail && rest=[] in
        let v=match e.node with
          | Let(mut,pat,init) -> declare ctx scope reservation mut pat init
          | _ -> eval ctx scope tail e in
        loop v rest
  in loop Nil (reserve ctx.store items)
and declare ctx scope reservation mut pat init =
  let special=match pat.pat,init.node with
    | Bind name,Lambda(params,b,refs) -> Some(name,params,b,refs,None)
    | Bind name,_ ->
        (match memo_candidate init,Names.find_opt "memoize" scope.visible with
         | Some {node=Lambda(params,b,refs);_},Some {builtin=true;contents=Some memo;_} ->
             Some(name,params,b,refs,Some memo)
         | _ -> None)
    | _ -> None in
  match special with
  | Some(name,params,b,refs,memo) ->
      let c=match reservation with Some c -> c | None -> cell ~born:(epoch ctx.store) mut None in
      let fn=lambda ctx scope name (Some c) params b refs in
      let value=match memo with Some target -> apply ctx init.loc target [fn] | None -> fn in
      c.contents<-Some value;
      scope.visible<-Names.add name c scope.visible; value
  | None ->
      let value=eval ctx scope false init in
      let pairs=Pattern.binding apply ctx pat value in
      scope.visible<-extend ~born:(epoch ctx.store) scope.visible mut pairs; value
and eval ctx scope tail e =
  let run x=eval ctx scope false x and result x=eval ctx scope tail x in
  let p=e.loc in
  match e.node with
  | Lit l -> literal l
  | Name name -> lookup ctx scope p name
  | Slot i -> List.nth scope.slots i
  | Hole | Section _ -> assert false
  | Lambda(params,b,refs) -> lambda ctx scope "<lambda>" None params b refs
  | Let(mut,pat,init) -> declare ctx scope None mut pat init
  | Assign(n,rhs) ->
      let c,_=resolve ctx scope p n in
      if not c.writable then error ctx p "Immutable" ~message:(
        Printf.sprintf "Cannot change `%s`. Declare it with `let mut` to allow that." n);
      let value=run rhs in
      write_cell ctx.store c value; value
  | Block [({node=Let _;_} as item)] -> body ctx {scope with later=Names.empty} tail [item]
  | Block [item] -> eval ctx {scope with later=Names.empty} tail item
  | Block items -> body ctx {scope with later=Names.empty} tail items
  | Return operand ->
      let v=eval ctx scope scope.in_function operand in
      if not scope.in_function then error ctx p "Control" ~message:"`return` has no function to leave.";
      raise (Return_value v)
  | Break operand ->
      let v=run operand in raise (Break_value(v,ctx,p))
  | If(pat,subject,yes,no) ->
      let x=run subject in
      let accepted=match pat with
        | None -> if truth x then Some [] else None
        | Some _ when x=Nil -> None
        | Some pat -> Result.to_option (Pattern.decompose apply ctx false pat (Pattern.view x)) in
      (match accepted with
       | Some pairs -> eval ctx {scope with visible=extend scope.visible false pairs} tail yes
       | None -> Option.fold ~none:Nil ~some:result no)
  | Match(subject,arms) ->
      let view=Pattern.view (run subject) in
      let rec attempt = function
        | [] -> Nil
        | (pat,guard,branch)::rest ->
            match Pattern.decompose apply ctx true pat view with
            | Error _ -> attempt rest
            | Ok pairs ->
                let inner={scope with visible=extend scope.visible false pairs} in
                if Option.fold ~none:true ~some:(fun g -> truth (eval ctx inner false g)) guard
                then eval ctx inner tail branch else attempt rest
      in attempt arms
  | Unary(op,x) ->
      (match op,run x with
       | "!",v -> Bool(not (truth v))
       | "-",Int i -> whole (Z.neg i)
       | "-",Dec d -> decimal ctx p (-.d)
       | _,v -> cannot_use ctx p op v)
  | Range(a,b,c) ->
      let x=run a in let y=Option.map run b in
      (match x,y with
       | Int start,None -> Interval(start,None,c)
       | Int start,Some(Int stop) -> Interval(start,Some stop,c)
       | _,None -> cannot_use ctx p ".." x
       | _,Some y -> misuse false ctx p (if c then "..=" else "..") x y "Type")
  | Binary(a,op,b) ->
      let x=run a in
      (match op with
       | "??" -> if x=Nil then result b else x
       | "&&" -> Bool(truth x && truth (run b))
       | "||" -> Bool(truth x || truth (run b))
       | "|>" -> let fn=run b in call tail ctx p fn [Some x]
       | ">>" ->
           let y=run b in
           (match x,y with
            | Fn f,Fn _ -> wrapper (Compose(x,y)) f
            | _ -> misuse false ctx p op x y "Type")
       | _ -> let y=run b in operator false ctx p op x y)
  | Infix(a,n,site,b) ->
      let x=run a in let fn=lookup ctx scope site n in let y=run b in
      call tail ctx p fn [Some x;Some y]
  | Index(xs,k) ->
      let xs=run xs in let k=run k in Traversal.index apply ctx p xs k
  | Call(callee,[]) -> call tail ctx p (run callee) []
  | Call(callee,[false,x]) when x.node<>Hole ->
      let fn=run callee in call tail ctx p fn [Some(run x)]
  | Call(callee,[false,x;false,y]) when x.node<>Hole && y.node<>Hole ->
      let fn=run callee in let a=run x in call tail ctx p fn [Some a;Some(run y)]
  | Call(callee,[false,x;false,y;false,z]) when x.node<>Hole && y.node<>Hole && z.node<>Hole ->
      let fn=run callee in let a=run x in let b=run y in
      call tail ctx p fn [Some a;Some b;Some(run z)]
  | Call(callee,args) ->
      let fn=run callee in
      let rev=ref [] in
      let add x=rev:=Some x::!rev in
      List.iter (fun (spread,e) ->
        match e.node with
        | Hole -> rev:=None::!rev
        | _ ->
            let x=run e in
            if spread then splice ctx e.start add x else add x) args;
      call tail ctx p fn (List.rev !rev)
  | List [] -> Seq V.empty
  | List [false,e] -> Seq(V.singleton (run e))
  | List [false,a;false,b] -> let x=run a in list [x;run b]
  | List [false,a;false,b;false,c] ->
      let x=run a in let y=run b in list [x;y;run c]
  | List items ->
      let values=V.Builder.create V.empty in
      let append=V.Builder.add values in
      List.iter (fun (spread,e) ->
        let x=run e in
        match x with
        | Seq xs when spread -> V.Builder.splice values xs
        | _ when spread -> splice ctx e.start append x
        | _ -> append x) items;
      Seq(V.Builder.finish values)
  | Set items ->
      let values=ref empty in
      List.iter (fun (spread,e) ->
        let add x=values:=insert !values (key ctx e.start x) x Nil in
        let x=run e in
        if spread then splice ctx e.start add x else add x) items;
      Members !values
  | Dict entries ->
      Dictionary(List.fold_left (fun t (k,v) ->
        let x=run k in let checked=key ctx k.start x in
        let value=run v in insert t checked x value) empty entries)

and splice ctx p add xs =
  if not (iterable xs) && ctx.library=None then
    error ctx p "Type" ~message:(Printf.sprintf "Cannot spread %s." (kind xs));
  within ctx p (fun () ->
    Traversal.iter apply ctx p (fun x -> Memory.tick (); add x) xs)

let boundary f =
  try f () with
  | Break_value(_,ctx,p) -> error ctx p "Control" ~message:"`break` has nothing to stop."

let setup ?(bundled=false) ctx env items =
  let scope=root ~bundled env in
  let value=boundary (fun () -> body ctx scope false items) in
  value,scope.visible

let suite ctx env e = boundary (fun () -> eval ctx (root env) false e)
let bootstrap ?(optimized=true) ctx source =
  let items=Parser.parse source in
  let site={origin={anchor=origin;name=""};caller=origin;given=[]} in
  let _,env=setup ~bundled:(optimized && source=Standard.source)
    {ctx with library=Some site} (Services.initial ()) items in
  Names.iter (fun name cell -> match cell.contents with
    | Some (Fn f) when name_of f<>Some name ->
        let stored=List.length (List.filter Option.is_some f.slots) in
        cell.contents<-Some (Fn {f with label=Some(name,stored)})
    | _ -> ()) env;
  env
