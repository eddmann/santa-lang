/- Observable values in Santa 2.0 §§4–5. A finite Decimal is represented by
   its signed count of units of 2^(-1074), the smallest positive subnormal.
   All rounding happens on exact integers, including mixed comparisons. -/
import Std

namespace Santa.Model

def scale : Nat := 2 ^ 1074

def nearest (n d : Nat) : Nat :=
  let q := n / d
  let r := 2 * (n % d)
  if r > d || (r == d && q % 2 == 1) then q + 1 else q

def roundUnits (n : Int) (d : Nat) : Option Int :=
  let quantum := 2 ^ ((n.natAbs / d).log2 - 52)
  let magnitude := nearest n.natAbs (quantum * d) * quantum
  if d == 0 || magnitude.log2 >= 2098 then none
  else some (if n < 0 then -(Int.ofNat magnitude) else Int.ofNat magnitude)

def zeros (n : Nat) : String := String.mk (List.replicate n '0')

def fixed (n : Nat) (places : Int) : String := Id.run do
  let digits := toString n
  if places <= 0 then return digits ++ zeros (-places).toNat ++ ".0"
  let s := zeros (places.toNat + 1 - digits.length) ++ digits
  let mark := s.length - places.toNat
  let frac := String.mk (((s.drop mark).toList.reverse.dropWhile (· == '0')).reverse)
  return s.take mark ++ "." ++ (if frac.isEmpty then "0" else frac)

def decimalText (v : Int) : String := Id.run do
  if v == 0 then return "0.0"
  let a := v.natAbs
  let sign := if v < 0 then "-" else ""
  let offset := Int.ofNat (toString scale).length - Int.ofNat (toString a).length
  for extra in [0:19] do
    let places := offset + Int.ofNat extra
    let mul := 10 ^ places.toNat
    let divisor := (10 ^ (-places).toNat) * scale
    let q := nearest (a * mul) divisor
    for c in [q, q-1, q+1] do
      if roundUnits (Int.ofNat (c * divisor)) mul == some (Int.ofNat a) then
        return sign ++ fixed c places
  return sign ++ fixed (a * (5 ^ 1074)) 1074

inductive Value where
  | nil
  | bool (b : Bool)
  | int (i : Int)
  | dec (units : Int)
  | str (s : String)
  | list (items : List Value)
  | set (members : List Value)
  | dict (entries : List (Value × Value))
  | range (start : Int) (finish : Option Int) (inclusive : Bool)
  | fn (id : Nat)
  | seq (id : Nat)
  deriving Repr

abbrev V := Value
abbrev Tree := Value

def tag : V → String
  | .nil => "Nil"
  | .bool _ => "Boolean"
  | .int _ => "Integer"
  | .dec _ => "Decimal"
  | .str _ => "String"
  | .list _ => "List"
  | .set _ => "Set"
  | .dict _ => "Dictionary"
  | .fn _ => "Function"
  | .seq _ => "LazySequence"
  | .range _ none _ => "UnboundedRange"
  | .range _ (some _) _ => "BoundedRange"

def truth : V → Bool
  | .nil | .bool false | .int 0 | .dec 0 | .str "" | .list [] | .set [] | .dict [] => false
  | _ => true

def isNil : V → Bool | .nil => true | _ => false

def numeric : V → Option Int
  | .int i => some (i * Int.ofNat scale)
  | .dec d => some d
  | _ => none

def same : V → V → Bool
  | .nil, .nil => true
  | .bool a, .bool b => a == b
  | .int a, .int b | .dec a, .dec b => a == b
  | .str a, .str b => a == b
  | .fn a, .fn b | .seq a, .seq b => a == b
  | .range a b c, .range d e f => a == d && b == e && c == f
  | .list a, .list b => a.length == b.length &&
      (a.attach.foldl (fun (p : Nat × Bool) x =>
        (p.1 + 1, p.2 && (b[p.1]?).any (same x.val))) (0, true)).2
  | .set a, .set b => a.length == b.length && a.attach.all fun x =>
      b.any (same x.val)
  | .dict a, .dict b => a.length == b.length && a.attach.all fun x =>
      b.any fun y => same x.val.1 y.1 && same x.val.2 y.2
  | _, _ => false
termination_by a _ => sizeOf a
decreasing_by
  all_goals
    have h := List.sizeOf_lt_of_mem x.property
    simp_wf
    first | omega | (cases hx : x.val <;> rw [hx] at h <;> simp at h ⊢ <;> omega)

def hashable : V → Bool
  | .fn _ | .seq _ | .range .. | .dict _ => false
  | .list xs | .set xs => xs.attach.all fun x => hashable x.val
  | _ => true
termination_by a => sizeOf a
decreasing_by
  all_goals
    have h := List.sizeOf_lt_of_mem x.property
    simp_wf
    first | omega | (cases hx : x.val <;> rw [hx] at h <;> simp at h ⊢ <;> omega)

def insert (entries : List (V × V)) (key value : V) : List (V × V) :=
  match entries with
  | [] => [(key,value)]
  | (k,v) :: xs => if same k key then (k,value) :: xs else (k,v) :: insert xs key value

def quote (s : String) : String :=
  let body := s.toList.map fun c => match c with
    | '"' => "\\\""
    | '\\' => "\\\\"
    | '\n' => "\\n"
    | '\r' => "\\r"
    | '\t' => "\\t"
    | _ => if c.toNat == 8 then "\\b" else if c.toNat == 12 then "\\f" else String.singleton c
  "\"" ++ String.join body ++ "\""

def display : V → String
  | .nil => "nil"
  | .int n => toString n
  | .dec n => decimalText n
  | .str s => quote s
  | .bool b => toString b
  | .fn _ => "<Function>"
  | .seq _ => "<LazySequence>"
  | .range a b incl => toString a ++ (if incl then "..=" else "..") ++
      (b.map toString).getD ""
  | .list xs => "[" ++ String.intercalate ", " (xs.attach.map (fun x => display x.val)) ++ "]"
  | .set xs => "#[" ++ String.intercalate ", " (xs.attach.map (fun x => display x.val)) ++ "]"
  | .dict xs => "#{" ++ String.intercalate ", " (xs.attach.map (fun x =>
      display x.val.1 ++ ": " ++ display x.val.2)) ++ "}"
termination_by a => sizeOf a
decreasing_by
  all_goals
    have h := List.sizeOf_lt_of_mem x.property
    simp_wf
    first | omega | (cases hx : x.val <;> rw [hx] at h <;> simp at h ⊢ <;> omega)

def text : V → String | .str s => s | x => display x

end Santa.Model
