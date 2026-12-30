## Read an expression as a tree

Look at `x * 2` inside `double`. Cupid keeps a tree with a multiplication node and two children. Each time the callback runs, the evaluator visits that same node with a fresh argument. The first visit multiplies 1 by 2. The last multiplies 6 by 2.

This design makes it easy to follow a language rule into the interpreter. In OCaml, each kind of expression has a constructor. Find `Binary` below, then look for the matching case in `eval.ml`. A tree walk repeats work. Unless a shortcut applies, every call must inspect the nodes again and decide what to do.

@source syntax.ml|type expr = { start:pos|10

## Where the range ends

Why does `1..=6` start with an Integer? The lexer reads the digits, then checks whether a dot is immediately followed by another digit. Here the first dot is followed by a second dot. The lexer keeps `1` separate and recognises `..=` as a single token.

The parser gives a range higher precedence than a pipe. It builds the inclusive range first, then groups the pipes from the left. The outer pipe connects the whole mapped expression to `sum`. Try putting each pipe at the beginning of a new line. A token records whether a line break preceded it, and the parser explicitly allows a leading pipe to continue an expression.

@source lexer.ml|let j=digits (i+1) in|8

## Three ways to represent six numbers

A range, a List and a lazy sequence might all yield the same six Integers. Cupid can tell them apart by matching the constructor of an OCaml value. The range `1..=6` becomes an `Interval` with start 1, endpoint `Some 6` and an inclusive flag. Its endpoints use Zarith's arbitrary-precision `Z.t`.

The mapped range becomes a `Stream`. Its cursor describes how to get the next value. Calling `list` on it produces a `Seq` containing a persistent vector of all six results. That last name can be surprising. In Cupid's source, `Seq` represents a concrete Santa List, while the public Santa function `seq` requests a lazy view.

@source value.ml|type value =|10

## Follow the left side of a pipe

Start at the outermost `Binary` node. Cupid evaluates its left child first. That child is another pipe, so the interpreter descends again until it reaches `1..=6`. It evaluates the endpoints and constructs the interval. No multiplication has happened yet.

The inner pipe evaluates `map(double)` and calls the resulting function with the interval. The result is a lazy producer. Only now does the outer pipe look up `sum` and call it with that producer. The tiny branch for `|>` below accounts for both calls. You can predict their order without knowing anything about how either library function works.

@source eval.ml|let start=require_int ctx p x|9

## What waits inside map(double)

A closure keeps its body and the bindings it needs from its surroundings. In `|x| x * 2`, the 2 is a literal and the only name is a parameter. Cupid can replace the read of `x` with a lookup in argument slot zero. A function that captures a mutable outer variable instead needs access to that variable's location.

There is another kind of slot in `map(double)`. Here the caller has supplied only one of two required arguments. Cupid saves `double` and an empty slot in a partial function. The pipe fills that slot with the range. In the excerpt, `Result.Error` carries the partial back to the dispatcher as a normal Santa value.

@source eval.ml|let rec fill acc old args|11

## Remember what a failed pattern saw

Imagine a lazy producer that counts each pull and yields 1, 2, 3 and so on. A first match arm tries `[1, 9, .._]`. It reads two items and fails on the second. The next arm accepts `[1, ..tail]` and asks for `first(tail)`. What should the counter say?

The answer is 2. Cupid gives all arms of this match a shared view of the subject. It keeps the inspected prefix and a cursor for what comes next. The captured tail saves the already observed 2 in front of that cursor. Reading the tail recovers 2 without another call to the producer. A separate match gets its own view.

@source pattern.ml|let remainder apply ctx p v count|8

## Change a leaf and keep both Lists

Suppose you keep the six doubled values in `xs` and compute `assoc(2, 99, xs)`. The old List still contains 6 at index 2. Cupid can store all six items in one leaf, so this update copies one small array and replaces a single entry in the copy.

For larger Lists, Cupid joins leaves of up to 32 items into a balanced tree. At each fork, compare the requested index with the length of the left subtree. If the edit goes right, subtract that length and reuse the left subtree unchanged. Only the nodes along the edited path need rebuilding. Both roots remain usable.

@source vector.ml|let rec set tree i x|7

## Pull one double at a time

The bundled implementation of `map` recognises a lazy input. It creates a stream whose next step is `Select`, carrying the operation name, the callback and the remaining input. When `sum` asks for an item, Cupid pulls 1 from the interval, calls `double(1)` and yields 2 with a new cursor.

The running totals are 2, 6, 12, 20, 30 and 42. One more request discovers the end without calling `double` again. Keep the original stream and sum it twice. Both traversals start from the original cursor, so the callback runs twelve times in total. A replayable cursor does not cache every result.

@source traversal.ml|Select(kind,f,xs) ->|8

## Undo a puzzle part's writes

Imagine setup creates a mutable counter at zero and a function that increments and returns it. Part one adds the results of two calls and gets 3. Part two calls it once and gets 1. How can both parts use the same closure?

Cupid opens a snapshot for each part. On the first write to an inherited cell, it records the previous contents and ownership token in an undo log. Further writes in that snapshot reuse the entry. Cleanup restores the old state even if evaluation raises an error. Cells created inside the part already carry its token. Keeping them out of the log lets OCaml reclaim them as soon as they become unreachable.

@source value.ml|let save_cell store cell =|7

## Load the library as Santa code

Dune embeds the shared `standard.santa` file in the executable. A fresh interpreter starts with 11 services and 11 operators. It parses and evaluates the library in that environment, producing the bindings that your program sees. The same evaluator can also run an edited library supplied to the test adapter.

In optimised mode, Cupid checks for an exact match with `Standard.source` before using its shortcuts. In source mode the Core adapter disables those shortcuts even for an identical file. This matters for a name like `sum`. Define your own `sum` that always returns 7 and the final pipe calls your function. Its name alone cannot trigger Cupid's numeric shortcut.

@source eval.ml|let bootstrap ?(optimized=true) ctx source =|4

## Keep two totals until the end

Our pipeline takes a shortcut in `fast.ml`. The question for `sum` is whether a Decimal might appear after thousands of Integers. Santa requires Decimal arithmetic from the beginning if any item is a Decimal. Replaying a producer to find out could repeat its effects.

Cupid keeps an exact Integer total and a floating-point total side by side. Once a Decimal appears, it can stop updating the Integer total. If the stream ends with only Integers, as it does here, Cupid returns the exact 42. Try changing `2` to `2.0` in the callback. The Decimal result comes from the other accumulator, with the same six callback invocations.

@source fast.ml|let sum apply ctx p xs =|10

## Count the cost of looking back

Save the mapped range in `xs` and compare `xs[1]` with `xs[-1]`. Cupid can compute a position in a bounded range directly. After `map`, the callback may have effects, and each lookup must observe the appropriate sequence of calls. The first lookup runs `double` twice to reach 4. The second starts again and runs it six times to reach 12.

For a negative index, Cupid keeps a queue of just the required suffix. Looking up the last item needs only one queued value, yet it still requires the entire traversal. On an endless producer it never finishes. For repeated lookups on finite data, consider collecting the results once.

@source traversal.ml|let suffix=Queue.create () and keep=Z.neg i in|10
