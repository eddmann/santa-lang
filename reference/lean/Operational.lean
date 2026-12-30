/- Laws phrased in the executable machine's operations. Importing this file
   does not introduce any new evaluator rules. -/
import Laws

namespace Santa.Supply

/-- Count holes before any padding for minimum arity. Supplying an explicit
    underscore consumes a position and leaves a new hole there. -/
theorem remaining {α : Type} (stored actual : Slots α) :
    holes (fill stored actual) = holes actual + (holes stored - actual.length) := by
  induction stored generalizing actual with
  | nil => simp [fill, holes]
  | cons x rest ih =>
    cases x <;> cases actual with
    | nil => simp [holes]
    | cons y ys => cases y <;> simp [fill, holes, ih] <;> omega

end Santa.Supply

namespace Santa.Model

/-- A finite quota on an infinite range has an exact answer. One extra
    dispatch level suffices for the stopping case, even at quota zero. -/
theorem rangePrefix (quota fuel : Nat) (start : Int) :
    run (fuel + quota + 1) (.collect (.range start none false) (some quota)) =
      pure (.list ((List.range quota).map (fun (i : Nat) => .int (start + i)))) := by
  induction quota generalizing start with
  | zero => rfl
  | succ n ih =>
    change collect (run (fuel+n+1)) (.range start none false) (some (n+1)) = _
    have hp : run (fuel+n+1) (.pull (.range start none false)) =
        pure (.list [.int start, .range (start+1) none false]) := rfl
    have hr := ih (start+1)
    rw [List.range_succ_eq_map, List.map_cons, List.map_map]
    have shift (i : Nat) : start + (↑i.succ : Int) = start+1+i := by omega
    have zero : start + (↑(0 : Nat) : Int) = start := by omega
    simp only [Function.comp_def, shift, zero]
    unfold collect
    rw [hp]
    change (do
      let .list more ← run (fuel+n+1) (.collect (.range (start+1) none false) (some n))
        | fail "Type"
      pure (Value.list (.int start :: more)) : M V) = _
    rw [hr]
    rfl

/-- Read access at any address after a cell update, including invalid
    addresses. Neither the mutability bit nor neighbouring cells change. -/
theorem readAfterWrite (st : Store) (i j : Nat) (v : V) :
    ((putCell i v).run.run st).2.cells[j]? =
      if i = j then st.cells[j]?.map (fun c => {c with value := some v})
      else st.cells[j]? := by
  exact Array.getElem?_modify (as := st.cells) (i := i) (j := j)
    (f := fun c => {c with value := some v})

/-- A local binding shadows existing and forward names without updating
    any cell. Look up the value actually stored at that address. -/
theorem shadow (st : Store) (name : String) (addr : Nat) (v : V) (w : Bool)
    (h : st.cells[addr]? = some ⟨some v,w⟩) :
    ((bindAt name addr *> lookup name).run.run st).1 = .ok (addr,w,v) := by
  change ((lookup name).run.run {st with scope :=
    {st.scope with visible := (name,addr) :: st.scope.visible}}).1 = _
  simp only [lookup, ExceptT.run, StateT.run, bind, ExceptT.bind, StateT.bind,
    ExceptT.bindCont, ExceptT.mk, Functor.map, StateT.map, getStore, get, getThe, MonadStateOf.get, StateT.get,
    MonadLift.monadLift, monadLift, liftM, ExceptT.lift, List.cons_append, List.lookup,
    beq_self_eq_true, h]
  rfl

/-- Replacing a sum of literal integers preserves the entire computation,
    for every starting store. There must be enough depth to evaluate both
    children. No reassociation of Decimal expressions is justified here. -/
theorem foldLiteralAdd (depth : Nat) (x y : Int) :
    run (depth+2) (.eval (.list [.str "binary",.str "+",
        .list [.str "value",.int x],.list [.str "value",.int y]])) =
    run (depth+2) (.eval (.list [.str "value",.int (x+y)])) := by rfl


/-- A match arm revisiting a cached observation (including End) never
    calls the producer. This equality includes the cache and all effects. -/
theorem cachedProbe (go : Dispatch) (path : List V) (i : Nat) (xs : V)
    (cache : Cache) (item : Option (V × V))
    (h : (((cache.find? fun row => same (.list path) (.list row.1)).map Prod.snd).getD #[])[i]? =
      some item) :
    (ask go path i xs).run.run cache = pure (.ok item,cache) := by
  funext st
  simp only [ask, seen, ExceptT.run, StateT.run, bind, ExceptT.bind, StateT.bind,
    ExceptT.bindCont, ExceptT.mk, Functor.map, StateT.map, get, getThe, MonadStateOf.get,
    MonadLift.monadLift, monadLift, liftM, ExceptT.lift, StateT.get, pure, StateT.pure,
    ExceptT.pure, h]

/-- End from an unfold step demands one call. Any effects in that call
    survive. No tail cursor is allocated. -/
theorem unfoldEnd (go : Dispatch) (id : Nat) (seed f : V) (st finish : Store)
    (cursor : st.streams[id]? = some (.unfold seed f))
    (ended : (applyValues go f [seed]).run.run {st with pulls := st.pulls+1} =
      (.ok .nil, finish)) :
    (pull go (.seq id)).run.run st = (.ok .nil,finish) := by
  change applyValues go f [seed] {st with pulls := st.pulls+1} = (.ok .nil,finish) at ended
  simp only [pull, ExceptT.run, StateT.run, bind, ExceptT.bind, StateT.bind,
    ExceptT.bindCont, ExceptT.mk, Functor.map, StateT.map, getStore, get, getThe,
    MonadStateOf.get, MonadStateOf.modifyGet, StateT.get, StateT.modifyGet, modify, modifyGet,
    MonadLift.monadLift, monadLift, liftM, ExceptT.lift, cursor, ended]
  rfl


/-- Too many positions fail before padding, partial allocation or body
    invocation, even when some of the actual arguments are holes. -/
theorem excessArguments (go : Dispatch) (callee : V) (actual : List (Option V))
    (st : Store) (f : Function) (bound : Nat)
    (found : (callable callee).run.run st = (.ok f,st))
    (fixed : f.maximum = some bound)
    (excess : f.slots.length + (actual.length - Santa.Supply.holes f.slots) > bound) :
    (supply go callee actual).run.run st = (.error (.error "Arity"),st) := by
  change callable callee st = (.ok f,st) at found
  simp only [supply, ExceptT.run, StateT.run, bind, ExceptT.bind, StateT.bind,
    ExceptT.bindCont, ExceptT.mk, found, fixed, Option.any, Santa.Supply.capacity,
    decide_eq_true excess, if_true]
  rfl

/-- A match that already saw End at this path cannot restart the source
    when another arm asks for a longer prefix. -/
theorem cachedEnd (go : Dispatch) (path : List V) (i : Nat) (xs : V)
    (cache : Cache) (history : Array (Option (V × V)))
    (found : ((cache.find? fun row => same (.list path) (.list row.1)).map Prod.snd).getD #[] =
      history)
    (past : history[i]? = none) (ended : history.back? = some none) :
    (ask go path i xs).run.run cache = pure (.ok none,cache) := by
  funext st
  simp only [ask, seen, ExceptT.run, StateT.run, bind, ExceptT.bind, StateT.bind,
    ExceptT.bindCont, ExceptT.mk, Functor.map, StateT.map, get, getThe, MonadStateOf.get,
    MonadLift.monadLift, monadLift, liftM, ExceptT.lift, StateT.get, pure, StateT.pure,
    ExceptT.pure, found, past, ended]

/-- A producer error or control transfer must escape pattern probing.
    It cannot be interpreted as a mismatch or a normal end of input. -/
theorem probeFailure (go : Dispatch) (path : List V) (xs : V) (st finish : Store)
    (signal : Signal) (h : (go (.pull xs)).run.run st = (.error signal,finish)) :
    ((ask go path 0 xs).run.run []).run.run st = (.error signal,finish) := by
  change go (.pull xs) st = (.error signal,finish) at h
  simp only [ask, seen, ExceptT.run, StateT.run, bind, ExceptT.bind, StateT.bind,
    ExceptT.bindCont, ExceptT.mk, Functor.map, StateT.map, get, getThe, MonadStateOf.get,
    MonadLift.monadLift, monadLift, liftM, ExceptT.lift, StateT.get, pure, StateT.pure,
    ExceptT.pure, List.find?_nil, Option.map, Option.getD,
    StateT.lift, (show (#[] : Array (Option (V × V)))[0]? = none from rfl),
    (show (#[] : Array (Option (V × V))).back? = none from rfl), h]

/-- Erase addition by a pure zero when the left side is known to return
    an Integer. Keep every effect of evaluating that left side once. -/
theorem addZero (go : Dispatch) (left right : Tree) (tailPos : Bool)
    (start finish : Store) (x : Int)
    (lhs : (go (.eval left)).run.run start = (.ok (.int x),finish))
    (rhs : (go (.eval right)).run.run finish = (.ok (.int 0),finish)) :
    (infixExpr go tailPos (.str "+") left right).run.run start =
      (go (.eval left)).run.run start := by
  rw [lhs]
  change go (.eval left) start = (.ok (.int x),finish) at lhs
  change go (.eval right) finish = (.ok (.int 0),finish) at rhs
  simp only [infixExpr, ExceptT.run, StateT.run, bind, ExceptT.bind, StateT.bind,
    ExceptT.bindCont, ExceptT.mk, lhs, rhs]
  change ((do
    let v ← go (.eval right)
    binary "+" (.int x) v) : M V) finish = _
  simp only [bind, ExceptT.bind, StateT.bind, ExceptT.bindCont, ExceptT.mk, rhs]
  change ((Except.ok (Value.int (x+0)) : Except Signal V), finish) = _
  rw [Int.add_zero]

/-- Composition requests both operands before either type check, so a
    failing right operand wins over a left value of any type. -/
theorem composeOperands (go : Dispatch) (left right : Tree) (tailPos : Bool)
    (start mid finish : Store) (x : V) (signal : Signal)
    (lhs : (go (.eval left)).run.run start = (.ok x,mid))
    (rhs : (go (.eval right)).run.run mid = (.error signal,finish)) :
    (infixExpr go tailPos (.str ">>") left right).run.run start = (.error signal,finish) := by
  change go (.eval left) start = (.ok x,mid) at lhs
  change go (.eval right) mid = (.error signal,finish) at rhs
  simp only [infixExpr, ExceptT.run, StateT.run, bind, ExceptT.bind, StateT.bind,
    ExceptT.bindCont, ExceptT.mk, lhs, rhs]
  rfl

/-- A Set spread rejects an unhashable item with the store left by the pull
    that produced it. No request for a later item takes place. -/
theorem memberBeforeNext (go : Dispatch) (xs x tail : V) (start finish : Store)
    (pulled : (go (.pull xs)).run.run start = (.ok (.list [x,tail]),finish))
    (unhashable : hashable x = false) :
    (collect go xs none true).run.run start = (.error (.error "Hash"),finish) := by
  change go (.pull xs) start = (.ok (.list [x,tail]),finish) at pulled
  simp only [collect, ExceptT.run, StateT.run, bind, ExceptT.bind, StateT.bind,
    ExceptT.bindCont, ExceptT.mk, (show ((none : Option Nat) == some 0) = false from rfl),
    Bool.false_eq_true, if_false, if_true, pure, StateT.pure, ExceptT.pure, pulled, checked,
    unhashable]
  rfl

/-- A range operator tests its operands without converting them. The size
    of the Integer cannot turn a Type error into a Numeric one. -/
theorem rangeNeedsIntegers (x y : Int) :
    binary ".." (.int x) (.dec y) = fail "Type" ∧
    binary "..=" (.int x) (.dec y) = fail "Type" := ⟨rfl,rfl⟩

/-- Installation puts memoize at the location that a declaration compares. -/
theorem memoizeInstalled :
    (match ((install *> lookup "memoize").run.run {}).1 with
      | .ok (addr,_,_) => standard "memoize" addr
      | _ => false) = true := by decide!

/-- Every later location is a different binding, whatever value it holds. -/
theorem aliasNotStandard (addr : Nat) (later : builtins.length ≤ addr) :
    standard "memoize" addr = false := by
  have position : builtins.findIdx (·.1 == "memoize") = 4 := by rfl
  have size : builtins.length = 22 := by rfl
  simp only [standard, position, beq_eq_false_iff_ne]
  omega

#print axioms cachedEnd
#print axioms probeFailure
#print axioms addZero
#print axioms Santa.Supply.remaining
#print axioms rangePrefix
#print axioms readAfterWrite
#print axioms shadow
#print axioms foldLiteralAdd
#print axioms cachedProbe
#print axioms unfoldEnd
#print axioms excessArguments
#print axioms composeOperands
#print axioms memberBeforeNext
#print axioms rangeNeedsIntegers
#print axioms memoizeInstalled
#print axioms aliasNotStandard

end Santa.Model
