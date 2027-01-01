## Give the puzzle a BEAM module

Prancer borrows Erlang's compiler. Its front end translates Santa expressions into Erlang abstract forms, the data structures that describe an Erlang program. The OTP compiler turns those forms into BEAM bytecode. That division lets Prancer define what a pipeline means while OTP decides which registers to use.

The generated module exports `plan/0`, a function taking no arguments. Calling it gives the Runner a setup function, puzzle parts and tests. Our script has only setup. A puzzle could instead run setup once, snapshot its bindings and evaluate each part from that starting point. The plan keeps those decisions separate from compilation.

@source src/santa_compile.erl|compile(Module,Source,Mode) ->|8

## Find the two pipes

The scanner reads UTF-8 and records each token's line and column. When it reaches `1..=6` it sees an integer first. A decimal point would need a digit immediately after it. The next three characters therefore form one inclusive range operator. Names like `double` travel through the parser as binaries, keeping user input out of the VM's permanent atom table.

In the precedence table, ranges bind at level eight and pipes at six. The parser groups the range before applying either pipe. The second pipe becomes the outer expression. Its left child contains the first pipe and its right child is `sum`.

@source src/santa_parse.erl|prec('??')->1;|11

## Pack a range into four fields

Prancer represents `1..=6` as the Erlang tuple `{range,1,6,true}`. It can tell which number to yield next, where to stop and whether to include the endpoint. Increasing the endpoint to a million still takes four fields. The six integers in our example appear as the consumer asks for them.

Many other values use Erlang's own representations. Santa Integers grow with Erlang integers, Decimals use floats and Strings use UTF-8 binaries. The runtime recognises structured values by their tuple tags. A range with the marker `absent` in the endpoint field reports the Santa type `UnboundedRange`.

@source src/santa_value.erl|type(nil) ->|12

## Read the calls in the disassembly

In the compiled setup function, `make_fun3` creates a closure for `double`. A call to `santa_value:op/4` constructs the range. Prancer looks up `map` and `double` and calls `santa_rt:call/3`. The two pipes become calls to `santa_rt:pipe/4`. The first supplies the range. The second passes the lazy result to `sum`.

Look inside the callback itself. On OTP 27 the final instructions below load the multiplier, the argument, the source position and the operator. `call_ext_last` hands control to the runtime, which selects the right multiplication rule for the actual operands.

~~~text
{move,{integer,2},{x,2}}
{move,{y,0},{x,1}}
{move,{literal,{1,20}},{x,3}}
{move,{atom,'*'},{x,0}}
{call_ext_last,4,{extfunc,santa_value,op,4},1}
~~~

@source src/santa_compile.erl|rt(pipe,[expr(A,false),expr(B,false),site(P),lit(Tail)]);|10

## Fill the missing argument

Although `double` has one Santa parameter, the generated Erlang function takes three arguments. It receives a capture descriptor, the Santa argument list and the function itself for recursion. The descriptor for `double` needs no outer names. Replacing `2` with a variable from the surrounding scope would add a capture.

Now consider `map(double)`. The dispatcher knows that `map` needs two arguments. It saves the function and a list of slots equivalent to `[double, hole]`. The pipe provides the range, `fill` replaces the hole and the dispatcher can enter `map`. Keeping the slots as data lets a partial application outlive the call that created it.

@source src/santa_rt.erl|drive({fn,_,{_,Max},{partial,Original,Stored}}=F,Args,P,Parents,Pending) ->|13

## Let two patterns share one observation

Imagine matching the stream of doubles against `[0, .._]` and then `[x, .._]` in the same match. The first arm observes `2` and fails. The next arm binds `x` to that same `2`. If the doubling function also increments a counter, the counter has increased exactly once.

Prancer creates a cache for each match. An entry records a pull at a particular position inside a particular nested pattern. A failed arm drops its tentative bindings while leaving observations available. If a later arm captures a tail, Prancer preserves any already observed prefix of that tail. A new match starts with a fresh cache.

@source src/santa_pattern.erl|pull({lazy,_,_}=Xs,I,{match,Ref},Path,At) ->|8

## Remember the first key

How can a Dictionary provide both fast lookup and predictable iteration? Prancer keeps two persistent structures together. An Erlang map associates a key's lookup representation with the original key and current value. A queue records the order in which keys arrived.

Imagine adding gifts for Ada, then Lin, then changing Ada's count. The update finds an existing entry and keeps both the original key and the queue. Adding a new person extends the queue. Iterating the new Dictionary still visits Ada first. A variable holding the earlier Dictionary continues to see the earlier count because each update returns a fresh tuple.

@source src/santa_value.erl|add({Tag,Q,M},{H,K},V) ->|7

## Pull a double on demand

In the walkthrough, Prancer stores `map`, the callback and the range in a cursor. The first pull reads `1`, calls `double` and returns `2` with a cursor for the remaining range. The next pull starts at `2`.

In source mode the Santa definition builds a stream with `unfold`. Its step function returns an item and a new seed. A bare `nil` from the step signals exhaustion. Returning `[nil, next]` still produces one item. Pulling from the original cursor again replays the step, so consuming the same stream twice can repeat callback effects.

@source src/santa_fast.erl|pull({transform,Op,F,Xs},P,B) ->|12

## Keep an escaping closure alive

Suppose a function creates a mutable counter and returns a closure that increments it. Prancer gives the counter a numbered location in a map belonging to the executing process. A closure can carry that number long after its creator returns. BEAM's garbage collector sees the entire map as reachable while the process keeps it.

Prancer therefore also traces Santa locations. At a call boundary it records the highest location number so far. During a sweep it retains older cells, follows their current contents and traces outgoing values and pending work. The returned closure keeps its counter alive. Unreferenced younger cells can disappear from the map.

@source src/santa_store.erl|collect(Mark,Roots) ->|5

## See where sum collects its input

The build compiles `stdlib/standard.santa` into `santa_standard.beam`. During setup Prancer installs the public services and runs the module's installation function. A call to a recognised library function can take a shortcut if the source matches the expected revision and the arguments fit.

Prancer has shortcuts for Lists and bounded ranges. Here `sum` receives a lazy stream from `map`, so Prancer calls the compiled Santa definition. It checks and collects the doubled values, chooses an Integer or Decimal zero and folds the List. Here all six values are Integers. The fold starts at `0` and finishes at `42`. The intermediate List matters when estimating peak memory. [Watch the two passes](../../../inside/?engine=prancer#trace) and step past the sixth saved value.

The Core adapter compiles the source check into a separate module. Prancer runs those definitions without its library shortcuts, even when the source matches byte for byte.

@source src/santa_rt.erl|Result=try|10

## Reuse storage behind a guard

For a different workload, start with `xs = [0, 0]` in a mutable binding and keep a copy of the original value. Iterate `0..1000` with `each`, assigning `xs = assoc(i % 2, i, xs)`. The final pair is `[998, 999]`. The saved pair remains `[0, 0]`.

Prancer can compile a second version of this callback. It checks the library bindings, writable captures and range size before using a private integer table. If a value overflows a compact slot, the worker can retry with full-width entries before publishing anything. If an unsupported value appears, Prancer discards the attempt and runs the ordinary code from the original state. The doubling pipeline never uses this table.

@source src/santa_numeric.erl|run_table(Input,Steps,Run) ->|8

## Count the list cells you copy

Ordinary Santa Lists use Erlang linked lists. Prepending a head can reuse the entire tail. Appending a single item with `Xs ++ [X]` copies the left side, and repeating that on a growing List makes the total work quadratic. Prancer therefore moves a List of at least 128 values into a persistent tree at its first append. Its eager transform needs no index. It prepends results to an accumulator and reverses it once at the end.

For a small script, starting the VM and compiling a module can dominate the run. In `implementations/prancer`, save the example as `double.santa` and try the commands below. Running the compiled file again avoids compilation. Each invocation of `santa-run` still starts a VM.

~~~sh
./santac double.santa double.beam
./santa-run double.beam
./santa-disasm double.beam
~~~

@source src/santa_fast.erl|transform(Op,F,Xs,A,P,B) ->|12
