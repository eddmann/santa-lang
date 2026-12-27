/- Executable evaluation over the tree produced by the Santa parser.
   An evaluator receives its recursive calls explicitly through Dispatch.
   The final fixed point decreases a depth budget on every such call. -/
import Apply

namespace Santa.Model

def simpleName : V → Option String
  | .list [.str "name",x] => some (symbol x)
  | _ => none

def direct : V → Bool
  | .list [.str "lambda",_,_] => true
  | .list [.str "call",.list [.str "name",.str "memoize"],
      .list [.list [.str "lambda",_,_]]] => true
  | _ => false

def declared : Nat → Tree → List String
  | 0,_ => []
  | n+1,p => match p with
    | .list [.str "name",x] | .list [.str "rest",x] => [symbol x]
    | .list [.str "tag",_,inner] | .list [.str "field",_,inner] => declared n inner
    | .list [.str "list",.list xs] | .list [.str "dictionary",.list xs] =>
      xs.flatMap (declared n)
    | _ => []

def declare (go : Dispatch) (node : Tree) (reserved : Option Nat) : M V := do
  let .list [_,p,.bool writable,init] := node | unsupported "declaration"
  if let some name := simpleName p then
    if direct init then
      let valid ← match init with
        | .list [.str "call",_,_] => do
          let (_,_,v) ← lookup "memoize"
          let target ← callable v
          pure (match target.target with | .primitive "memoize" => true | _ => false)
        | _ => pure true
      if valid then
        let pos ← match reserved with
          | some addr => pure addr
          | none => cell none writable
        let ctx := (← getStore).scope
        let captured := {ctx with visible := (name,pos)::ctx.visible}
        let value ← inScope captured (go (.eval init))
        putCell pos value
        bindAt name pos
        return value
  let value ← go (.eval init)
  requirePattern go p value writable
  return value

/-- Reverse scan preserves the nearest eligible declaration. An ordinary
    name blocks more distant candidates via a permanently empty cell. -/
def body (go : Dispatch) (tailPos : Bool) (nodes : List Tree) : M V := do
  let mut future : Names := []
  let mut todo : List (Tree × Names × Option Nat) := []
  for node in nodes.reverse do
    let remaining := future
    let mut reserved := none
    if let .list [.str "let",p,.bool writable,init] := node then
      for name in declared 512 p do
        let pos ← cell none writable
        if (simpleName p).isSome && direct init then reserved := some pos
        future := (name,pos) :: future
    todo := (node,remaining,reserved) :: todo
  let mut answer := Value.nil
  for (i,node,remaining,slot) in todo.enum do
    modify fun st => {st with scope := {st.scope with later := remaining}}
    match node with
    | .list [.str "let",_,_,_] => answer ← declare go node slot
    | _ => answer ← enter go (tailPos && i+1 == nodes.length) node
  return answer

def items (go : Dispatch) (nodes : List Tree) (isSet := false) :
    M (List (Option V)) := do
  let mut args := []
  for item in nodes do
    match item with
    | .list [.str "hole"] => args := none :: args
    | .list [.str "spread",inner] =>
      let xs ← go (.eval inner)
      let .list values ← go (.collect xs none) | fail "Type"
      for v in values do
        if isSet then checked v
        args := some v :: args
    | _ =>
      let v ← go (.eval item)
      if isSet then checked v
      args := some v :: args
  return args.reverse

def infixExpr (go : Dispatch) (tailPos : Bool) (op left right : Tree) : M V := do
  let x ← go (.eval left)
  match op with
  | .str "&&" => if truth x then return .bool (truth (← go (.eval right))) else return .bool false
  | .str "||" => if truth x then return .bool true else return .bool (truth (← go (.eval right)))
  | .str "??" => if isNil x then enter go tailPos right else return x
  | .str "|>" => callFrom go tailPos (← go (.eval right)) [some x]
  | .str ">>" =>
    let _ ← callable x
    let y ← go (.eval right)
    let _ ← callable y
    wrapper x (.compose x y)
  | .list [.str "infix",name] =>
    let (_,_,f) ← lookup (symbol name)
    callFrom go tailPos f [some x,some (← go (.eval right))]
  | .str operator => binary operator x (← go (.eval right))
  | _ => unsupported "operator"

def eval (go : Dispatch) (tailPos : Bool) (node : Tree) : M V := do
  match node with
  | .list [.str "body",.list nodes] =>
    let ctx := (← getStore).scope
    inScope {ctx with later := []} (body go tailPos nodes)
  | .list [.str "let",_,_,_] => declare go node none
  | .list [.str "value",x] => return x
  | .list [.str "name",name] | .list [.str "operator",name] =>
    let (_,_,v) ← lookup (symbol name)
    return v
  | .list [.str "assign",name,rhs] =>
    let (addr,writable,_) ← lookup (symbol name)
    if !writable then fail "Immutable"
    let v ← go (.eval rhs)
    putCell addr v
    return v
  | .list [.str "lambda",.list params,expr] => closure params expr
  | .list [.str "returnable",inner] => enter go tailPos inner
  | .list [.str "return",inner] => throw (.returned (← go (.tail inner)))
  | .list [.str "break",inner] => throw (.stopped (← go (.eval inner)))
  | .list [.str "call",callee,.list params] =>
    let f ← go (.eval callee)
    let args ← items go params
    callFrom go tailPos f args
  | .list [.str "index",xs,k] =>
    let original ← go (.eval xs)
    index go original (← go (.eval k))
  | .list [.str "binary",op,a,b] => infixExpr go tailPos op a b
  | .list [.str "prefix",.str op,expr] =>
    let x ← go (.eval expr)
    match op,x with
    | "!",_ => return .bool (!truth x)
    | "-",.int i => return .int (-i)
    | "-",.dec i => return .dec (-i)
    | "..",.int i => return .range i none false
    | _,_ => fail "Type"
  | .list [.str "if",p,condition,yes,no] =>
    let x ← go (.eval condition)
    if isNil p then return ← enter go tailPos (if truth x then yes else no)
    if !isNil x then
      let (res,_) ← ((decompose go false 512 [] p x).run).run []
      if let .ok pairs := res then
        return ← inScope (← getStore).scope do
          bindNames pairs
          enter go tailPos yes
    enter go tailPos no
  | .list [.str "match",expr,.list arms] => choose go tailPos (← go (.eval expr)) arms
  | .list [.str "list",.list nodes] =>
    return .list (← items go nodes).reduceOption
  | .list [.str "set",.list nodes] =>
    let values := (← items go nodes true).reduceOption
    let unique := values.foldl (fun (xs : List V) x => if xs.any (same x) then xs else x::xs) []
    return .set unique.reverse
  | .list [.str "dictionary",.list entries] =>
    let mut d := []
    for entry in entries do
      let .list [k,v] := entry | unsupported "dictionary entry"
      let key ← go (.eval k)
      checked key
      let value ← go (.eval v)
      d := insert d key value
    return .dict d
  | .list [.str "section",_,_,_] => fail "Section"
  | _ => unsupported ("node " ++ display node)

def step (go : Dispatch) : Dispatch
  | .eval node => eval go false node
  | .tail node => eval go true node
  | .call f args => trampoline go 1000000 f args
  | .pull xs => pull go xs
  | .collect xs n => collect go xs n

def run : Nat → Dispatch
  | 0 => fun _ => throw .exhausted
  | depth+1 => fun request => step (run depth) request

/-- Linking is static. An uncalled function or an untaken branch can still
    require a module. Reject the entire tree before any evaluation. -/
def hasImport : Tree → Bool
  | .list [.str "import", .str _] => true
  | .list xs => xs.attach.any fun x => hasImport x.val
  | _ => false
termination_by tree => sizeOf tree
decreasing_by
  have h := List.sizeOf_lt_of_mem x.property
  simp_wf
  omega

def bootstrap (depth : Nat) (standard : Tree) : M Unit := do
  if hasImport standard then unsupported "imports"
  install
  let .list [.str "body",.list nodes] := standard | unsupported "library"
  let _ ← body (run depth) false nodes

def script (depth : Nat) (tree : Tree) : M V := do
  if hasImport tree then unsupported "imports"
  try run depth (.eval tree) catch
  | .returned _ | .stopped _ => fail "Control"
  | sig => throw sig

end Santa.Model
