/- Santa 2.0 §9, assoc on a List after index validation and normalization.
   Model a persistent page table by its observations, including nil beyond
   its length. A page write replaces just one page in the new table. -/
import Std

namespace Santa.Paged

variable {V : Type}

def flatAssoc (nilValue : V) (xs : List V) (i : Nat) (x : V) : List V :=
  (xs ++ List.replicate (i + 1 - xs.length) nilValue).set i x

theorem flatLength (nilValue : V) (xs : List V) (i : Nat) (x : V) :
    (flatAssoc nilValue xs i x).length = max xs.length (i+1) := by
  simp only [flatAssoc, List.length_set, List.length_append, List.length_replicate]
  omega

theorem flatRead (nilValue : V) (xs : List V) (i j : Nat) (x : V) :
    ((flatAssoc nilValue xs i x)[j]?).getD nilValue =
      if i = j then x else (xs[j]?).getD nilValue := by
  unfold flatAssoc
  by_cases h : i = j
  · subst j
    rw [List.getElem?_set_self (by simp only [List.length_append, List.length_replicate]; omega),
        if_pos rfl]
    rfl
  · rw [if_neg h, List.getElem?_set_ne h, List.getElem?_append]
    split
    · rfl
    · rename_i hj
      rw [List.getElem?_eq_none (by omega : xs.length ≤ j), List.getElem?_replicate]
      split <;> rfl

structure Table (V : Type) where
  length : Nat
  page : Nat → Nat → V

variable (width : Nat) (t : Table V)

def read (j : Nat) : V := t.page (j / width) (j % width)

def write (i : Nat) (x : V) : Table V where
  length := max t.length (i+1)
  page := fun p =>
    if i / width = p then fun slot =>
      if i % width = slot then x else t.page p slot
    else t.page p

theorem otherPage (i p : Nat) (x : V) (h : i / width ≠ p) :
    (write width t i x).page p = t.page p := by
  simp [write, h]

theorem pageRead (i j : Nat) (x : V) :
    read width (write width t i x) j = if i = j then x else read width t j := by
  by_cases h : i = j
  · subst j
    simp [read, write]
  · rw [if_neg h]
    by_cases p : i / width = j / width
    · have different : i % width ≠ j % width := by
        intro same
        apply h
        calc
          i = i % width + width * (i / width) := by exact (Nat.mod_add_div i width).symm
          _ = j % width + width * (j / width) := by rw [same, p]
          _ = j := by exact Nat.mod_add_div j width
      simp [read, write, p, different]
    · simp [read, write, p]

/-- Unallocated entries must read as nil. Keeping the length separately
    distinguishes stored nil from an index past the end. -/
def Represents (nilValue : V) (xs : List V) : Prop :=
  t.length = xs.length ∧ ∀ j, read width t j = (xs[j]?).getD nilValue

theorem assocPreserves (nilValue : V) (xs : List V) (i : Nat) (x : V)
    (h : Represents width t nilValue xs) :
    Represents width (write width t i x) nilValue (flatAssoc nilValue xs i x) := by
  constructor
  · simp only [write, h.1, flatLength]
  · intro j
    rw [pageRead, flatRead, h.2 j]

#print axioms assocPreserves
#print axioms otherPage

end Santa.Paged
