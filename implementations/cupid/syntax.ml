(* [file] names an imported source relative to the entry's directory. *)
type pos = {line:int; column:int; file:string option}
type literal = LNil | LBool of bool | LInt of Z.t | LDec of float | LStr of string
type pattern = { at:pos; pat:pat }
and pat =
  | Bind of string | Wild | Rest of string option
  | Literal of literal | PRange of Z.t * Z.t option * bool
  | Tag of string * pattern | Array of pattern list
  | Fields of (string * pattern) list * string option

type captures = {refs:string list; direct:bool}

type expr = { start:pos; loc:pos; node:node }
and node =
  | Lit of literal | Name of string | Slot of int | Hole
  | Lambda of pattern list * expr * captures
  | Call of expr * item list | Index of expr * expr
  | Unary of string * expr | Binary of expr * string * expr
  | Infix of expr * string * pos * expr
  | Range of expr * expr option * bool
  | List of item list | Set of item list | Dict of (expr * expr) list
  | Let of bool * pattern * expr | Assign of string * expr
  | Return of expr | Break of expr
  | If of pattern option * expr * expr * expr option
  | Match of expr * (pattern * expr option * expr) list
  | Block of expr list | Section of string option * string * expr
and item = bool * expr

exception Static of string * pos * string
let origin = {line=1;column=1;file=None}

let rec pattern_names acc pat = match pat.pat with
  | Bind n | Rest (Some n) -> n::acc
  | Tag(_,p) -> pattern_names acc p
  | Array ps -> List.fold_left pattern_names acc ps
  | Fields(fs,rest) ->
      List.fold_left (fun a (_,p) -> pattern_names a p)
        (Option.fold ~none:acc ~some:(fun n -> n::acc) rest) fs
  | _ -> acc

(* Capture only free names. A declaration hides earlier bindings after its
   initializer. In particular, ordinary forward references and self-reference
   still go through dynamic reservation and capture at the definition site. *)
module References = Set.Make(String)
let lambda params body =
  let names=ref References.empty in
  let bind bound pat=List.fold_left (fun acc n -> References.add n acc)
    bound (pattern_names [] pat) in
  let parameters=List.fold_left bind References.empty params in
  (* Only small immutable argument groups can use slots. If a parameter
     needs a location (assignment, capture, indirect infix use) or could be
     shadowed, retain the ordinary cell path for this entire lambda. *)
  let direct=ref (params<>[] && List.length params<=4 &&
    List.for_all (fun p -> match p.pat with Bind _ | Wild -> true | _ -> false) params) in
  let add bound n =
    if not (References.mem n bound) then names:=References.add n !names in
  let indirect bound n =
    if References.mem n parameters then direct:=false;
    add bound n in
  let rec visit bound e =
    let walk=visit bound in
    match e.node with
    | Lit _ | Hole | Slot _ -> ()
    | Name n -> add bound n
    | Lambda(_,_,nested) -> List.iter (indirect bound) nested.refs
    | Assign(n,e) -> indirect bound n; walk e
    | Let(_,_,e) -> direct:=false; walk e
    | Unary(_,e) | Break e | Return e | Section(_,_,e) -> walk e
    | Binary(a,_,b) | Index(a,b) -> walk a;walk b
    | Infix(a,n,_,b) -> walk a;indirect bound n;walk b
    | Range(a,b,_) -> walk a;Option.iter walk b
    | Call(f,args) -> walk f;List.iter (fun (_,x) -> walk x) args
    | List xs | Set xs -> List.iter (fun (_,x) -> walk x) xs
    | Dict entries -> List.iter (fun (k,v) -> walk k;walk v) entries
    | If(None,cond,yes,no) -> walk cond;walk yes;Option.iter walk no
    | If(Some pat,cond,yes,no) ->
        direct:=false;walk cond;visit (bind bound pat) yes;Option.iter walk no
    | Match(x,arms) ->
        direct:=false;walk x;
        List.iter (fun (pat,g,b) ->
          let branch=visit (bind bound pat) in Option.iter branch g;branch b) arms
    | Block items ->
        ignore(List.fold_left (fun bound item ->
          visit bound item;
          match item.node with Let(_,p,_) -> bind bound p | _ -> bound) bound items) in
  visit parameters body;
  let rec lower e =
    let item (spread,x)=spread,lower x in
    let node=match e.node with
      | Name n ->
          let rec find i = function
            | [] -> e.node
            | {pat=Bind name;_}::_ when name=n -> Slot i
            | _::rest -> find (i+1) rest in
          find 0 params
      | Lit _ | Slot _ | Hole | Lambda _ -> e.node
      | Section(a,n,v) -> Section(a,n,lower v)
      | Assign(n,v) -> Assign(n,lower v)
      | Unary(op,a) -> Unary(op,lower a)
      | Break v -> Break(lower v)
      | Return v -> Return(lower v)
      | Binary(a,op,b) -> Binary(lower a,op,lower b)
      | Index(a,b) -> Index(lower a,lower b)
      | Infix(a,op,p,b) -> Infix(lower a,op,p,lower b)
      | Range(a,b,c) -> Range(lower a,Option.map lower b,c)
      | Call(f,args) -> Call(lower f,List.map item args)
      | List xs -> List(List.map item xs)
      | Set xs -> Set(List.map item xs)
      | Dict xs -> Dict(List.map (fun (k,v) -> lower k,lower v) xs)
      | If(None,x,a,b) -> If(None,lower x,lower a,Option.map lower b)
      | Block items -> Block(List.map lower items)
      | If _ | Let _ | Match _ -> assert false in
    {e with node} in
  Lambda(params,(if !direct then lower body else body),
    {refs=References.elements !names;direct= !direct})
