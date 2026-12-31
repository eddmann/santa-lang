package donner;

import java.util.function.IntFunction;
import java.util.stream.Collectors;
import java.util.stream.IntStream;

/** Bodies that continue in other JVM methods. The build repeats this with a tiny
 * -Ddonner.segment, so that every kind of split also runs nested in the others. */
final class SegmentTest {
    private static void expect(String expected, String source) {
        String actual = Values.display(Tests.result(source));
        if (!expected.equals(actual)) throw new AssertionError(actual + " from " + source.substring(0, 60));
    }

    private static String many(int count, String separator, IntFunction<String> item) {
        return IntStream.range(0, count).mapToObj(item).collect(Collectors.joining(separator));
    }

    public static void main(String[] args) {
        int n = 4000;
        expect("[6000, 35994000, -7]", "let xs = [" + many(6000, ", ", i -> "" + i * 2)
                + "]; [size(xs), sum(xs), [-7, 1][0]]");
        expect("[4000, 4000]", "let x = 1; let xs = [" + many(n, ", ", i -> "x + " + i) + "]; [size(xs), xs[-1]]");
        expect("[4001, 7]", "let x = 1; let ys = [7]; let xs = ["
                + many(n, ", ", i -> "x + " + i) + ", ..ys]; [size(xs), xs[-1]]");
        expect("[3000, 5999]", "let x = 1; let s = #[" + many(n, ", ", i -> "x + " + i % 3000)
                + "]; [size(s), max(..s) + 2999]");
        expect("[4000, 3999, [5, 1]]", "let x = 5; let d = #{" + many(n, ", ", i -> i + ": [x, " + i + "]")
                + "}; [size(d), d[3999][1], d[1]]");
        expect("4000", "let x = 1; max(" + many(n, ", ", i -> "x + " + i) + ")");
        expect("4000", "let x = 1; " + many(n, " + ", i -> "x"));
        expect("3999", many(n, "\n", i -> "let v" + i + " = " + (i == 0 ? "0" : "v" + (i - 1) + " + 1")) + "\nv3999");

        // Arms see bindings, guards and one shared probe across methods.
        String arms = many(3000, "\n", i -> "[" + i + ", x] if x > " + i + " { [x, " + i + "] }");
        expect("[[9, 0], [3000, 2999], nil, 3]", "let mut pulls = 0; let f = |v| match v { " + arms + " }\n"
                + "let r = [f([0, 9]), f([2999, 3000]), f([5, 5])]\n"
                + "f(2999..=3000 |> map(|x| { pulls = pulls + 1; x })) \n"
                + "[r[0], r[1], r[2], pulls + 1]");
        expect("true", "let f = |n| match n { " + many(3000, " ", i -> "'" + i).replaceAll("'(\\d+)", "$1 { $1 == 9 }")
                + " _ { if n > 100000 { n == 100001 } else { f(n + 1) } } }; f(99900)");

        // A return leaves every enclosing part. The rest of the function must not run.
        String steps = many(2000, "\n", i -> "s = s + (if s >= limit { return [s, " + i + "] } else { 1 })");
        expect("[[0, 0], [1500, 1500], 2000]", "let f = |limit| { let mut s = 0\n" + steps + "\ns }\n"
                + "[f(0), f(1500), f(5000)]");
        expect("[7, 2000]", "let f = |x| { let xs = [" + many(2000, ", ", i -> "if x == " + i + " { return 7 } else { x }")
                + "]; size(xs) }; [f(1234), f(-1)]");
        expect("[1, 2]", "let f = |x| { " + many(1500, "\n", i -> "let a" + i + " = |y| x + y") + "\n"
                + "let h = || g(); let g = || 2\n[a1499(0), h()] }; f(1)");

        try {
            Tests.result("let x = 1; let f = |y| [" + many(n, ", ", i -> i == 3000 ? "y / 0" : "x") + "]\nf(1)");
            throw new AssertionError("Missing failure");
        } catch (Fault error) {
            if (!error.code().equals("ZeroDivision") || error.frames().size() != 2
                    || !error.frames().getFirst().function().equals("f"))
                throw new AssertionError(error.frames());
        }

        // A range loop is a single method, unless its body is too long for one.
        for (int lines : new int[] {1000, 4500})
            expect("" + 199 * lines, "let mut x = 0; 0..200 |> each(|i| { x = 0\n"
                    + many(lines, "\n", i -> "x = x + i * 1 % " + (i + 1000)) + " }); x");

        // More functions than one class file holds.
        var wide = Program.compile(many(35, "; ", j -> "let f" + j + " = ["
                + many(1000, ",", i -> "|x| x + " + i) + "]") + "; f34[999](1)");
        if (wide.classFiles().size() < 2) throw new AssertionError("Expected several classes");
        if (!Values.display(wide.start(java.util.Map.of()).run()).equals("1000")) throw new AssertionError();
        System.out.println("Bodies in several methods and classes passed");
    }
}
