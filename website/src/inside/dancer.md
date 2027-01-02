## Give every temporary a number

Dancer compiles each Santa function into a prototype. Think of it as a recipe for one call. It lists the parameters, the code to execute, the registers required for intermediate values and any functions defined inside it. A register here is a numbered slot in a VM frame. The CPU can run the VM without having a matching physical register for each slot.

In our example, the outer program has ten registers. The compiler also creates a second prototype with just three registers for `double`. Each of the six calls can use that same recipe with a different argument. The playground’s Bytecode view uses this VM compiled to WebAssembly. [Inspect the instructions](../../playground/#example=double.santa) with the Bytecode button.

@source src/bytecode.rs|pub struct Proto {|9

## Decide what the pipe receives

The lexer keeps the position and spelling of each token and records whether it follows a line break. That last detail lets the parser tell when a new line continues a pipeline. Try placing each pipe on a new line.

Dancer's parser gives operators a numeric precedence. A larger number binds more tightly. The range operator scores eight and the pipe scores six. So by the time the parser sees the first pipe in `1..=6 |> map(double)`, both ends of the range belong to the expression on its left. The compiler can now emit one instruction to construct that range.

@source src/parser.rs|fn precedence(s: &str) -> u8|12

## Look inside a register

A register can contain an Integer at one moment and a callable at another. Rust's `Value` enum identifies which operations make sense. The Integer variant carries a `BigInt`. The Decimal variant carries a binary64 floating-point number. Converting an Integer to a Decimal can lose precision, so the VM keeps integer-only arithmetic exact.

There is no need to allocate six integers to represent the range in the example. One `Range` value points to a description of its endpoints and direction. Copying that value shares the description. The same approach lets two registers refer to a List or closure without duplicating its contents.

@source src/value.rs|pub enum Value {|12

## Execute a four-instruction function

When `double(3)` runs, Dancer reads the argument named `x` into register 1 and loads the constant 2 into register 2. The instruction `Binary(0, "*", 1, 2)` multiplies them. Its first operand is the destination. Register 0 now holds 6 and the next instruction returns it.

The VM moves both input values out of their temporary slots. That matters for larger values because the last owner of a collection may be able to reuse its storage. The instruction also has a source position. If multiplication fails, the VM can point back to the operator in the program.

@source src/vm.rs|Op::Binary(d, op, a, b) => {|12

## Save a binding or save an argument

Calling `scale(2)` in `closure.santa` produces a closure. Its code knows the name `factor`. The captured environment supplies the value 2 after the outer call has ended. A captured mutable name instead keeps a reference to a location so later assignments remain visible.

Compare `partial.santa`. Calling `multiply(2)` stores an argument in the first slot and leaves the second empty. The next call fills empty slots in order and resumes dispatch with the original function. This is also what happens when the pipeline supplies the missing collection to `map(double)`.

@source src/vm.rs|if let Target::Partial(target, slots)|12

## Replay an observation

Imagine a pattern that checks whether a lazy sequence begins with zero. The only way to answer is to ask for the first element, which might run a callback. If that element is one, the next arm still needs to see it.

The matcher remembers the items it has observed and the tail it can resume. It asks the producer for more only when a pattern needs a position beyond that saved prefix. If a later arm captures a rest pattern, a replay stream can yield the saved suffix before continuing with the original tail. A separate match has its own observations.

@source src/pattern.rs|while i >= self.saved.len()|11

## Choose the cheapest List representation

Santa exposes one List type. Dancer can store a general List as a persistent vector, a byte sequence as compact bytes or a long run of nil as a length and a sparse map of exceptions. A packed numeric base can also carry a map of later edits. All four layouts must agree about indexing and traversal.

When an update still shares storage with another value, the old value must survive. The outer reference and the persistent container each handle sharing at their own level. Replacing a byte with a String can force a change of layout without changing the caller's code.

@source src/items.rs|pub enum Items {|12

## Follow the next state

A lazy stream created with `unfold` remembers the current seed, a step function and the location of the call. Dancer invokes the step only when a consumer asks for a value. The step returns either nil for exhaustion or a pair containing an item and the next seed.

The distinction between nil and `[nil, next]` matters. The latter really does emit an item. The VM builds a new stream with the next seed, leaving the previous stream available for another traversal. In source mode, mapping over a range builds just such a producer. In the default VM, a specialised pipeline keeps the callback and the remaining range. Both paths wait for a request before calling `double`.

@source src/pattern.rs|Stream::Unfold(seed, f, origin, name) =>|13

## Find a path back to a cell

Reference counting handles many immutable objects efficiently. A recursive closure introduces a different problem. A binding can point to a closure whose environment refers back to the same binding. Dropping the last outside reference can leave a cycle.

Dancer keeps cells and memo tables in pools. At a safe point the VM starts from reachable objects, including live registers and pending calls, and follows their references. It can release unmarked slots even if they point to one another. Reusing a slot increments its generation, so an old handle cannot silently become a reference to a new binding.

@source src/vm/heap.rs|pub(super) fn collect(&mut self|12

## Know when to call Rust

Cargo embeds the shared Santa library as bytes. At startup Dancer parses and compiles those definitions with the same compiler used for your script. Library prototypes carry a flag. Once all arguments arrive, the VM can try a specialised operation if it recognises the bundled library and the values qualify.

In the walkthrough, `map(double)` creates a lazy transformation when it receives the range. Each pull reads the next number and calls `double`. The specialised `sum` consumes and checks each item, saving the values before adding them. This lets it choose the correct arithmetic even if a Decimal arrives late.

In source mode, Dancer bypasses library shortcuts even for an identical file. Its diagnostics count how many shortcuts ran, so the test can check the execution path as well as the result.

@source src/vm.rs|if self.fast && proto.library|11

## Refuse an unsafe shortcut

The six-number example never enters Dancer's specialised indexed loop. That path starts with `each` or `fold` on a finite range of at least 64 items. It checks the range length, callback instructions and captured values before trying a more compact representation.

For an eligible loop the VM can work privately on integer data and publish the result after success. A failed bound or arithmetic check sends the calculation back through ordinary execution. Repeating a callback that already printed a line would be observable, so the specialised plan excludes arbitrary calls and I/O.

@source src/vm/numeric.rs|if self.stress {|12

## Count calls before timing them

A register machine still pays for calling a function. A normal call needs a target, arguments, a frame and somewhere to return. A tail call can replace the current work in a dispatch loop, so a long chain of tail calls need not consume one Rust stack frame per step.

Before each nested step the VM compares its position with the end of the native stack and reports a resource error if too little is left. Another important cost is how often callbacks run at all. Replacing the range in `range.santa` with a concrete List increases the number of calls from three to one hundred while leaving the requested prefix unchanged.

@source src/vm.rs|if self.depth >= MAX_DEPTH|7
