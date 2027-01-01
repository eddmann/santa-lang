/- §9.10. Parse the complete pattern before searching, then execute choices
   depth first. Positions and capture bounds count Unicode scalars. -/
import Unicode

namespace Santa.Model.Regex

private inductive Member where
  | literal (c : Char)
  | range (lo hi : Char)
  | property (bit : Nat) (negated : Bool)

private inductive Assertion where
  | start | finish | boundary (negated : Bool)

private structure Repetition where
  lower : Nat
  upper : Option Nat
  reluctant : Bool
  -- Capture slots are assigned in opening order. Those in an atom form
  -- a contiguous half-open interval, including its own group if any.
  first : Nat
  past : Nat

private inductive Expr where
  | consume (members : List Member) (negated : Bool)
  | check (assertion : Assertion)
  | group (slot : Option Nat) (branches : List (List Expr))
  | many (body : Expr) (limits : Repetition)

private def meta : String := "\\.^$|?*+()[]{}"

private def escape (c : Char) : Except String Member := do
  if meta.contains c || c == '-' || c == '/' then return .literal c
  match c with
  | 'n' => return .literal '\n'
  | 'r' => return .literal '\r'
  | 't' => return .literal '\t'
  | 'f' => return .literal (Char.ofNat 12)
  | 'd' | 'D' => return .property 7 c.isUpper
  | 'w' | 'W' => return .property 8 c.isUpper
  | 's' | 'S' => return .property 9 c.isUpper
  | _ => throw "Regex"

private def classItem : List Char → Except String (Member × List Char)
  | [] | ']' :: _ | ['\\'] => .error "Regex"
  | '\\' :: c :: cs => do return (← escape c, cs)
  | c :: cs => .ok (.literal c, cs)

private def parseClass (fuel : Nat) (cs : List Char) : Except String (Expr × List Char) := do
  let negated := cs.head? == some '^'
  let mut rest := if negated then cs.drop 1 else cs
  let mut members := []
  for _ in [:fuel] do
    if let ']' :: tail := rest then
      if members.isEmpty then throw "Regex"
      return (.consume members negated, tail)
    if let '-' :: tail := rest then
      if !members.isEmpty && tail.head? != some ']' then throw "Regex"
    let (item, after) ← classItem rest
    if let '-' :: tail := after then
      if tail.head? != some ']' then
        let .literal lo := item | throw "Regex"
        let (.literal hi, more) ← classItem tail | throw "Regex"
        if lo > hi then throw "Regex"
        members := .range lo hi :: members
        rest := more
        continue
    members := item :: members
    rest := after
  throw "Regex"

private def parseAtom (fuel : Nat) (c : Char) (cs : List Char) : Except String (Expr × List Char) := do
  match c with
  | '[' => parseClass fuel cs
  | '.' => return (.consume [.literal '\n'] true, cs)
  | '^' => return (.check .start, cs)
  | '$' => return (.check .finish, cs)
  | '\\' =>
    let e :: tail := cs | throw "Regex"
    if e == 'b' || e == 'B' then return (.check (.boundary (e == 'B')), tail)
    return (.consume [← escape e] false, tail)
  | _ =>
    if meta.contains c then throw "Regex"
    return (.consume [.literal c] false, cs)

private def count (cs : List Char) : Except String (Nat × List Char) := do
  let (digits, tail) := cs.span Char.isDigit
  let some n := (String.mk digits).toNat? | throw "Regex"
  return (n, tail)

private def interval (cs : List Char) : Except String (Nat × Option Nat × List Char) := do
  let (lo, tail) ← count cs
  match tail with
  | '}' :: rest => return (lo, some lo, rest)
  | ',' :: '}' :: rest => return (lo, none, rest)
  | ',' :: more =>
    let (hi, '}' :: rest) ← count more | throw "Regex"
    if hi < lo then throw "Regex"
    return (lo, some hi, rest)
  | _ => throw "Regex"

private def quantify (e : Expr) (first past : Nat) (cs : List Char) :
    Except String (Expr × List Char) := do
  let (lo, hi, tail) ← match cs with
    | '?' :: rest => pure (0, some 1, rest)
    | '+' :: rest => pure (1, none, rest)
    | '*' :: rest => pure (0, none, rest)
    | '{' :: rest => interval rest
    | _ => return (e, cs)
  if let .check _ := e then throw "Regex"
  let reluctant := tail.head? == some '?'
  let limits := Repetition.mk lo hi reluctant first past
  return (.many e limits, if reluctant then tail.drop 1 else tail)

private structure Frame where
  branch : List Expr := []
  previous : List (List Expr) := []
  first : Nat := 0
  capture : Bool := false

private def Frame.branches (f : Frame) := f.branch.reverse :: f.previous

private def parse (pattern : String) : Except String (Expr × Nat) := do
  let mut rest := pattern.toList
  let mut slots := 0
  let mut current : Frame := {}
  let mut parents : List Frame := []
  -- Each step consumes at least one scalar, including a group delimiter.
  for _ in [:pattern.length] do
    let c :: cs := rest | break
    rest := cs
    if c == '|' then
      current := {current with branch := [], previous := current.branches}
      continue
    if c == '(' then
      parents := current :: parents
      if let '?' :: ':' :: tail := cs then
        current := {first := slots}
        rest := tail
      else
        current := {first := slots, capture := true}
        slots := slots + 1
      continue
    let first := if c == ')' then current.first else slots
    let (atom, tail) ← if c == ')' then do
      let parent :: ps := parents | throw "Regex"
      let slot := if current.capture then some first else none
      let atom := Expr.group slot current.branches.reverse
      current := parent
      parents := ps
      pure (atom, cs)
    else parseAtom pattern.length c cs
    let (e, tail) ← quantify atom first slots tail
    current := {current with branch := e :: current.branch}
    rest := tail
  if !parents.isEmpty then throw "Regex"
  return (.group none current.branches.reverse, slots)

private def Member.accepts (t : Unicode.Tables) (c : Char) : Member → Bool
  | .literal l => c == l
  | .range lo hi => lo <= c && c <= hi
  | .property bit negated => (Unicode.flags t c).testBit bit != negated

private def holds (t : Unicode.Tables) (text : Array Char) (pos : Nat) : Assertion → Bool
  | .start => pos == 0
  | .finish => pos == text.size
  | .boundary negated =>
    let word := fun c => (Unicode.flags t c).testBit 8
    let left := pos > 0 && text[pos-1]?.any word
    (left != text[pos]?.any word) != negated

private inductive Task where
  | run (e : Expr)
  | alternatives (branches : List (List Expr))
  | sequence (branch : List Expr)
  | close (slot start : Nat)
  | iterate (body : Expr) (limits : Repetition) (previous : Option Nat)

private abbrev Span := Nat × Nat

private structure Path where
  pos : Nat
  captures : Array (Option Span)
  tasks : List Task

private def Path.push (p : Path) (task : Task) : Path :=
  {p with tasks := task :: p.tasks}

/-- A choice saves the complete continuation and captures. Failure simply
    discards the current path. The head of the stack always has priority. -/
private def step (t : Unicode.Tables) (text : Array Char) (task : Task)
    (p : Path) (stack : List Path) : List Path := Id.run do
  match task with
  | .run (.consume members negated) =>
    let some c := text[p.pos]? | return stack
    if members.any (Member.accepts t c) == negated then return stack
    return {p with pos := p.pos + 1} :: stack
  | .run (.check a) => return if holds t text p.pos a then p :: stack else stack
  | .run (.group slot branches) =>
    let next := match slot with
      | some i => if p.captures.isEmpty then p else p.push (.close i p.pos)
      | none => p
    return next.push (.alternatives branches) :: stack
  | .run (.many body limits) => return p.push (.iterate body limits none) :: stack
  | .alternatives [] => return stack
  | .alternatives (branch :: rest) =>
    let saved := if rest.isEmpty then stack else p.push (.alternatives rest) :: stack
    return p.push (.sequence branch) :: saved
  | .sequence [] => return p :: stack
  | .sequence (e :: rest) =>
    let next := if rest.isEmpty then p else p.push (.sequence rest)
    return next.push (.run e) :: stack
  | .close i start =>
    return {p with captures := p.captures.modify i (fun _ => some (start, p.pos))} :: stack
  | .iterate body limits previous =>
    let canStop := limits.lower == 0
    if limits.upper == some 0 || (canStop && previous == some p.pos) then return p :: stack
    let remaining := {limits with lower := limits.lower - 1, upper := limits.upper.map (· - 1)}
    let mut captures := p.captures
    if !captures.isEmpty then
      for i in [limits.first:limits.past] do
        captures := captures.modify i (fun _ => none)
    let again := Task.iterate body remaining (some p.pos)
    let more : Path := ⟨p.pos, captures, .run body :: again :: p.tasks⟩
    if !canStop then return more :: stack
    if limits.reluctant then return p :: more :: stack
    return more :: p :: stack

private def slice (text : Array Char) (s : Span) : String :=
  String.mk (text.extract s.1 s.2).toList

/-- With all=true return whole matches, otherwise captures of the first
    match, or the whole match if the pattern has none. A call shares one
    million machine transitions across candidate starts. Exhaustion is a
    model limit, distinct from a Santa Regex error. -/
def search (t : Unicode.Tables) (all : Bool) (pattern text : String) :
    Except String (List (Option String)) := do
  let (root, slots) ← parse pattern
  let input := text.toList.toArray
  let empty := Array.mkArray (if all then 0 else slots) none
  let mut start := 0
  let mut stack : List Path := [⟨start, empty, [.run root]⟩]
  let mut out := []
  for _ in [:1000000] do
    if let p :: rest := stack then
      if let task :: tasks := p.tasks then
        stack := step t input task {p with tasks} rest
        continue
      if !all && slots > 0 then return p.captures.toList.map (Option.map (slice input))
      out := some (slice input (start, p.pos)) :: out
      if !all then return out
      start := if p.pos == start then start + 1 else p.pos
    else
      start := start + 1
    if start > input.size then return out.reverse
    stack := [⟨start, empty, [.run root]⟩]
  throw "Resource"

-- Backtracking restores the earlier "a". A committed second iteration
-- clears it. Empty matches advance through both scalars of one cluster.
#guard (search {} false "((a)?b)+b" "abb").toOption == some [some "ab", some "a"]
#guard (search {} false "((a)?b)+a" "abba").toOption == some [some "b", none]
#guard (search {} false "(?:a|b)c" "abc").toOption == some [some "bc"]
#guard (search {} true "(?:){2,}" "e\u0301").toOption == some [some "", some "", some ""]

end Santa.Model.Regex
