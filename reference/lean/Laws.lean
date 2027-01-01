/- Equations about the executable model, valid for arbitrary stores and
   continuations. They cover operational shortcuts and transfer boundaries. -/
import Eval
namespace Santa.Model

theorem limitZero (go : Dispatch) (xs : V) :
    collect go xs (some 0) = pure (.list []) := by rfl

theorem noDemandOnConstruction (go : Dispatch) (seed : V) (id : Nat) :
    primitive go "unfold" [seed,.fn id] = newSeq (.unfold seed (.fn id)) := by rfl

theorem falseAnd (go : Dispatch) (x rhs : Tree)
    (h : go (.eval x) = pure (.bool false)) :
    infixExpr go false (.str "&&") x rhs = pure (.bool false) := by
  unfold infixExpr
  rw [h]
  rfl

theorem coalesceFalse (go : Dispatch) (x rhs : Tree)
    (h : go (.eval x) = pure (.bool false)) :
    infixExpr go false (.str "??") x rhs = pure (.bool false) := by
  unfold infixExpr
  rw [h]
  rfl

theorem coalesceNil (go : Dispatch) (x rhs : Tree)
    (h : go (.eval x) = pure .nil) :
    infixExpr go false (.str "??") x rhs = go (.eval rhs) := by
  unfold infixExpr
  rw [h]
  rfl

theorem breakCaught (go : Dispatch) (f x : V)
    (h : go (.call f []) = (throw (.stopped x) : M V)) :
    primitive go "breakable" [f] = pure x := by
  change breakable (go (.call f [])) = _
  rw [h]
  rfl

theorem itemsAreNotEnd (go : Dispatch) (tail : List V) :
    pull go (.list (.nil :: tail)) = pure (.list [.nil,.list tail]) := by rfl

/-- Leaving a lexical scope restores the caller's names on any outcome,
    including errors and control transfers. Mutations, memo entries and
    lazy pulls survive exactly as the body left them. -/
theorem restoreScope {α} (scope : Scope) (act : M α) (start finish : Store)
    (result : Except Signal α)
    (h : act.run.run {start with scope} = (result, finish)) :
    (inScope scope act).run.run start = (result, {finish with scope := start.scope}) := by
  change act {start with scope} = (result, finish) at h
  simp only [inScope, ExceptT.run, StateT.run, bind, ExceptT.bind, StateT.bind,
    ExceptT.bindCont, ExceptT.mk, tryFinally, tryFinally', getStore, modify, get,
    modifyGet, Functor.map, StateT.map, ExceptT.map, pure, ExceptT.pure, StateT.pure,
    getThe, MonadStateOf.get, MonadStateOf.modifyGet, StateT.get, StateT.modifyGet,
    MonadLift.monadLift, monadLift, liftM, ExceptT.lift, h]
  cases result <;> rfl

/-- The right side of ?? can observe every effect of the left side.
    A non-nil result skips the right side and retains all those effects. -/
theorem coalesceEffects (go : Dispatch) (x rhs : Tree) (tailPos : Bool)
    (start finish : Store) (v : V)
    (h : (go (.eval x)).run.run start = (.ok v, finish)) :
    (infixExpr go tailPos (.str "??") x rhs).run.run start =
      if isNil v then (enter go tailPos rhs).run.run finish else (.ok v, finish) := by
  change go (.eval x) start = (.ok v, finish) at h
  simp only [infixExpr, ExceptT.run, StateT.run, bind, ExceptT.bind, StateT.bind,
    ExceptT.bindCont, ExceptT.mk, h]
  split <;> rfl

#print axioms restoreScope
#print axioms coalesceEffects
#print axioms limitZero
#print axioms noDemandOnConstruction
#print axioms falseAnd
#print axioms coalesceFalse
#print axioms coalesceNil
#print axioms breakCaught
#print axioms itemsAreNotEnd
end Santa.Model
