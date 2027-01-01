## Turn Santa into a Lisp program

Imagine compiling our script by constructing a second program. In Common Lisp an expression like `(* x 2)` is itself a List that a compiler can consume. Comet uses that property to build Lisp expressions for Santa. Each generated call still has to follow Santa's rules for numbers, missing arguments and errors.

The call to `compile` below gives SBCL a Lisp function that takes an environment. The function returns both a value and the resulting environment. For the walkthrough these include `42` and a binding for `double`. Try [reading the generated forms](../../inside/?engine=comet#trace) before following the individual steps.

@source compiler.lisp|(defun compile-body|8

## Find the boundary of the range

Look closely at `1..=6`. The scanner has to distinguish a decimal point from the start of a range operator. The parser then has to decide how much of the expression belongs to the range. In our example the range binds more tightly than either pipe.

Comet uses a precedence threshold when parsing binary expressions. The first pipe takes the finished range on its left and the call `map(double)` on its right. The second pipe wraps this whole expression. Later the compiler can tell a pipe from an ordinary arithmetic operation by looking at the operator token on the node.

@source parse.lisp|(defun binary-expr|13

## Use Lisp integers for Santa integers

An Integer can start life as a small immediate value. If a multiplication produces more digits than fit, SBCL can represent the result as a larger integer allocated on the heap. Comet asks Lisp whether either representation is an integer. The answer is the same in both cases.

Other host distinctions need care. A Lisp string is a kind of vector. Look at the order of the checks below. The string case must win before the general vector case, or a Santa String could come back as a List. Likewise Lisp's empty list represents Santa `nil`, while an empty Santa List can live in a zero-length vector.

@source values.lisp|(defun tag|6

## Give each pipe a local variable

For `1..=6 |> map(double)`, Comet emits a Lisp `let` whose `input` variable holds the result of the range expression. Then it evaluates the right side, obtains a function and supplies `input` as the argument. The outer pipe does the same thing with the resulting sequence and `sum`.

Look for the choice between `jump` and `invoke`. Inside a function, a final call can hand the next function and its arguments back to the dispatch loop. If the caller still has work to do, the result must come back to it. For example, in `double(3) + 1` the addition still needs the product.

@source compiler.lisp|(defun emit-binary|12

## Keep a factor or leave a hole

A closure can carry a binding from the place where you defined it. In `|factor| |x| factor * x` the inner function captures an environment containing the cell for `factor`. Pass in `2` and that cell remains available when you later supply `21`.

A partial application takes a different route. In `multiply(2)` the function expects two arguments, so Comet keeps the first slot and a marker for the second. Calling the partial fills the open slot. A marker is distinct from a real value, which lets you supply `nil` deliberately.

@source calls.lisp|(defun supply|15

## Remember a failed observation

Suppose the first match arm asks whether the sequence starts with zero. An effectful producer increments a counter and yields one, so that arm fails. Trying another arm should let you bind the one you already saw.

Comet associates a cursor with the position it is examining. The cursor keeps both the prefix already observed and the next sequence to pull. Asking for position zero again can read the saved item. A new match starts its own observations, so the producer can run again.

@source bindings.lisp|(defun observe|11

## Edit a List and keep the original

Start with `let xs = list(0..1024)`. The default Comet image can hold all 1,024 integers in one vector. Evaluate `let ys = assoc(32, 99, xs)`. Where does the 99 go if `xs[32]` must still be 32?

Comet splits the vector around a 32-item page. It copies items 32 through 63 into a new page and writes 99 into slot zero. Then it joins the prefix, the new page and the suffix in a balanced tree. A large unchanged slice is a window into the original vector. Comet copies short slices so that a few surviving items needn't keep a huge vector alive.

A later edit follows the tree to the relevant piece and rebuilds the path back to the root. Comet uses this same List structure to remember insertion order for Sets and Dictionaries. A separate hash tree finds a key's position, so replacing a value leaves its key in place.

@source pages.lisp|(defun page-update|14

## Know when a lazy sequence ends

A Lisp function can return multiple values. Comet uses that facility for a lazy step. The first result is a Santa item, and the second tells the consumer where to continue. A missing continuation ends the traversal. The first result alone cannot answer that question because the item itself might be `nil`.

Follow the lazy branch of `enumerate` below. It calls the consumer once for each item, then replaces its local cursor. Keeping the original sequence lets another consumer start from the beginning.

@source values.lisp|(defun enumerate|12

## Save a counter across calls and puzzle parts

Two functions referring to the same mutable name share a cell. A closure that escapes its creator keeps the cell reachable by SBCL's garbage collector. Calling a counter factory twice creates two cells, so incrementing one leaves the other alone.

Puzzle parts introduce another lifetime. A counter created during setup should start each part at its setup value. On the first write to a cell that predates the branch, Comet saves its original contents. Cells created within the branch can be reclaimed as soon as their last reference disappears. Lisp's `unwind-protect` restores the recorded contents even if the branch exits early.

@source bindings.lisp|(defun write-cell|9

## Start with a library already in memory

When you build Comet, it installs the services that Santa programs can call and compiles the library in that environment. SBCL can save the resulting state in an executable. The next launch can begin with those definitions available.

For our pipeline, the shared definition of `sum` checks every mapped item and saves the values. A Decimal even at the very end would change the starting zero. With six Integers it starts at `0`, adds the saved products and returns `42`. Try the [two passes](../../../inside/?engine=comet#trace).

@source services.lisp|(defun bootstrap|10

## Accelerate the original function

What if someone saves `size` in another variable and calls it later? Comet attaches a specialised implementation to the existing function object. A reference to that object keeps the same arity and identity. A local definition named `size` remains a different function.

The shortcut can read a vector length directly. For arguments it doesn't handle, it calls the original Santa definition. The source-mode conformance run installs library definitions without these shortcuts, so both paths are checked against the same contract.

@source accelerate.lisp|(defun specialize|12

## Limit the work given to the native compiler

A puzzle can contain a very long List literal or many setup declarations. Compiling one huge Lisp expression can make the first launch expensive. Comet can divide a large top-level body into batches and compile each as its own function.

Every batch must pass on the current environment and the still-reserved names. Try imagining a binding at the very end of one batch being read at the beginning of the next. The boundary should be invisible to Santa. For a separate source of cost, try the exercise below and count how often the mapped function runs.

@source compiler.lisp|(defun emit-many|9
