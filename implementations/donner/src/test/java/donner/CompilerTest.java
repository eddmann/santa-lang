package donner;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.lang.classfile.ClassFile;
import java.lang.classfile.Opcode;
import java.lang.classfile.Instruction;
import java.nio.file.Files;
import java.util.List;
import java.util.Map;

/** Framework-free tests of the public compiler API and JVM image format. */
public final class CompilerTest {
    private static void equal(Object expected, Object actual) {
        if (!expected.equals(actual)) throw new AssertionError("Expected " + expected + ", got " + actual);
    }

    private static Program roundTrip(String source) throws Exception {
        Program compiled = Program.compile(source);
        var bytes = new ByteArrayOutputStream();
        compiled.writeTo(bytes);
        return Program.readFrom(new ByteArrayInputStream(bytes.toByteArray()));
    }

    private static void check(String expected, String source) throws Exception {
        Program program = roundTrip(source);
        equal(expected, Values.display(program.start(Map.of()).run()));
        equal(expected, Values.display(program.start(Map.of()).run()));
    }

    private static void branches() throws Exception {
        Program p = roundTrip("""
            let step = |x| if x > 10 { 1 } else { x }
            step(20)
            """);
        var model = ClassFile.of().parse(p.classFiles().getFirst());
        equal(2, model.methods().size());
        boolean branch = model.methods().get(1).code().orElseThrow().elementStream()
                .anyMatch(item -> item instanceof Instruction i && i.opcode() == Opcode.IFEQ);
        equal(true, branch);
        equal("1", Values.display(p.start(Map.of()).run()));
    }

    private static void snapshots() throws Exception {
        Program p = roundTrip("""
            let mut n = 0
            let f = memoize(|x| { n = n + 1; || [x,n] })
            f(1)
            input: [f(1), map(|_| n, 0..)]
            part_one: [input[0], f(2), first(input[1])]
            part_two: [input[0], f(2), first(input[1])]
            @slow test: { part_one: [] }
            """);
        Session base = p.start(Map.of());
        base.run();
        List<Section> sections = p.sections();
        equal("slow", sections.getLast().attribute());
        equal("part_one", sections.getLast().sections().getFirst().name());
        base.bind("input", base.eval(sections.getFirst()));
        var left = (Values.Vec) base.fork().eval(sections.get(1));
        var right = (Values.Vec) base.fork().eval(sections.get(2));
        equal(left.get(0), right.get(0));
        equal(false, left.get(1).equals(right.get(1)));
        equal("2", Values.display(left.get(2)));
        equal("2", Values.display(right.get(2)));
    }

    private static void imports() throws Exception {
        var dir = Files.createTempDirectory("donner imports ");
        var main = dir.resolve("main.santa");
        var sub = Files.createDirectory(dir.resolve("sub"));
        var counter = dir.resolve("counter.santa");
        var helper = sub.resolve("helper.santa");
        try {
            Files.writeString(counter, "\uFEFFlet mut x = 0; || { x = x + 1; x }");
            Files.writeString(helper, "import \"../counter.santa\"");
            var program = Program.compile("""
                let a = import "./sub/helper.santa"
                let b = import "./sub/../counter.santa"
                [a == b, a(), b()]
                part_one: import "./counter.santa"()
                """, main);
            var session = program.start(Map.of());
            equal("[true, 1, 2]", Values.display(session.run()));
            for (int i = 0; i < 2; i++) {
                equal("3", Values.display(session.fork().eval(program.sections().getFirst())));
            }
            equal("[true, 1, 2]", Values.display(program.start(Map.of()).run()));

            var cache = new Persistent();
            var source = "import \"./sub/helper.santa\"";
            Files.writeString(counter, "41");
            equal("41", Values.display(cache.compile(source, main).start(Map.of()).run()));
            Files.writeString(counter, "42");
            equal("42", Values.display(cache.compile(source, main).start(Map.of()).run()));

            Files.writeString(counter, "1 / 0");
            equal("7", Values.display(Program.compile("if true { 7 } else { " + source + " }", main)
                    .start(Map.of()).run()));
            Files.writeString(counter, "|| secret()");
            try {
                Program.compile("let f = " + source + "; let secret = || 42; f()", main).start(Map.of()).run();
                throw new AssertionError("Captured a forward declaration in the importer");
            } catch (Fault fault) {
                equal("Name", fault.code());
            }
            for (var expected : Map.of("let x =", "Syntax", "|| { input: 42 }", "Section",
                    "import \"./main.santa\"", "Import").entrySet()) {
                Files.writeString(counter, expected.getKey());
                try {
                    Program.compile("if false { " + source + " }", main);
                    throw new AssertionError("Skipped static module validation");
                } catch (Fault fault) {
                    equal(expected.getValue(), fault.code());
                }
            }
        } finally {
            Files.deleteIfExists(helper);
            Files.deleteIfExists(counter);
            Files.delete(sub);
            Files.delete(dir);
        }
    }

    // Collisions make Sets of Sets and memo tables keyed by Sets quadratic.
    private static void hashes() {
        var subsets = (Values.Bag) Tests.result("0..12 |> fold(#[#[]], |acc, i| acc + map(|t| t + #[i], acc))");
        var distinct = new java.util.HashSet<Integer>();
        for (Object key : subsets) distinct.add(key.hashCode());
        if (distinct.size() < 4090) throw new AssertionError(distinct.size() + " hashes for 4096 Sets");
        var forward = Tests.result("#[1, [2, 3], #[4]]");
        var backward = Tests.result("let x = 4; #[] + #[#[x]] + #[[2] + [3]] + #[1]");
        equal(forward, backward);
        equal(forward.hashCode(), backward.hashCode());
    }

    private static void constants() throws Exception {
        check("[-1, -0.5, 0.0, [\"a\", nil], #[1, 2], #{[1]: #[3], \"b\": true}]",
                "[-1, -0.5, -0.0, [\"a\", nil], #[1, 2, 1], #{[1]: #[3], \"b\": false, \"b\": true}]");
        for (var entry : Map.of("1\n#{1:2, #{}: 3}", 9, "1\n#[1, 2, [#{}]]", 10).entrySet()) {
            String source = entry.getKey();
            try {
                roundTrip(source).start(Map.of()).run();
                throw new AssertionError("Accepted an unhashable constant");
            } catch (Fault error) {
                equal("Hash", error.code());
                equal(entry.getValue(), error.pos());
            }
        }
    }

    private static void brackets() throws Exception {
        check("[1, nil, #[1], #[], #[#[1], 2], 2, #[-1], -2]", """
            let x = 1
            [{x}, {}, #[x], #[], #[#[x], ..[2, 2],], -(#[] |> size) + 2, #[1
              -2], {1
              -2}]
            """);
        for (var entry : Map.of("{1, 2}", 2, "{..[1]}", 1, "# [1]", 0, "let #[x] = 1", 4).entrySet()) {
            try {
                Program.compile(entry.getKey());
                throw new AssertionError("Accepted " + entry.getKey());
            } catch (Fault error) {
                equal("Syntax", error.code());
                equal(entry.getValue(), error.pos());
            }
        }
    }

    private static void standard() throws Exception {
        long start = System.nanoTime();
        check("[99, [1, []], [1, 2], 20000, 20000]", """
            let step = uncons
            let uncons = |_| 99
            let walk = |n, xs| if let [_, tail] = step(xs) { walk(n + 1, tail) } else { n }
            [uncons([1]), step([1]), take(2, seq([1, 2])),
             walk(0, set(0..20000)), walk(0, dict(zip(0..20000, 0..)))]
            """);
        if (System.nanoTime() - start > 10_000_000_000L) throw new AssertionError("Slow uncons");
        check("[[\"é\"], [\"\"], [], [nil, \"b\"]]", """
            [regex_match("é|x", "🌱é"), regex_match("x*", "é"), regex_match("x", "é"),
             regex_match("(a)|(b)", "b")]
            """);
    }

    private static void diagnostics() throws Exception {
        Program program = roundTrip("let f = |x| 1 / x; f(0)");
        try {
            program.start(Map.of()).run();
            throw new AssertionError("Expected a division failure");
        } catch (Fault error) {
            equal("ZeroDivision", error.code());
            equal(14, error.pos());
            equal(List.of(new Fault.Frame("f", 14), new Fault.Frame("<top-level>", 19)), error.frames());
        }
    }

    public static void main(String[] args) throws Exception {
        branches();
        snapshots();
        hashes();
        constants();
        diagnostics();
        brackets();
        standard();
        imports();
        check("5000050000", "let f = |n,s| if n==0 {s} else { f(n-1,s+n) }; f(100000,0)");
        check("42", "let f = |x| { let f = id; f(x) }; f(42)");
        check("42", "let f = |f| f(42); f(id)");
        check("[6, 3]", "let f = |x| { let x = x + 1; [if true { let x = x * 2; x }, x] }; f(2)");
        check("[1, nil]", "let f = |[a,b]| [a,b]; f([1])");
        check("[3, 2, 1]", "3..=1 |> map(id) |> list");
        check("[0, 0, 6]", """
            let mut count = 0
            let stream = 1..=3 |> map(|x| { count = count + 1; nil })
            [count, sum(map(|_| 0, stream)), { list(stream); count }]
            """);
        check("false", "let f = id; let xs = 1..; map(f,xs) == map(f,xs)");
        check("true", """
            let a = |n| if n == 0 { true } else { n - 1 |> b(42, _) }
            let b = |_, n| { return if n == 0 { false } else { (id >> a)(n-1) } }
            a(100000)
            """);
        check("[3, [2, 3, 4], 4]", """
            let mut n = 0
            let xs = 1.. |> map(|i| { n = n + 1; i })
            match xs {
              [a,b] { false }
              [a,..tail] { [n,take(3,tail),n] }
            }
            """);
        check("[1, [2, 3], 4, 5]", """
            let #{key: [Integer(a),..mid,b], ..other} = #{"key":[1,2,3,4],"value":5}
            [a, mid, b, other["value"]]
            """);
        check("42", "match 2 { 1..=3 { 42 } _ { nil } }");
        check("[1, 2]", "let original=#[2,1]; let first=#[1,2]; list(first + original)");
        check("499500", "sum(0..1000)");
        check("1", "breakable(|| { break 1 })");
        check("2", "let f = || { let h=|| g(); let g=|| 2; h() }; let g=|| 3; f()");
    }
}
