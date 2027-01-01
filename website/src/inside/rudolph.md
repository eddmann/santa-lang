## Compile once or run immediately

Rudolph first builds Santa IR, a list of operations and branches for each function. Here the compiler can see that a mapped collection feeds directly into a sum. It can combine those operations before passing the program to LLVM for native code generation.

Running a file loads LLVM in the CLI process. Its ORC linker connects the generated code to the runtime in memory. With `--compile`, LLVM runs its optimisation passes and the system linker creates an executable. You can copy that executable to a compatible x86-64 Linux machine and run it without installing Santa or LLVM there.

@source src/llvm.rs|a.error((a.LLVMRunPasses)(|6

## Where the first number ends

In `1..=6`, does the first dot belong to the number? The scanner checks the byte after it. A digit would begin a decimal fraction. Here the next byte is another dot, so the scanner finishes the Integer token at `1`. It then tries `..=` before the shorter `..`, preserving the inclusive endpoint.

The parser gives the range operator higher precedence than the pipe. The resulting range node carries a lower bound, an optional upper bound and an inclusion flag. The pipeline wraps that node. Later, the compiler can recognise a finite range directly from this shape, without executing the program.

@source src/parse/lex.rs|i = digits(s, i);|8

## Fit a value into one machine word

How can native code return a tiny Integer and a whole Dictionary through the same interface? Rudolph passes a 64-bit word between generated code and its Rust runtime. A set high bit identifies an Integer with a signed 63-bit payload. The word for `42` carries the value directly.

When that bit is clear, a few small codes represent nil, booleans and an argument hole. Larger codes select a slot in the current call frame. That slot can hold a collection, a closure or a much larger Integer backed by `BigInt`. Try crossing the upper boundary with `4611686018427387903 + 1`. The representation changes while the answer stays exact.

@source src/frame.rs|fn val(&self, i: usize)|11

## Enter a native function

Set `SANTA_RUDOLPH_GENERAL=1` to follow the ordinary CLI route through `1..=6 |> map(double) |> sum`. The compiler emits a function for the script and another for the body of `double`. Each has a position in the module's code table. A call frame holds the current environment, arguments and temporary values.

When the traversal needs the first doubled value, the runtime selects the callback's function by its index and passes it the frame. The generated code multiplies the first argument by two. A successful return hands back a word that the frame decodes into a Santa value. Zero in this interface signals an interrupted calculation. Santa's Integer zero has its own tagged representation.

@source src/frame.rs|pub fn run(&mut self, id: usize)|9

## Leave an argument open

A function such as `|[x, y]| x * x + y * y` can also have a second entry point. Rudolph checks the shape of the pair and passes both integers directly in registers. A Decimal or a very large Integer takes the ordinary path. Look for `scalar` beside the function body in the output of `--emit-santa-ir`.

The value of `double` combines a compiled function with its lexical environment. Here the multiplier is a literal. Change it to an outer binding and the compiler records that name among the function's captures. A mutable capture keeps a shared location, so a later write is visible when the function runs.

On the ordinary route, `map(double)` supplies just one of two required arguments. The dispatcher saves the target and argument slots, leaving a hole for the collection. When the pipe supplies the range, the dispatcher fills that hole and continues with the original target. User functions use exactly this machinery too.

@source src/apply.rs|if let Target::Partial(target, slots)|12

## Share one observation across match arms

Suppose two match arms inspect the first item of a lazy sequence. The first arm rejects its value. If the producer prints a message, should the second arm print it again just to examine the same item?

Rudolph gives the match a `Probe`. It keeps a cursor and a cache of child probes for positions already observed. A request for another position advances the cursor only as far as needed. A failed arm leaves those observations available to the next arm. If a later arm binds a lazy tail, the runtime puts already observed items belonging to that tail back in front of the remaining producer.

@source src/pattern.rs|pub struct Probe {|7

## Copy a page when a List changes

Imagine keeping an old List of 1,024 small integers and changing position 300 in a new version. Rudolph can pack those integers into eight pages of 128 slots. The update targets page two at offset 44, counting from zero.

The page directory is a persistent vector. A shared page gets copied on the first write, while the other seven pages remain shared. Rust's `Rc::make_mut` can reuse a page when only one owner remains. Replacing the integer with a String widens that page to general Santa values. Reading position 300 in the original List still returns the old integer.

Look for `index_word` in the output of `--emit-santa-ir`. For a packed List and a small integer index, Rudolph can turn the stored word directly into the tagged return value. It skips the allocation of an arbitrary-precision Integer.

@source src/list.rs|let at = i + self.start;|4

## Pull one doubled value at a time

The ordinary implementation of `map` over a range builds a stream. It saves the range as its starting state and the callback as part of the step. At this point, `double` has run zero times.

Now `sum` asks for an item. The map step pulls `1` from the range, calls `double` and returns `2`. The next request starts at `2` and returns `4`. The consumer can advance its own copy of the stream without affecting a second traversal. Replace `sum` with `take(2)` to stop there. No work on the remaining four inputs is necessary.

@source src/fast.rs|Self::Map(kind, f) =>|8

## Keep a captured variable alive

Picture a function that creates a mutable counter and returns a closure that increments it. The function's frame can disappear, but the returned closure still needs the counter's location. A function that discards its counter leaves a different memory graph.

Rudolph records which locations and memo tables were created during each call. At exit the collector traces references from the result and from older locations or tables changed during the call. This second path matters when a function saves the closure into an outer variable and returns nil. Persistent values from before the call cannot lead to anything new, so the trace passes over them however large they are. Reachable handles survive into the enclosing call. The collector can reclaim the others without scanning the native stack.

@source src/reclaim.rs|if self.initialized.len() > self.current.start {|11

## Compile the library alongside the program

The shared definition of `map` starts life as Santa code. When Cargo builds Rudolph, a Rust build script reads the same `standard.santa` used by the other engines. It invokes Rudolph's compiler, passes the generated IR to LLVM and saves the resulting object file. That code ships with the runtime.

At execution time the dispatcher can recognise a closure from the distributed library and choose a specialised traversal for supported arguments. Defining your own function named `map` cannot trigger that shortcut just by spelling its name the same way. The dispatcher checks the closure's origin before trying the native implementation.

For the source check, Rudolph can reuse the compiled definitions when the bytes match. It disables native library replacements, so the compiled Santa bodies still run.

@source build.rs|let source = fs::read_to_string(path).unwrap();|5

## Fold the pipeline into one loop

Use `--emit-llvm` on the six-number example. The standalone compiler recognises a bounded range, a pure multiplication and a final sum. Search the emitted IR for `fused range`. Two `phi` instructions pick the current input and running total according to which branch entered the loop.

```llvm
%iter8 = phi i64 [ 1, %b5 ], [ %next8, %b9 ]
%acc8 = phi i64 [ 0, %b5 ], [ %sum8, %b9 ]
```

The first visit starts at one with a total of zero. Subsequent visits carry the previous iteration's results. Checked multiplication and addition bring the total to 42. If arithmetic overflows, Rudolph can restart the pure computation through ordinary calls. A callback that prints each item rules out this transformation because replaying it could repeat an effect.

Try `[1, 2, 3] |> map(_ * 2) |> filter(_ > 2) |> reduce(+)`. Look for `fused list stages=2 sink=reduce` in the LLVM output. Rudolph doubles each element, skips 2, saves 4 as the first accepted item and adds 6 to get 10. Replacing `reduce(+)` with `fold(5, +)` starts the total at 5 and gives 15.

Some callbacks need the ordinary call path. A callback that prints can still feed a sum directly through a separate runtime loop. If an early result is a String, that loop waits for the remaining callbacks before reporting the error.

Now increase the upper bound. Try `1..=1000000 |> map(_ * 2) |> sum` and look for `@chunk` in the LLVM output. Each chunk runs the same loop over its own slice of the range, starting its total at zero. On a machine with several available cores, Rudolph can run these loops at the same time. Adding their totals gives `1000001000000`.

Change `sum` to `find(_ > 5)`. The answer is `6`, and the search stops at the third input. Rudolph keeps this loop on one thread so that it never asks the callback for a fourth item.

@source src/compiler/pipeline.rs|pub(super) fn pipeline(&mut self|10

## Count the work behind a call

For a short puzzle, generating machine code can take longer than solving it. Setting `SANTA_RUDOLPH_CACHE` to an absolute path in a private, trusted directory lets repeated CLI runs reuse machine code. Each run still reads the puzzle input and starts with fresh bindings. To measure repeated execution, compile once and time the resulting executable separately. Then try a callback with an observable effect. The extra dispatch and the loss of loop fusion can change which part of the program dominates.

Native execution also has a finite call budget. Rudolph caps nested calls of your functions at 4,096. Library calls between them do not count. A recursive call that must return before its caller adds one keeps another application active. A tail call can hand its next function and arguments back to the dispatch loop and reuse the current application. This saves stack space even when the compiler cannot specialise the recursion.

@source src/apply.rs|pub fn apply(&mut self, fun: V, args: Vec<V>, site: Site)|8
