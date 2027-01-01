## One compiler, two front doors

Start at `compile-program`. Blitzen accepts a file from the Santa CLI or through Racket’s `#lang santa` reader. Both paths read Santa syntax and generate Racket forms. A form is a piece of Racket code represented as data. Racket can compile those forms into a module, including the code for imported files.

Look at the work that happens before the first multiplication. Blitzen must resolve imports and check each file, even if the code that uses an import will never run. A module’s initialisation waits until the import executes.

@source collects/santa/private/compile.rkt|(define (compile-program|10

## Give a hole a name

Replace `double` with `_ * 2`. How does the compiler give that underscore a value? At the end of a placeholder region, the parser walks the expression and creates a parameter for each hole it finds. The result behaves like an ordinary function.

Racket’s `gensym` gives each parameter a distinct identity. Even if a program uses the same printed name, that binding cannot steal the parameter. Notice how a call treats the callee separately from its arguments. The parser has already closed the arguments’ own placeholder regions.

@source collects/santa/private/parse.rkt|(define (lift e)|13

## Decide what equality means

An Integer such as `2` is a Racket exact integer. A Decimal such as `2.0` is a finite floating-point number. Santa can compare them numerically while still distinguishing them as Dictionary keys.

Strings need a different trick. A suffix can keep a reference to the original text and an offset. Two equal strings might have different backing storage. See how the equality procedure checks the contents so both strings retrieve the same Dictionary entry.

@source collects/santa/private/values.rkt|(struct text (source start)|10

## Read generated code inside out

Find `(* a b)` in the [generated Racket procedure](../../?engine=blitzen#trace). Read outwards to the test for exact integers. Blitzen binds both operands once, in order. When `double` receives a Decimal, the same compiled procedure falls back to the full Santa operator.

A compiler cannot use that strategy for every operator. Look at `??` below. The right side must stay inside the branch or it would run even when the left side supplies a value.

@source collects/santa/private/compile.rkt|[(node 'binary p (list op a b))|17

## Keep a function’s surroundings

When Blitzen creates `double`, it saves the names visible at the declaration and slots for functions declared later in the same body. Calling the closure builds a scope from those saved bindings. The caller’s local variables cannot change what those names mean.

Follow the direct path for a simple parameter such as `x`. Then try a List pattern instead. The general path binds the items of the argument before running the body. Partial application happens in the call machinery before either procedure receives its full arguments.

@source collects/santa/private/runtime.rkt|(define (close-over|16

## Try a pattern without losing an item

Imagine matching a lazy sequence against two arms. The first inspects the head but its guard fails. The next arm still needs the same head. Repeating a producer could print a message twice or read a different value.

Blitzen records observations as it inspects the sequence. Here the matcher keeps track of where it is in the pattern. Watch how the mode distinguishes an unsuccessful arm from a required binding.

@source collects/santa/private/patterns.rkt|(define (decompose|12

## Change one element of a List

For `assoc(1, 99, [10, 20, 30])`, Blitzen follows a path through a Racket treelist to the middle element. It copies that path and shares the untouched parts. A second name for the original List still sees `20`.

Move the index beyond the end. The code constructs the gap with repeated nils before adding the new value. A negative index instead counts from the original length.

@source collects/santa/private/services.rkt|(define (associate|13

## Stop after the requested items

Follow `1.. |> limit(3)`. The state contains the unconsumed input and a counter. Each successful probe returns an item and a new state. Look at the order of operations when the counter reaches zero. Does Blitzen ask for a fourth item?

The outer pair matters. A producer can yield `false` or `nil` as data. The absence of a pair signals the end of the stream.

@source collects/santa/private/collections.rkt|(define (limit n xs)|7

## Store a million copies

A List of a million equal items need not hold a million distinct copies. Blitzen uses Racket’s shared treelist nodes for a singleton pattern. For a longer pattern it repeatedly doubles a tree and combines the pieces it needs.

Look at the size check before either path. Sharing reduces the space needed to construct a List. A consumer that visits every element still does a million steps. The Racket collector can reclaim a shared node only once every reference to it is gone.

@source collects/santa/private/values.rkt|(define (repeat-value|16

## Load the Santa definitions

The bootstrap first installs operators and services. It then runs the compiled Santa library in the same environment. This gives a library function access to earlier declarations just as in a user program.

In an optimised build, Blitzen can substitute a Racket procedure when the corresponding library name is declared. Conformance also runs with an empty substitution table. Try tracing how the environment reaches the call to `library` in each mode.

@source collects/santa/private/services.rkt|(define (bootstrap|12

## Keep two possible answers

What happens if the last value in a long sum is a Decimal? Converting an exact total at the end can give a different result from doing every addition in floating point.

Blitzen computes the floating-point total from the first item. It also maintains an exact total while all the inputs are Integers. In our pipeline the exact result is `42`. Try a Decimal in the mapping function and follow the other return path.

@source collects/santa/private/collections.rkt|(define (sum xs)|10

## Count the work before a call

A short script pays for Racket startup and compilation. A long loop can spend more time resolving names. Blitzen turns source names into symbols and stores their locations in immutable tables. The generated code can use a local directly for a simple, unshadowed parameter.

Here a lookup checks the current scope, then captured scopes. Compare a captured multiplier with a literal `2`. They can produce the same answer while taking different paths to find the second operand.

@source collects/santa/private/runtime.rkt|(define (resolve env name p)|8
