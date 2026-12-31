/- A pure store-passing machine. Effects live under ExceptT so a transfer
   retains writes from the expression that triggered it. -/
import Values
import Unicode
import Supply

namespace Santa.Model

inductive Signal where
  | error (code : String)
  | returned (value : V)
  | stopped (value : V)
  | jump (f : V) (args : List (Option V))
  | needDigest (text : String)
  | exhausted
  | unsupported (feature : String)
  deriving Repr

abbrev Names := List (String × Nat)
structure Scope where
  visible : Names := []
  forward : Names := []
  later : Names := []

inductive Target where
  | primitive (name : String)
  | closure (params : List Tree) (body : Tree) (scope : Scope)
  | compose (first second : V)
  | memo (id : Nat) (inner : V)

structure Function where
  target : Target
  minimum : Nat
  maximum : Option Nat
  slots : List (Option V) := []

inductive Cursor where
  | unfold (seed step : V)
  | replay (items : List V) (tail : Option V)

structure Cell where
  value : Option V
  writable : Bool

structure Store where
  tables : Unicode.Tables := {}
  digests : List (String × String) := []
  scope : Scope := {}
  cells : Array Cell := #[]
  functions : Array Function := #[]
  streams : Array Cursor := #[]
  memo : List ((Nat × V) × V) := []
  suffixLimit : Nat := 2048
  pulls : Nat := 0
  output : Array String := #[]

abbrev M := ExceptT Signal (StateM Store)

def fail {α} (code : String) : M α := throw (.error code)
def unsupported {α} (s : String) : M α := throw (.unsupported s)
def getStore : M Store := get

def inScope {α} (scope : Scope) (act : M α) : M α := do
  let saved := (← getStore).scope
  modify fun st => {st with scope}
  try act finally modify fun st => {st with scope := saved}

def cell (value : Option V) (writable := false) : M Nat := do
  let addr := (← getStore).cells.size
  modify fun st => {st with cells := st.cells.push ⟨value,writable⟩}
  return addr

def bindAt (name : String) (pos : Nat) : M Unit :=
  modify fun st => {st with scope := {st.scope with visible := (name,pos) :: st.scope.visible}}

def putCell (addr : Nat) (v : V) : M Unit :=
  modify fun st => {st with cells := st.cells.modify addr (fun c => {c with value := some v})}

def lookup (name : String) : M (Nat × Bool × V) := do
  let st ← getStore
  let some addr := (st.scope.visible ++ st.scope.forward).lookup name | fail "Name"
  let some ⟨some v,writable⟩ := st.cells[addr]? | fail "Name"
  return (addr,writable,v)

def newFn (fn : Function) : M V := do
  let id := (← getStore).functions.size
  modify fun st => {st with functions := st.functions.push fn}
  return .fn id

def callable (v : V) : M Function := do
  let .fn id := v | fail "Type"
  let some f := (← getStore).functions[id]? | fail "Type"
  return f

def newSeq (stream : Cursor) : M V := do
  let id := (← getStore).streams.size
  modify fun st => {st with streams := st.streams.push stream}
  return .seq id

def checked (v : V) : M Unit := unless hashable v do fail "Hash"

inductive Request where
  | eval (node : Tree)
  | tail (node : Tree)
  | call (callee : V) (args : List (Option V))
  | pull (xs : V)
  | collect (xs : V) (quota : Option Nat) (members := false)

abbrev Dispatch := Request → M V

def enter (go : Dispatch) (tailPos : Bool) (node : Tree) : M V :=
  go (if tailPos then .tail node else .eval node)

def callFrom (go : Dispatch) (tailPos : Bool) (callee : V) (args : List (Option V)) : M V :=
  if tailPos then throw (.jump callee args) else go (.call callee args)

def applyValues (go : Dispatch) (f : V) (args : List V) : M V :=
  go (.call f (args.map some))

def decRound (n : Int) (d : Nat) : M V := do
  let some v := roundUnits n d | fail "Numeric"
  return .dec v

def promote (x : V) : M Int := do
  let some n := numeric x | fail "Type"
  let some v := roundUnits n 1 | fail "Numeric"
  return v

def arith (op : String) (a b : V) : M V := do
  if let (.int i, .int j) := (a,b) then
    match op with
    | "+" => return .int (i+j)
    | "-" => return .int (i-j)
    | "*" => return .int (i*j)
    | "/" | "%" =>
      if j == 0 then fail "ZeroDivision"
      let q := if j < 0 then (-i) / (-j) else i / j
      return .int (if op == "/" then q else i - j*q)
    | _ => fail "Type"
  if !["+","-","*","/"].contains op || (numeric a).isNone || (numeric b).isNone then fail "Type"
  if op == "/" && numeric b == some 0 then fail "ZeroDivision"
  let x ← promote a
  let y ← promote b
  match op with
  | "+" => decRound (x+y) 1
  | "-" => decRound (x-y) 1
  | "*" => decRound (x*y) scale
  | "/" =>
    if y == 0 then fail "ZeroDivision"
    decRound ((if y < 0 then -x else x) * scale) y.natAbs
  | _ => fail "Type"

def relate (op : String) (ord : Ordering) : V :=
  .bool (match op with
  | "<" => ord == .lt
  | ">" => ord == .gt
  | "<=" => ord != .gt
  | _ => ord != .lt)

def binary (op : String) (a b : V) : M V := do
  match op, a, b with
  | "==", _, _ => return .bool (same a b)
  | "!=", _, _ => return .bool (!same a b)
  | "..", .int x, .int y | "..=", .int x, .int y => return .range x (some y) (op == "..=")
  | "+", .str s, _ => return .str (s ++ text b)
  | "+", .list xs, .list ys => return .list (xs ++ ys)
  | "+", .set xs, .set ys => return .set (xs ++ ys.filter fun y => !xs.any (same y))
  | "-", .set xs, .set ys => return .set (xs.filter fun x => !ys.any (same x))
  | "+", .dict xs, .dict ys => return .dict (ys.foldl (fun d p => insert d p.1 p.2) xs)
  | "*", .list xs, .int n =>
    if n < 0 then fail "Domain"
    return .list (List.replicate n.toNat xs).flatten
  | "*", .str s, .int n =>
    if n < 0 then fail "Domain"
    return .str (String.join (List.replicate n.toNat s))
  | _, _, _ =>
    if ["<",">","<=",">="].contains op then
      if let (.str s,.str t) := (a,b) then return relate op (compare s t)
      let (some x,some y) := (numeric a,numeric b) | fail "Type"
      return relate op (compare x y)
    arith op a b

def pull (go : Dispatch) (xs : V) : M V := do
  let pair := fun x tail => Value.list [x,tail]
  match xs with
  | .list [] | .dict [] | .set [] | .str "" => return .nil
  | .list (x :: tl) => return pair x (.list tl)
  | .set (x :: tl) => return pair x (.set tl)
  | .dict ((k,v) :: tl) => return pair (.list [k,v]) (.dict tl)
  | .str s =>
    let (c,rest) := Unicode.first (← getStore).tables s
    return pair (.str c) (.str rest)
  | .range i none _ => return pair (.int i) (.range (i+1) none false)
  | .range i (some j) inclusive =>
    if i == j then
      if !inclusive then return .nil
      return pair (.int i) (.range j (some j) false)
    return pair (.int i) (.range (if i < j then i+1 else i-1) (some j) inclusive)
  | .seq id =>
    let some cursor := (← getStore).streams[id]? | fail "Type"
    match cursor with
    | .unfold seed f =>
      modify fun st => {st with pulls := st.pulls + 1}
      match ← applyValues go f [seed] with
      | .nil => return .nil
      | .list [x,next] => return pair x (← newSeq (.unfold next f))
      | _ => fail "Pattern"
    | .replay [] none => return .nil
    | .replay [] (some tail) => go (.pull tail)
    | .replay (x :: rest) tail => return pair x (← newSeq (.replay rest tail))
  | _ => fail "Type"

/-- Request items in order. When they become Set members, check each one
    before requesting the next. -/
def collect (go : Dispatch) (xs : V) (quota : Option Nat) (members := false) : M V := do
  if quota == some 0 then return .list []
  let .list [x,tail] ← go (.pull xs) | return .list []
  if members then checked x
  let .list more ← go (.collect tail (quota.map Nat.pred) members) | fail "Type"
  return .list (x::more)

def slice (xs : List V) (a : Int) (b : Option Int) (inclusive : Bool) : List V :=
  let norm := fun i => if i < 0 then (xs.length : Int) + i else i
  let lo := (norm a).toNat
  let hi := (b.map fun j => (norm j + (if inclusive then 1 else 0)).toNat).getD xs.length
  (xs.take hi).drop lo

def index (go : Dispatch) (xs key : V) : M V := do
  match xs, key with
  | .dict d, _ =>
    checked key
    return ((d.find? (fun p => same p.1 key)).map Prod.snd).getD .nil
  | .set s, _ =>
    checked key
    return if s.any (same key) then key else .nil
  | .list items, .range i j incl => return .list (slice items i j incl)
  | .str s, .range i j incl =>
    let parts := (Unicode.units (← getStore).tables s).map Value.str
    return .str (String.join ((slice parts i j incl).map text))
  | .range start (some finish) incl, .int i =>
    let size := Int.ofNat (finish - start).natAbs + (if incl then 1 else 0)
    let j := if i < 0 then i + size else i
    if j < 0 || j >= size then return .nil
    return .int (if start > finish then start-j else start+j)
  | .range start none _, .int i =>
    if i < 0 then throw .exhausted
    return .int (start + i)
  | _, .int i =>
    let .list items ← go (.collect xs (if i < 0 then none else some (i.toNat+1))) | fail "Type"
    let j := if i < 0 then (items.length : Int) + i else i
    return if j < 0 then .nil else items[j.toNat]?.getD .nil
  | _, _ => fail "Type"

end Santa.Model
