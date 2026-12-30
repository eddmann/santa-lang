open Syntax
open Value

type sections = {
  ordinary:expr list;
  input:expr option;
  parts:(string * expr) list
}
type fixture = {slow:bool; local:sections}
type program = {global:sections; tests:fixture list}

let parts=["part_one";"part_two"]
let section_error e msg=raise (Static("Section",e.start,msg))
let misplaced n = Printf.sprintf "`%s` cannot go here." n
let marked = "Only `test` can be marked, and only as `@slow`."
let rec no_sections ?(reject=section_error) e =
  let check=no_sections ~reject in
  let pair a b=check a;check b in
  match e.node with
  | Section(_,n,_) -> reject e (misplaced n)
  | Lit _ | Name _ | Slot _ | Hole -> ()
  | Lambda(_,b,_) | Unary(_,b) | Assign(_,b) | Let(_,_,b) | Break b | Return b -> check b
  | Call(f,args) -> check f; List.iter (fun (_,e) -> check e) args
  | Binary(a,_,b) | Infix(a,_,_,b) | Index(a,b) -> pair a b
  | Range(a,b,_) -> check a; Option.iter check b
  | List xs | Set xs -> List.iter (fun (_,e) -> check e) xs
  | Dict items -> List.iter (fun (a,b) -> pair a b) items
  | If(_,x,a,b) -> pair x a; Option.iter check b
  | Match(x,arms) -> check x; List.iter (fun (_,g,b) -> Option.iter check g;check b) arms
  | Block body -> List.iter check body

(* A test lacks an expectation only once all of its items are known, yet the
   test itself starts earlier. Keep the first failure by position. *)
let validate ~core program =
  if core then List.iter no_sections program;
  let first=ref None in
  let reject e msg=match !first with
    | Some (old,_) when compare old.start e.start<=0 -> ()
    | _ -> first:=Some (e,msg) in
  let no_sections=no_sections ~reject in
  let solutions=List.filter_map (fun e -> match e.node with
    | Section(_,n,_) when List.mem n parts -> Some n | _ -> None) program in
  let tests=ref [] in
  let rec register top items =
    let ordinary=ref [] and found=ref [] in
    List.iter (fun e -> match e.node with
      | Section(attribute,"test",suite) when top ->
          if attribute<>None && attribute<>Some "slow" then reject e marked;
          let body=match suite.node with
            | Block items when suite.loc=suite.start -> items
            | _ -> reject e "`test` needs a block in braces."; [] in
          let local=register false body in
          if local.parts=[] then reject e "This test has nothing to check.";
          tests:={slow=attribute<>None;local}::!tests
      | Section(attribute,("input"|"part_one"|"part_two" as n),suite) ->
          if attribute<>None then reject e marked;
          if List.mem_assoc n !found then reject e (Printf.sprintf "`%s` appears twice." n);
          if not top && n<>"input" && not (List.mem n solutions)
          then reject e (Printf.sprintf "There is no `%s` to test." n);
          no_sections suite;
          found:=(n,suite)::!found
      | Section(_,n,_) -> reject e (misplaced n)
      | _ -> no_sections e; ordinary:=e::!ordinary) items;
    let get n=List.assoc_opt n !found in
    { ordinary=List.rev !ordinary;input=get "input";
      parts=List.filter_map (fun n -> Option.map (fun x -> n,x) (get n)) parts }
  in
  let global=register true program in
  Option.iter (fun (e,msg) -> section_error e msg) !first;
  {global;tests=List.rev !tests}

let input ctx env src =
  match src with None -> [] | Some e -> ["input",Eval.suite ctx env e]
let execute ctx env sections = Eval.setup ctx env sections.ordinary
let solutions ctx program env =
  let bindings=input ctx env program.global.input in
  let snapshot=Eval.extend env false bindings in
  List.map (fun (n,expr) ->
    n,(fun () -> isolated ctx.store (fun () -> Eval.suite ctx snapshot expr)))
    program.global.parts

type assertion = {expected:value;actual:value;passed:bool}
let test ctx std program fixture =
  let _,outer=execute ctx std program.global in
  let _,inner=execute ctx outer fixture.local in
  let bindings=input ctx inner fixture.local.input in
  let solutions=Eval.extend outer false bindings in
  let expectations=Eval.extend inner false bindings in
  List.map (fun (n,want) ->
    let solution=List.assoc n program.global.parts in
    let expected=isolated ctx.store (fun () -> Eval.suite ctx expectations want) in
    let actual=isolated ctx.store (fun () -> Eval.suite ctx solutions solution) in
    n,{expected;actual;passed=equal expected actual}) fixture.local.parts

(* Resolve the whole graph before setup. Each edge becomes a zero-argument
   call with an unspellable name so that normal closure capture still works.
   Bind the calls only in the standard environment, without CLI externals. *)
let normalize path =
  let path=if Filename.is_relative path then Filename.concat (Sys.getcwd ()) path else path in
  let step parts = function
    | "" | "." -> parts
    | ".." -> (match parts with [] -> [] | _::rest -> rest)
    | name -> name::parts in
  "/" ^ String.concat "/" (List.rev (List.fold_left step [] (String.split_on_char '/' path)))

(* The shortest path between two normalized ones, for diagnostics. *)
let relative directory path =
  let rec strip a b = match a,b with
    | x::xs,y::ys when x=y -> strip xs ys
    | _ -> List.map (fun _ -> "..") a @ b in
  let parts path=List.filter ((<>) "") (String.split_on_char '/' path) in
  String.concat "/" (strip (parts directory) (parts path))

let read_module path = In_channel.with_open_bin path In_channel.input_all

(* [keep] receives every source with the name that its positions carry. *)
let link ~core ?entry ?(read_module=read_module) ?(keep=fun _ _ -> ()) source =
  let modules=Hashtbl.create 8 and ordered=ref [] in
  (* Defer all link errors until the unit validates. Lambda capture analysis
     needs the final, unspellable binding name during parsing. *)
  let entry=Option.map normalize entry in
  let parse_unit ?file parent check text =
    let edges=ref [] in
    let module_key site ~raw path =
      let file=match parent with
        | None -> path
        | Some parent -> normalize (Filename.concat (Filename.dirname parent) path) in
      let key="$module:"^file in
      edges:=(site,raw,path,file,key)::!edges;
      key in
    keep file text;
    let unit=check (Parser.parse ?file ~module_key text) in
    unit,List.rev !edges in
  let rec resolve (site,raw,path,file,key) =
    let reject () = Parser.cannot_import site raw in
    if Option.is_none entry then reject ();
    if not ((String.starts_with ~prefix:"./" path || String.starts_with ~prefix:"../" path)
            && String.ends_with ~suffix:".santa" path)
       || String.contains path '\\' || String.contains path '\000'
    then reject ();
    match Hashtbl.find_opt modules file with
    | Some false -> raise (Static("Import",site,"Importing "^raw^" leads back to itself."))
    | Some true -> ()
    | None ->
        Hashtbl.add modules file false;
        let text=try read_module file
          with Sys_error _ -> reject () in
        let shown=Option.map (fun entry ->
          relative (Filename.dirname entry) file) entry in
        let body,edges=parse_unit ?file:shown (Some file)
          (fun body -> List.iter no_sections body; body) text in
        List.iter resolve edges;
        Hashtbl.replace modules file true;
        ordered := (key,body)::!ordered in
  Option.iter (fun file -> Hashtbl.add modules file false) entry;
  let program,edges=parse_unit entry (validate ~core) source in
  List.iter resolve edges;
  let instantiate standard =
    let bind env (key,body) =
      let cache=Eval.cell false None in
      let force ctx=match read_cell cache with
        | Some value -> value
        | None ->
            let value,_=Eval.setup ctx env body in
            write_cell ctx.store cache value;
            value in
      Eval.extend env false [key,Services.function_value (Module force) (0,Some 0)] in
    List.fold_left bind standard (List.rev !ordered) in
  program,instantiate

let core ?entry ?(optimized=true) ~standard source =
  let program,modules=link ~core:true ?entry source in
  let store={read=(fun _ -> None);emit=ignore;log=None} in
  let ctx={store;current="<top-level>";callers=[];library=None} in
  fst (execute ctx (modules (Eval.bootstrap ~optimized ctx standard)) program.global)
