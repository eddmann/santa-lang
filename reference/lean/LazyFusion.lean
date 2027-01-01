/- A model of one traversal of a lazy Santa 2.0 pipeline (§§7–9).
   The source, mapper and reducer may observe and change the same world.
   Every individual call is assumed to terminate. -/
import Std

namespace Santa

/-- Value includes nil. Exhaustion is represented separately by Option.none. -/
inductive Result (α Value Error : Type) where
  | ok (value : α)
  | stop (payload : Value)
  | fail (code : Error)
  deriving Repr, DecidableEq

abbrev Action (W V E α : Type) := W → Result α V E × W
abbrev Source (W V E S : Type) := S → Action W V E (Option (V × S))
abbrev Mapper (W V E : Type) := V → Action W V E V
abbrev Reducer (W V E : Type) := V → V → Action W V E V
abbrev Answer (W V E : Type) := Except E V × W

variable {W V E S : Type}

/-- A single request to a lazy map. Keep nil as an emitted value. -/
def mapped (src : Source W V E S) (f : Mapper W V E) : Source W V E S :=
  fun s w =>
    match src s w with
    | (.ok none, w') => (.ok none, w')
    | (.stop v, w') => (.stop v, w')
    | (.fail e, w') => (.fail e, w')
    | (.ok (some (x, tail)), w') =>
      match f x w' with
      | (.ok y, w'') => (.ok (some (y, tail)), w'')
      | (.stop v, w'') => (.stop v, w'')
      | (.fail e, w'') => (.fail e, w'')

/-- uncons(limit(n, xs)) checks n before asking xs for an item. -/
def limited (src : Source W V E S) : Source W V E (Nat × S) :=
  fun state w =>
    match state with
    | (0, _) => (.ok none, w)
    | (n+1, s) =>
      match src s w with
      | (.ok none, w') => (.ok none, w')
      | (.ok (some (x, tail)), w') => (.ok (some (x, (n, tail))), w')
      | (.stop v, w') => (.stop v, w')
      | (.fail e, w') => (.fail e, w')

/-- The fold boundary consumes Break from either a pull or a reduction.
    Outer none means the model ran out of requests, never a Santa nil. -/
def foldFuel (src : Source W V E S) (g : Reducer W V E) :
    Nat → S → V → W → Option (Answer W V E)
  | 0, _, _, _ => none
  | n+1, s, acc, w =>
    match src s w with
    | (.ok none, w') => some (.ok acc, w')
    | (.stop v, w') => some (.ok v, w')
    | (.fail e, w') => some (.error e, w')
    | (.ok (some (x, tail)), w') =>
      match g acc x w' with
      | (.ok a, w'') => foldFuel src g n tail a w''
      | (.stop v, w'') => some (.ok v, w'')
      | (.fail e, w'') => some (.error e, w'')

/-- A single loop over the original cursor with no intermediate cursors. -/
def fused (src : Source W V E S) (f : Mapper W V E) (g : Reducer W V E) :
    Nat → S → V → W → Answer W V E
  | 0, _, acc, w => (.ok acc, w)
  | n+1, s, acc, w =>
    match src s w with
    | (.ok none, w') => (.ok acc, w')
    | (.stop v, w') => (.ok v, w')
    | (.fail e, w') => (.error e, w')
    | (.ok (some (x, tail)), w') =>
      match f x w' with
      | (.stop v, w'') => (.ok v, w'')
      | (.fail e, w'') => (.error e, w'')
      | (.ok y, w'') =>
        match g acc y w'' with
        | (.ok a, w''') => fused src f g n tail a w'''
        | (.stop v, w''') => (.ok v, w''')
        | (.fail e, w''') => (.error e, w''')

/-- One final request to the outer limit cursor suffices to observe End.
    The result includes all observable state, which can carry an event trace. -/
theorem lazyFusion (src : Source W V E S) (f : Mapper W V E) (g : Reducer W V E)
    (n : Nat) (s : S) (acc : V) (w : W) :
    foldFuel (limited (mapped src f)) g (n+1) (n, s) acc w =
      some (fused src f g n s acc w) := by
  induction n generalizing s acc w with
  | zero => rfl
  | succ n ih =>
    rw [foldFuel, fused]
    simp only [limited, mapped]
    generalize src s w = r
    rcases r with ⟨(_ | _ | _), w'⟩ <;> try rfl
    rename_i next
    rcases next with _ | ⟨x, tail⟩
    · rfl
    simp only
    generalize f x w' = m
    rcases m with ⟨(y | _ | _), w''⟩ <;> try rfl
    simp only
    generalize g acc y w'' = a
    rcases a with ⟨(acc' | _ | _), w'''⟩ <;> try rfl
    exact ih tail acc' w'''

#print axioms lazyFusion

end Santa
