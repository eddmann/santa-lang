/- Santa §7.2. Application is shared by library callbacks and user calls. -/
import Patterns
import Regex

namespace Santa.Model

def operators := ["+", "-", "*", "/", "%", "<", ">", "<=", ">=", "==", "!="]
def services : List (String × Nat) := [
  ("type",1), ("int",1), ("uncons",1), ("unfold",2), ("require",2),
  ("breakable",1), ("memoize",1), ("split",2), ("upper",1), ("lower",1),
  ("regex_match",2), ("regex_match_all",2), ("md5",1)]

def builtins := services ++ operators.map (fun op => (op,2))

def install : M Unit := do
  for (op,n) in builtins do
    let f ← newFn ⟨.primitive op,n,some n,[]⟩
    bindAt op (← cell (some f))

/-- Installation fills an empty store in order, so a position in the table
    is the location of that standard binding. An alias has another location. -/
def standard (name : String) (addr : Nat) : Bool :=
  addr == builtins.findIdx (·.1 == name)

def restParam : V → Bool
  | .list [.str "rest",_] => true
  | _ => false

def closure (params : List Tree) (body : Tree) : M V := do
  let ctx := (← getStore).scope
  let captured : Scope := ⟨ctx.visible, ctx.later ++ ctx.forward, []⟩
  let rest := params.getLast?.any restParam
  let n := params.length - (if rest then 1 else 0)
  newFn ⟨.closure params body captured,n,if rest then none else some n,[]⟩

def wrapper (f : V) (target : Target) : M V := do
  let original ← callable f
  let count := Santa.Supply.holes original.slots
  let minimum := count + (original.minimum - original.slots.length)
  let maximum := original.maximum.map (fun n => count + (n - original.slots.length))
  newFn ⟨target,minimum,maximum,[]⟩

def breakable (action : M V) : M V := do
  try action catch
  | .stopped v => return v
  | sig => throw sig

def primitive (go : Dispatch) (name : String) (args : List V) : M V := do
  if operators.contains name then
    let [a,b] := args | fail "Arity"
    return ← binary name a b
  match name,args with
  | "type",[v] => return .str (tag v)
  | "uncons",[v] => go (.pull v)
  | "unfold",[seed,.fn f] => newSeq (.unfold seed (.fn f))
  | "breakable",[f] =>
    breakable (applyValues go f [])
  | "require",[.bool ok,.str code] =>
    if !["Type","Arity","Pattern","Domain","Empty","Hash","Numeric","ZeroDivision","Regex"].contains code then
      fail "Domain"
    if !ok then fail code
    return .nil
  | "memoize",[f] => wrapper f (.memo (← getStore).functions.size f)
  | "int",[.int n] => return .int n
  | "int",[.dec n] =>
    let v := (n.natAbs + scale / 2) / scale
    return .int (if n < 0 then -(v:Int) else v)
  | "int",[.bool b] => return .int (if b then 1 else 0)
  | "int",[.str s] =>
    let raw := Unicode.trim (← getStore).tables s
    let digits := if raw.startsWith "+" then raw.drop 1 else raw
    -- toInt? accepts a sign without digits.
    if raw.startsWith "+-" || raw == "-" then return .nil
    return (digits.toInt?.map Value.int).getD .nil
  | "split",[.str sep,.str s] =>
    let t := (← getStore).tables
    let parts := if sep.isEmpty then Unicode.units t s else s.splitOn sep
    return .list (parts.map Value.str)
  | "upper",[.str s] => return .str (Unicode.changeCase (← getStore).tables true s)
  | "lower",[.str s] => return .str (Unicode.changeCase (← getStore).tables false s)
  | "md5",[.str s] =>
    match (← getStore).digests.lookup s with
    | some answer => return .str answer
    | none => throw (.needDigest s)
  | "regex_match",[.str pat,.str s] | "regex_match_all",[.str pat,.str s] =>
    match Regex.search (← getStore).tables (name == "regex_match_all") pat s with
    | .error "Resource" => throw .exhausted
    | .error e => fail e
    | .ok parts => return .list (parts.map fun item => (item.map Value.str).getD .nil)
  | _,_ => fail "Type"

def invoke (go : Dispatch) (target : Target) (args : List V) : M V := do
  match target with
  | .primitive name => primitive go name args
  | .closure params body captured =>
    inScope captured do
      requirePattern go (.list [.str "list",.list params]) (.list args)
      try go (.tail body) catch
      | .returned x => return x
      | sig => throw sig
  | .compose f g =>
    let result ← applyValues go f args
    throw (.jump g [some result])
  | .memo id f =>
    let key := Value.list args
    checked key
    let cached := (← getStore).memo.find? fun x => x.1.1 == id && same x.1.2 key
    if let some (_,hit) := cached then return hit
    let value ← applyValues go f args
    modify fun st => {st with memo := ((id,key),value) :: st.memo}
    return value

def supply (go : Dispatch) (callee : V) (actual : List (Option V)) : M V := do
  let f ← callable callee
  let filled := Santa.Supply.fill f.slots actual
  if f.maximum.any (filled.length > ·) then fail "Arity"
  let slots := filled ++ List.replicate (f.minimum - filled.length) none
  if slots.any Option.isNone then return ← newFn {f with slots}
  invoke go f.target slots.reduceOption

/-- An ordinary call establishes one trampoline. The next tail call runs
    with the updated store and original caller environment. Each turn has
    the same remaining expression depth. Running out of turns is unknown. -/
def trampoline (go : Dispatch) : Nat → V → List (Option V) → M V
  | 0, _, _ => throw .exhausted
  | turns+1, f, args => ExceptT.mk fun st =>
    match ((supply go f args).run).run st with
    | (.error (.jump next actual), st') => ((trampoline go turns next actual).run).run st'
    | answer => answer

end Santa.Model
