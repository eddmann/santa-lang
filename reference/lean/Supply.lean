/- Santa 2.0 §7.2. The slot-filling phase after argument evaluation.
   none denotes a hole. If a Santa value v is nil it is still some v. -/
import Std

namespace Santa.Supply

variable {V : Type}
abbrev Slots (V : Type) := List (Option V)

def holes : Slots V → Nat
  | [] => 0
  | none :: rest => 1 + holes rest
  | some _ :: rest => holes rest

/-- A new hole consumes its assigned position for this call. -/
def fill : Slots V → Slots V → Slots V
  | [], actual => actual
  | none :: rest, [] => none :: rest
  | none :: rest, x :: more => x :: fill rest more
  | some v :: rest, actual => some v :: fill rest actual

@[simp] theorem fillEmpty (stored : Slots V) : fill stored [] = stored := by
  induction stored with
  | nil => rfl
  | cons x rest ih =>
    cases x <;> simp [fill, ih]

/-- Only arguments left after all pending holes consume new capacity.
    This calculation precedes arity rejection and required-slot padding. -/
theorem capacity (stored actual : Slots V) :
    (fill stored actual).length = stored.length + (actual.length - holes stored) := by
  induction stored generalizing actual with
  | nil => simp [fill, holes]
  | cons x rest ih =>
    cases x <;> cases actual <;> simp [fill, holes, ih] <;> omega

/-- Filling concrete positions in two batches gives the same slots.
    This does not permit merging calls across an invocation boundary. -/
theorem regroup (stored : Slots V) (values : List V) (later : Slots V) :
    fill (fill stored (values.map some)) later =
      fill stored (values.map some ++ later) := by
  induction stored generalizing values with
  | nil =>
    induction values with
    | nil => rfl
    | cons v vs ih => simp only [List.map_cons, List.cons_append, fill] at *; rw [ih]
  | cons x rest ih =>
    cases x with
    | none => cases values <;> simp [fill, ih]
    | some _ => simp only [fill, ih]

/-- A single explicit hole in the first batch refutes unrestricted regrouping.
    A unary function invokes on the left and rejects excess arity on the right. -/
theorem explicitHole (v : V) :
    fill (fill [none] [none]) [some v] ≠ fill [none] [none, some v] := by
  simp [fill]

#print axioms capacity
#print axioms regroup
#print axioms explicitHole

end Santa.Supply
