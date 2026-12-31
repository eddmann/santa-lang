/- A pattern mismatch is local to an arm. Producer failures and transfers
   live in M and therefore escape the match. Only the former is caught. -/
import Machine

namespace Santa.Model

abbrev Bindings := List (String × V)
abbrev Cache := List (List V × Array (Option (V × V)))
abbrev Probe := ExceptT String (StateT Cache M)

def symbol : V → String
  | .str s => s
  | .int n => "$" ++ toString n
  | v => display v

def capture (key x : V) : Bindings :=
  if symbol key == "_" then [] else [(symbol key,x)]

def seen (path : List V) : Probe (Array (Option (V × V))) := do
  let cache : Cache ← get
  return ((cache.find? fun row => same (.list path) (.list row.1)).map Prod.snd).getD #[]

def ask (go : Dispatch) (path : List V) (i : Nat) (xs : V) : Probe (Option (V × V)) := do
  let history ← seen path
  if let some item := history[i]? then return item
  if let some none := history.back? then return none
  let answer ← liftM (go (.pull xs))
  let item := match answer with
    | .list [x,tail] => some (x,tail)
    | _ => none
  -- Retain one history per path, even when a suffix scans many elements.
  modify fun cache =>
    (path,history.push item) :: cache.filter fun row => !same (.list path) (.list row.1)
  return item

/-- A suffix needs every observation up to and including End. A later arm
    must see the same items and tails, even if the suffix pattern fails. -/
def drain (go : Dispatch) (path : List V) : Nat → Nat → V → Probe (List V)
  | 0, _, _ => liftM (throw Signal.exhausted : M (List V))
  | fuel+1, i, xs => do
    let some (x,tail) ← ask go path i xs | return []
    return x :: (← drain go path fuel (i+1) tail)

def remainder (_go : Dispatch) (path : List V) (i : Nat) (xs : V) : Probe V := do
  let .seq _ := xs | return xs
  let history ← seen path
  let events := history.toList.drop i
  let tail := match history.back? with
    | some none => none
    | some (some (_,rest)) => some rest
    | none => some xs
  let saved := events.filterMap fun item => item.map Prod.fst
  liftM (newSeq (.replay saved tail))

def inInterval (x start : Int) (finish : V) (inclusive : Bool) : Bool :=
  match finish with
  | .int b =>
    if start <= b then x >= start && (x < b || (inclusive && x == b))
    else x <= start && (x > b || (inclusive && x == b))
  | _ => x >= start

def decompose (go : Dispatch) (exactLen : Bool) :
    Nat → List V → Tree → V → Probe Bindings
  | 0, _, _, _ => liftM (throw Signal.exhausted : M Bindings)
  | depth+1, path, pattern, x => do
    match pattern with
    | .list [.str "wild"] => return []
    | .list [.str "name",name] => return capture name x
    | .list [.str "value",v] =>
      if !same x v then throw "Pattern"
      return []
    | .list [.str "interval",.int a,b,.bool incl] =>
      let .int i := x | throw "Pattern"
      if !inInterval i a b incl then throw "Pattern"
      return []
    | .list [.str "tag",.str name,p] =>
      if tag x != name then throw "Type"
      decompose go exactLen depth path p x
    | .list [.str "dictionary",.list fields] =>
      let .dict entries := x | throw "Pattern"
      let mut left := entries
      let mut result := []
      for field in fields do
        match field with
        | .list [.str "rest",key] => result := result ++ capture key (.dict left)
        | .list [.str "field",key,p] =>
          let entry := left.find? fun kv => same kv.1 key
          if exactLen && entry.isNone then throw "Pattern"
          let v := (entry.map Prod.snd).getD .nil
          result := result ++ (← decompose go exactLen depth (key::path) p v)
          left := left.filter fun kv => !same kv.1 key
        | _ => throw "Pattern"
      return result
    | .list [.str "list",.list pats] =>
      if !["List","LazySequence","BoundedRange","UnboundedRange"].contains (tag x) then
        throw "Pattern"
      let rest := pats.findIdx fun p => match p with
        | .list [.str "rest",_] => true
        | _ => false
      let hasRest := rest < pats.length
      let count := pats.length - (if hasRest then 1 else 0)
      if let .list ys := x then
        if exactLen && (ys.length < count || (!hasRest && ys.length != count)) then
          throw "Pattern"
      let mut result := []
      let mut xs := x
      for (i,p) in (pats.take rest).enum do
        let next ← ask go path i xs
        if exactLen && next.isNone then throw "Pattern"
        let (item,tail) := next.getD (.nil,xs)
        xs := tail
        result := result ++ (← decompose go exactLen depth (.int i::path) p item)
      if !hasRest then
        if exactLen then
          if (← ask go path rest xs).isSome then throw "Pattern"
        return result
      let some (.list [_,name]) := pats[rest]? | throw "Pattern"
      let after := pats.drop (rest+1)
      if after.isEmpty then
        if symbol name == "_" then return result
        return result ++ capture name (← remainder go path rest xs)
      let fuel := (← liftM getStore).suffixLimit
      let items ← drain go path fuel rest xs
      if exactLen && items.length < after.length then throw "Pattern"
      let gap := items.length - after.length
      result := result ++ capture name (.list (items.take gap))
      for (j,p) in after.enum do
        let k := items.length + j
        let v := if k < after.length then .nil else items[k-after.length]?.getD .nil
        let pos := rest + k - after.length
        result := result ++ (← decompose go exactLen depth (.int pos::path) p v)
      return result
    | _ => throw "Pattern"

def bindNames (pairs : Bindings) (writable : Bool := false) : M Unit := do
  for (name,x) in pairs do bindAt name (← cell (some x) writable)

def requirePattern (go : Dispatch) (p : Tree) (x : V) (writable := false) : M Unit := do
  let (result,_) ← ((decompose go false 512 [] p x).run).run []
  match result with
  | .ok pairs => bindNames pairs writable
  | .error e => fail e

def choose (go : Dispatch) (tailPos : Bool) (x : V) (arms : List Tree) : M V := do
  let mut history := []
  for arm in arms do
    let .list [pattern,guardExpr,body] := arm | unsupported "match arm"
    let (result,cache) ← ((decompose go true 512 [] pattern x).run).run history
    history := cache
    if let .ok pairs := result then
      let selected ← inScope (← getStore).scope do
        bindNames pairs
        if truth (← go (.eval guardExpr)) then return some (← enter go tailPos body)
        return none
      if let some v := selected then return v
  return .nil

end Santa.Model
