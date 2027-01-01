# Build a calculator

How does a plus sign become an addition? In Santa an operator is a value. Store a few in a Dictionary and you have a calculator.

```santa
let operations = #{"+": +, "*": *}

let calculate = |left, symbol, right| {
  let apply = operations[symbol]
  apply(left, right)
}

calculate(6, "+", 7)
```

The lookup returns a function. Calling it gives **13**. The interpreter uses the same trick for ordinary binary operators. The table below is part of the interpreter that will run your next line.

```santa
6 + 7
```

Make addition multiply. Replace the function stored under `"+"` with `*`. Compare the tree before and after. It still says `+`, but the result is now **42**. You changed evaluation without changing the parser.

---
# Turn text into tokens

A calculator with three arguments needs someone to separate the numbers from the operator. A scanner can do that work from a single String.

```santa
let scan = |source| regex_match_all("[0-9]+|[+*]", source)

scan("16 + 7 * 2")
```

The small scanner reads **16** as one word. It silently skips anything unfamiliar. The interpreter keeps unmatched characters so the parser can reject mistakes. Each real token also carries its starting line, ending line and column. Select **Tokens** to see the words.

```santa
6 * 7
```

Change the scanner so the word `"6"` becomes `"7"` as the token is stored. Keep the positions intact. Compare **Tokens** with the text you wrote and predict the result before running it.

---
# Give a value a shape

The scanner reads the word true as four characters. The parser has to turn that spelling into a Boolean someone can evaluate.

```santa
let leaf = |word| match word {
  "true" { ["value", true] }
  "false" { ["value", false] }
  _ { ["name", word] }
}

map(leaf, ["true", "flag"])
```

A tag in the first position tells us what the other positions mean. A value is ready to use. A name needs a lookup. The interpreter nests these Lists to make a syntax tree. Open **Tree** and follow the body down to its leaf.

```santa
true
```

Have the parser build a false leaf for the word `true`. The tokens should stay the same. Find the first stage where the program changes.

---
# Decide what binds first

Should the calculator add or multiply first? The shape of the tree decides. A small precedence table tells the parser which operation belongs deeper inside it.

```santa
let power = #{"+": 9, "*": 10}

let group = |a, op, b, next, c| {
  if power[next] > power[op] { [op, a, [next, b, c]] } else { [next, [op, a, b], c] }
}

group(2, "+", 3, "*", 4)
```

This model groups two operations. The interpreter's `expr` repeats the decision recursively. When it reads the right side of `+`, multiplication has enough power to join that side. The outer operation is addition, giving **14**.

```santa
2 + 3 * 4
```

Raise the power of `+` from 9 to 11. Select **Tree** again. Multiplication should now sit above addition. Run it to see why the same five tokens give **20**.

---
# Walk the tree

A tree is ordinary data. Pattern matching can read its tags, and recursion can evaluate its children. Now we can connect the parser to the calculator.

```santa
let evaluate = |node| match node {
  ["value", x] { x }
  ["add", a, b] { evaluate(a) + evaluate(b) }
}

evaluate(["add", ["value", 35], ["value", 7]])
```

Visiting both children works for addition. Some operators decide whether to visit the right child at all. The interpreter evaluates the left first and leaves the right inside a call to `visit`. Here `false` is present, so `??` keeps it.

```santa
false ?? 42
```

Give `??` the behaviour of `||`. The right side is truthy, so the result becomes **true**. Try replacing `42` with `1 / 0` and compare both versions to see the cost of an extra visit.

---
# Give a name a location

A variable can change while its name stays the same. Use two closures over one local variable to represent a readable, writable location.

```santa
let cell = |initial| {
  let mut value = initial
  [|| value, |next| { value = next }]
}

let [get_value, write] = cell(6)
write(42)
get_value()
```

Both closures see the same location. In the interpreter, a scope maps names to cells. The assignment arm unpacks a writer and a permission flag. A failed permission check stops execution before the right side runs.

```santa
let mut answer = 6
answer = 42
answer
```

Add one to the evaluated right side before writing it. Check that the last expression now reads **43**. Then remove `mut` from the guest and see which check protects the cell.

---
# Capture a scope

What survives after a function returns? A closure can keep the bindings it needs, even when the caller later introduces the same names.

```santa
let make_adder = |amount| |x| x + amount
let add_six = make_adder(6)

add_six(36)
```

The interpreter saves the visible environment at definition time. At call time it adds the parameters. The right side of a Dictionary merge wins, so a parameter can shadow an outer name. These lessons disable the optional `prepare` shortcut to expose the tree walk.

```santa
let x = 2
let scale = |x| x * 6
scale(7)
```

Reverse the merge of `visible` and `locals`. Predict which `x` is read. The result drops from **42** to **12** because the outer binding wins.

---
# Fill the holes

A call can supply some arguments now and leave the rest for later. A closure is enough to remember the arguments already supplied.

```santa
let bind_left = |f, left| |right| f(left, right)
let six_times = bind_left(*, 6)

six_times(7)
```

The interpreter supports several holes in arbitrary positions. It uses a distinct function identity as a marker, so a real `nil` can still be an argument. The helper `fill` walks stored slots and incoming values from left to right. The call runs when its required positions are filled.

```santa
let multiply = |a, b| a * b
let by_seven = multiply(_, 7)
by_seven(6)
```

Double only the incoming value used to fill a hole. The partial call should now produce **84**. Try a direct call to `multiply(6, 7)` as a control.

---
# Connect functions

A pipe sends a value to a function. Composition makes a new function to use later. Both ideas fit in a single line of Santa.

```santa
let compose = |f, g| |x| g(f(x))
let add_one = |x| x + 1
let double = |x| x * 2

10 |> compose(add_one, double)
```

The interpreter also preserves how many arguments the first function accepts. It asks for that information using `shape_key`, a unique closure. The composed function forwards its arguments, then passes one result to the second function.

```santa
let add = |n| n + 10
let double = |n| n * 2
1 |> (add >> double)
```

Reverse the order inside `compose` so `double` runs first. The original gives **22**. The reversed version gives **12**. How would you express each ordering with two pipes?

---
# Choose a matching arm

A pattern can extract values as it checks a shape. A guard can then use those names to decide whether the arm should run.

```santa
let describe = |pair| match pair {
  [x, y] if x == y { "equal" }
  [x, y] { x + y }
}

describe([3, 4])
```

In the interpreter, a successful probe produces bindings. A mismatch produces `nil`. Each matching arm gets a child scope so its guard can read the new names. If the guard fails, the next arm gets a chance.

```santa
match [3, 4] {
  [x, y] if x == y { 99 }
  [x, y] { x + y }
}
```

Remove the guard evaluation from `choose` while keeping the scope check. The first pattern still matches, and now the result is **99**. Try a first arm with three elements. Does it also match?

---
# Ask for one more item

How do two match arms look at the first item of a lazy sequence without asking its producer twice? Store what the first arm has already observed.

```santa
let numbers = unfold(7, |n| [n, n + 1])
let [head, tail] = uncons(numbers)

[head, take(2, tail)]
```

The producer can go on forever. The consumer decides when to stop. The interpreter saves a prefix during one match and returns a one-element List for a successful read. Even `[nil]` means an item was present. The first pattern below observes 7 but fails, so the second reads the saved item.

```santa
let stream = unfold(7, |n| [n, n + 1])
match stream {
  [0, .._] { 0 }
  [x, .._] { x }
}
```

Add one on the cached path only, where the cursor returns `[observed[i]]`. A result of **8** tells you the second arm used that path. Remove the first arm and try again.

---
# Let functions find each other

A function can mention a name that will be bound later. A call still needs that binding to be ready when the body actually looks it up.

```santa
let even = |n| if n == 0 { true } else { odd(n - 1) }
let odd = |n| if n == 0 { false } else { even(n - 1) }

even(4)
```

The interpreter scans the body backwards to reserve cells for later functions. A frame keeps those reservations separate from the names visible now. When `even` captures its environment, its fallback map contains a cell for `odd`. The later declaration fills it.

```santa
let even = |n| if n == 0 { true } else { odd(n - 1) }
let odd = |n| if n == 0 { false } else { even(n - 1) }
even(4)
```

Remove `future` from the captured fallback map. Look for a name error on `odd`. Now try `even(0)`. Its base case never follows that missing link.

---
# Bootstrap the library

What does a language have to provide to get a useful library? Start with a function that takes a prefix and one that reads a position.

```santa
let first_item = take(1) >> get(0)

first_item(6..)
```

This lab gives the guest 11 public services and evaluates the 72 definitions in `standard.santa`. You can edit the very same library that ships with Santa. Dancer still supplies the host operations used by The interpreter itself.

```santa
first(6..)
```

Make `first` take two values and read index 1. The open range now gives **7**. Try a one-item List. Why do we need both changes to the definition?

---
# Isolate the puzzle parts

A puzzle can share input between parts. Assignments made by one solution must stay local to that run. A small undo operation shows how to restore the previous state.

```santa
let mut n = 0
let saved = n
let undo = || { n = saved }

n = n + 1
let changed = n
undo()
[changed, n]
```

The interpreter records an undo closure on each write, including updates to memo tables. Applying them in reverse order restores the original state even after multiple writes to one cell. This lab runs the real Runner with host reads disabled and displays both part values.

```santa
let mut n = 0

input: 1

part_one: {
  n = n + input
  n
}

part_two: n
```

Replace the body of the undo callback with `nil`. Both parts now see **1**. Restore the original version and add a second assignment in part one. What does part two see?

---
# Interpret the interpreter

An interpreter accepts source text as a value. What happens when that text is another copy of the interpreter?

```santa
let evaluate = |[op, left, right]| op(left, right)
let run = |program| program()

run(|| evaluate([*, 6, 7]))
```

The small example passes a program as a closure. Here we take the extra step of passing **source**. Dancer runs an outer The interpreter, which reads and executes a second The interpreter. That inner copy parses your guest. The editor changes only the inner interpreter. Tokens and Tree inspect the guest directly. Allow a few seconds for the nested run.

```santa
6 * 7
```

Add one to the result in the inner `interpret_with`. A result of **43** tells you exactly one interpreter changed. Try a different calculation and predict the result at each layer.
