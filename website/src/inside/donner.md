## Give the JVM a Santa program

Donner emits one class for the script, or several for a huge one. Each function and deferred section gets a static method. The JVM verifies the bytes when Donner links the class. A method handle lets the runtime call a body by its number, so the evaluator can drop the syntax tree.

Follow the example through the [class file](../#trace). The script lives in `body0` and the body of `double` lives in `body1`. Both take a context and an array of arguments. A fresh session can run the same compiled program again.

@source src/main/java/donner/Program.java|for (Unit unit : classes) {|6

## Finish parsing before reporting overflow

The scanner keeps offsets and line breaks. The parser uses them to tell when an expression can continue on the next line. It also tracks which underscores belong to an enclosing expression so it can turn `_ * 2` into a function.

A literal can overflow while the rest of a script still contains a syntax error. Donner remembers the literal’s position and finishes parsing. A malformed pattern or invalid expression takes priority. Only a syntactically valid program reaches the deferred numeric check.

@source src/main/java/donner/Parser.java|static Unit parse(String source, int base)|12

## Keep large integers exact

An Integer lives in a Java `BigInteger`. A Decimal uses binary64. That distinction matters above 2⁵³, where converting an Integer to a double can lose the very bit needed to order two values.

For a mixed comparison Donner constructs exact decimal representations of both operands. This use of `BigDecimal` is local to the comparison. A mixed addition still produces a Santa Decimal.

@source src/main/java/donner/Values.java|public static int compare(|6

## Read the operands of double

Select an input below. The method reads the first argument from an array and saves it in JVM local slot 2. It reloads the argument and fetches a constant from the compiled program. The JVM operand stack now holds both numbers. An invocation of `Context.times` consumes them and the method returns the product.

In this example both operands are Integers. For other combinations the method delegates to the full Santa operator rules. The source position travels with the call so a failure can point at the multiplication.

@source src/main/java/donner/Context.java|Object times(|4

## Keep holes distinct from nil

After `map(double)` the function still needs a collection. The runtime keeps the arguments so far and returns a function for the remaining positions. The pipe passes in the range. Only then does the call have enough information to run.

Java `null` marks an argument hole inside this array. Santa `nil` has its own representation and fills a position like any other value. Try passing nil to a predicate that tests for absence.

@source src/main/java/donner/Fn.java|int holes = Math.max|8

## Share observations across match arms

Suppose two arms inspect the first item of a lazy stream. Pulling the item might call a function that changes a counter. If the first arm fails its guard, the second must see the same item without another call.

A probe stores observations at each structural position. A later arm reuses the cached child or advances the continuation just far enough to answer a new question. An exhausted stream and a stream containing nil remain distinct.

@source src/main/java/donner/Patterns.java|Probe at(int i)|18

## Copy only the path to an edit

A List is a balanced tree with up to 32 elements in a leaf. Choose an index in the four-leaf example below. The edit clones that leaf and reconstructs the nodes on the way to the root. Read the two branches of the return expression to see which sibling survives unchanged.

A Dictionary also uses a vector, to store entries in insertion order. A separate hash index finds the position for a key. Replacing a value preserves its traversal position.

@source src/main/java/donner/Values.java|private Vec replace(|9

## Pull one result through map

Calling map creates a lazy transformation. The sum loop asks for an iterator. Each request pulls one input, calls double and passes the result straight to sum. The iterator remembers a pending item so two consecutive checks for availability call double only once.

A second traversal gets a fresh iterator. Santa code that calls uncons directly still receives a pair with a reusable continuation. An internal skip signal advances a filter without yielding an item. A mapped nil is a real result.

@source src/main/java/donner/Fast.java|final Iterator<Object> input = items(xs).iterator();|12

## Fork a puzzle session

A captured variable names a location. The active session holds its latest value. Puzzle parts can share immutable data and compiled methods while making independent writes to the same captured location.

Forking copies the write table and each memo table. It costs more as those tables grow. The JVM garbage collector can reclaim discarded tables and unreferenced hidden classes after the last session or closure releases them.

@source src/main/java/donner/Session.java|public Session fork(Session|6

## Install the Santa definitions

The build compiles the shared Santa library into an image. The first session links that image and runs it over the public services. Later sessions share the resulting definitions. Selected functions have Java implementations that can take over during installation.

Run `make compare-core IMPL=donner` to check both routes. The source run reads the canonical file directly. The optimised run uses the bundled library and its replacements.

@source src/main/java/donner/Program.java|String path = System.getProperty("donner.library");|10

## Know when the range formula applies

With a finite range, sum can use the number of items and the first and last values. The last value matters because the endpoint might be excluded. The product is even, so a right shift divides exactly by two.

Now add `map(double)`. The consumer receives a lazy stream. Mapping may have effects, so Donner requests each item. The general loop keeps a floating-point total from the start in case it encounters a Decimal late in the stream.

@source src/main/java/donner/Fast.java|private static Object sum(|14

## Separate compilation from execution

The CLI usually parses source, emits a class, links it and runs the program in a fresh JVM. A [compiled JAR](../../../implementations/donner/) saves parsing and emission. A Java application can go further by keeping a linked Program and starting a fresh session for each run.

These choices have different costs. Measure them separately. A long-running JVM can optimise frequently executed methods. A very large function can exceed the JVM limit on method size, so Donner divides it into several methods that share one context.

@source src/main/java/donner/Bytecode.java|private void segment(int pos, boolean returns|18
