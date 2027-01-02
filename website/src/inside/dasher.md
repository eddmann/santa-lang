## Run Santa inside WebAssembly

Open Dasher’s compiler and you’ll find WebAssembly text, or WAT. Read a line like `(call $r_link ...)` from the inside out. The inner expressions supply arguments, then WebAssembly calls the named function. Dasher’s scanner, parser, evaluator and compiler are all written this way. A host such as Node supplies three services for importing source, reading data and printing text.

Follow the two calls to `$r_link`. The first links the standard library, the second our program. On a direct run, `setup` evaluates the linked program. Dasher can also write a new Wasm module with the library and program already linked. Either way, the six products from `double` add up to `42` inside WebAssembly.

@source src/runner.wat|(func $r_start|11

## Turn an expression into a function

In `1..=6 |> map(_ * 2)`, the scanner recognises `..=` as one token. The parser groups the range before the pipe. Now look inside the call to `map`. Where does the name of the number being doubled come from?

Dasher finishes parsing the argument, then lifts its free placeholder into a parameter. In `$p_lift`, `$p_replace` collects fresh parameters and rewrites their uses. If it found any, `$p_function` wraps the expression in a function, just like writing `|x| x * 2`. A complete argument such as the second `_` in `map(_ * 2, _)` stays open for the pipe to fill.

@source src/frontend.wat|(func $p_lift|8

## Count in groups of thirty bits

Small Integers fit directly in a signed WebAssembly reference called an `i31ref`. Add one to `1073741823` and the result needs more space. Dasher stores a tag, a sign and groups of 30 bits called limbs in a garbage-collected array. The lowest limb comes first. For this result the limbs are `[0, 1]`.

Why thirty? A pair of limbs can be multiplied and added to a running total with carry in a 64-bit register. A shift by 30 can move a whole limb. Arithmetic and bitwise operations share that layout. In `large.santa`, a shift by 90 bits needs several limbs and still returns an Integer. Adding `0.5` selects Decimal arithmetic instead.

@source shared/wasm/numbers.wat|(func $nBig |10

## Follow a pipe through two execution paths

Read `1..=6 |> map(double) |> sum` one pipe at a time. The direct evaluator computes the left side first. It calls the function on the right with that value as its only argument. The first pipe supplies the range. The next supplies a lazy sequence to `sum`.

For an exported program, Dasher emits Wasm instructions for the outer expressions. In the binary operator case below, the calls to `$em_child` generate the left and right operands in order. Look for the three operators that can skip the right operand. Those expressions go through the evaluator, as does the body of `double`. Both paths use the same Santa values.

@source src/emit.wat|(if (i32.eq (local.get $k) (i32.const 31))|8

## Keep an environment or save a slot

Consider two ways to make `double`. With `scale(2)`, the returned function remembers an environment where `factor` is bound to `2`. Dasher can reserve names for later function bindings in that environment too. That lets two functions call each other.

With `multiply(2)`, the function still needs an argument. Follow `$pad` below. Dasher copies the supplied arguments into an array and fills the remaining slots with a special marker. Supplying `21` fills the hole and lets the body run. Even `nil` would fill it, because `nil` is a value in its own right.

@source shared/wasm/functions.wat|(local.set $slots (call $get (local.get $f) (i32.const 6)))|10

## Save the first look at a sequence

Imagine a producer that counts every request. The first arm, `[0, .._]`, asks for item zero and sees `1`. When that arm fails, the next arm needs the same item to bind `x`. What should the counter say?

Dasher gives this match a buffer of observations and a cursor for the remaining input. In the loop below, `$k` is the requested position. If it is already in the buffer, the branch to `$done` skips the pull. The counter stays at one. Two separate calls to `first` start two traversals and the counter reaches two.

@source shared/wasm/functions.wat|(br_if $done (i32.lt_u (local.get $k) (call $r_count (local.get $buf))))|8

## Change one element and keep both Lists

Start with `let xs = [1, 2, 3]`. Where can `assoc(1, 9, xs)` put the nine? Dasher can share the original array and record an edit at position one. A read looks for the edit first, then falls back to the original array.

Follow `$vPatch` on a larger List. It takes five bits of the position at a time to choose one of 32 slots. It copies just the arrays on the path to the edit. Two edits made from the same starting List can therefore disagree about the middle item while sharing the rest.

@source shared/wasm/values.wat|(func $vPatch |10

## Ask a producer for one more value

Start the producer at one. Its first step returns `[2, 2]`. Read that pair as an item to deliver and a state to save. The next call receives the saved two and produces `[4, 3]`.

Dasher checks the shape of each result. A bare `nil` ends the sequence. A pair starting with `nil` delivers an item and keeps going. Look at the last line, where `$stream` pairs the step function with its next state. Creating this continuation leaves the next call to the consumer. That’s why `limit` can return before making a single request.

@source shared/wasm/functions.wat|(local.set $pair (call $call (local.get $step)|8

## Keep the counter alive

When `counter()` returns, its call has finished. Its local `n` still has a reader. The returned closure holds a reference to its environment, which keeps the mutable cell for `n` reachable by WebAssembly’s garbage collector. Assigning the closure to a second name shares that cell. Calling the factory again creates another one.

Follow a write to the cell below. The last `$set` stores the new value. The earlier lines handle a Santa runner rule. If a puzzle part first changes a cell inherited from setup, Dasher records its old value in a journal. Restoring the journal gives the next part the original counter.

@source shared/wasm/functions.wat|(func $assign |8

## Build seq from Santa and Wasm

Look for `unfold` among the functions Dasher installs before loading the standard library. Its group takes two arguments. Give it a state and a step function and it can make a lazy sequence.

The shared Santa library defines `uncons` using patterns. Give it `[2, 4, 6]` and it returns `[2, [4, 6]]`. That’s exactly the pair `unfold` expects. Put them together as `unfold(xs, uncons)` and you have the heart of `seq`. The library also checks that `xs` can be traversed.

@source shared/wasm/functions.wat|(func $bootstrap |8

## Count the calls a shortcut must preserve

Add `puts(x)` inside `double`. The total stays at 42, but now you can see which inputs contributed. Dasher attaches an optimised operation to the library’s `map` function. Saving it under another name keeps the shortcut. Defining your own `map` gives you an independent function.

For a range, the shortcut saves a cursor and the callback. Each request below pulls an input and calls `$fast_transform`. For `map` it delivers that callback’s result straight away. The same loop can support a filter by going round again when an item is skipped. Here you should see six lines in order before the total.

@source shared/wasm/fast.wat|(func $fast_pull |13

## Decide which work an exported program can skip

Run `build/santa --emit-wasm build/puzzle.wasm examples/puzzle.santa` in Dasher’s directory. The resulting file contains the engine, generated setup instructions and the linked program, including the library and imported source text. Treat sharing it as sharing those sources. A compatible host still supplies the I/O services.

Look for `$em_unpack` in the exported `start` function. It rebuilds the linked files from bytes, saving a fresh parse and import lookup. What about the cost of running the program? Compare `range.santa` with `list.santa`. Taking three results demands just three callbacks from a mapped range. Mapping the List has already run all 100 by the time `take` sees it.

@source src/emit.wat|(func $start (export "start")|14
