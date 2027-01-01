package donner;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.URI;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.Comparator;
import static java.nio.charset.StandardCharsets.UTF_8;

/** Diagnostics of the CLI and the HTTP client's own rules. */
final class HostTest {
    private static void equal(Object expected, Object actual) {
        if (!expected.equals(actual)) throw new AssertionError("Expected " + expected + ", got " + actual);
    }

    /** Code, location and frames without the wording. */
    private static String fail(Path cwd, String format, String... source) {
        var out = new ByteArrayOutputStream();
        var stream = new PrintStream(out, true, UTF_8);
        String[] args = {"-o", format, source.length == 2 ? source[0] : "--", source[source.length - 1]};
        int status = Main.invoke(args, new ByteArrayInputStream(new byte[0]), stream, stream, cwd, false, Read::request);
        equal(2, status);
        return out.toString(UTF_8).strip().replaceAll("\"message\":\"(\\\\.|[^\"\\\\])*\",", "")
                .replaceAll("\"(code|line|column|location|stack|function|file)\":", "").replace(",\"type\":\"error\"", "");
    }

    private static String eval(String source) { return fail(Path.of("").toAbsolutePath(), "json", "-e", source); }

    private static void syntax() {
        // A complete subject ends at a line break, also inside a trailing lambda.
        for (String source : new String[] {"if 1\n== 1 {2}", "if 1\n&& 1 {2}", "match id\n|x| x {_ {1}}",
                "if let x = 1\n+ 1 {2}"})
            equal("{\"Syntax\",{2,1},[]}", eval(source));
        equal("{\"Syntax\",{2,1},[]}", eval("(|| { if 1\n&& 1 {2} })()"));
        equal("{\"Syntax\",{1,14},[]}", eval("map |x| if x |> _ > 1 {2} else {3}"));
        equal("{\"Syntax\",{1,17},[]}", eval("map |x| match x |> f { _ {2} }"));
        equal("{\"Syntax\",{1,3},[]}", eval("\"a\\"));
        for (String source : new String[] {"if true\n|> id\n{ 2 } else { 3 }", "if true\n{ 2 }", "if (1\n== 1) { 2 }",
                "if 1 ==\n1 { 2 }", "[1] |> map(|x| if x |> _ == 1 { 2 }) |> sum",
                "[1] |> map |x| match x { y if y |> _ == 1 { 2 } } |> sum", "if 1.. || true { 2 }",
                "match 1 { x if x == 1\n&& true { 2 } }", "[if true\n&& true { 2 }][0]", "(if let x = 1\n+ 1 { x })"})
            equal("2", Values.display(Tests.result(source)));
    }

    private static void sections() {
        for (var test : new Object[][] {
                {"part_one: 1; test: { input: 1; input: 2 }", 14}, {"part_one: 1; test: { foo: 1 }", 14},
                {"part_one: 1; test: { part_two: 1; part_two: 2 }", 22}, {"test: {}; part_one: 1; part_one: 2", 1},
                {"test: { part_one: 1; foo: 2 }; part_one: 1; bad: 3", 22}, {"let f = || { part_one: 1 }; bad: 1", 14},
                {"test: { part_one: 1; part_one: 2 }", 9}, {"part_one: 1; test: { part_one: { part_one: 1 } }", 34},
                {"part_one: { let f = || { @slow test: 1 }; 1 }", 26}, {"part_one: 1; @slow test: {}", 14},
                {"test: { let y = 1; { part_one: 1 } }", 1}, {"part_one: 1; test: { if true { part_one: 1 } }", 14},
                {"part_one: 1; test: { @slow part_one: 1 }", 22}, {"import \"./absent.santa\"; bad: 1", 26}})
            equal("{\"Section\",{1," + test[1] + "},[]}", eval((String) test[0]));
    }

    private static void files(Path dir) throws IOException {
        Files.createDirectories(dir.resolve("lib/deep"));
        Files.createDirectories(dir.resolve("app"));
        Path main = dir.resolve("app/main.santa"), lib = dir.resolve("lib/a.santa"), deep = dir.resolve("lib/deep/b.santa");
        String[] entry = {"app/main.santa"};

        Files.writeString(main, "let f = |x| 1 + import \"../lib/a.santa\"\nf(1)");
        Files.writeString(lib, "\n  1/0");
        equal("{\"ZeroDivision\",{2,4,\"../lib/a.santa\"},[{2,4,\"../lib/a.santa\",\"f\"},{2,1,\"<top-level>\"}]}",
                fail(dir, "json", entry));
        equal("ZeroDivision error in ../lib/a.santa, line 2, column 4\n\n  2 |   1/0\n         ^\nCannot divide by zero.\n"
                + "  in f, ../lib/a.santa, line 2, column 4\n  in <top-level>, line 2, column 1",
                fail(dir, "text", entry));
        // The module's own calls add frames. Its top level lends its position to the importer.
        Files.writeString(lib, "let g = |x| 1/x\ng(0)");
        equal("{\"ZeroDivision\",{1,14,\"../lib/a.santa\"},[{1,14,\"../lib/a.santa\",\"g\"},"
                + "{2,1,\"../lib/a.santa\",\"f\"},{2,1,\"<top-level>\"}]}", fail(dir, "json", entry));
        Files.writeString(lib, "import \"./deep/b.santa\"");
        Files.writeString(deep, "let f = |x| x / 0\n[f(1)]");
        Files.writeString(main, "let g = || import \"../lib/a.santa\"\nlet h = || { g(); 1 }\nh()");
        equal("{\"ZeroDivision\",{1,15,\"../lib/deep/b.santa\"},[{1,15,\"../lib/deep/b.santa\",\"f\"},"
                + "{2,2,\"../lib/deep/b.santa\",\"g\"},{2,14,\"h\"},{3,1,\"<top-level>\"}]}", fail(dir, "json", entry));
        for (var broken : new String[][] {{"let x =", "Syntax", "1,8"}, {"1; input: 2", "Section", "1,4"},
                {"import \"./none.santa\"", "Import", "1,1"}}) {
            Files.writeString(lib, "import \"./deep/b.santa\"");
            Files.writeString(deep, broken[0]);
            equal("{\"" + broken[1] + "\",{" + broken[2] + ",\"../lib/deep/b.santa\"},[]}", fail(dir, "json", entry));
        }
        // Finish checking the entry before opening its imports.
        Files.writeString(main, "import \"./absent.santa\"\npart_one: 1; part_one: 2");
        equal("{\"Section\",{2,14},[]}", fail(dir, "json", entry));
    }

    private static void limits() {
        String deep = eval("let f = |n| 1 + f(n + 1); f(0)");
        if (!deep.startsWith("{\"Resource\",{1,17},[{1,17,\"f\"},{1,17,\"f\"},")
                || !deep.endsWith(",{1,27,\"<top-level>\"}]}") || deep.length() > 100_000)
            throw new AssertionError(deep.substring(0, 60));
        // Building, comparing, hashing and displaying a deep value all recurse.
        String nest = "let f = || fold(nil, |t, x| [x, t], 0..1000000); ";
        for (String use : new String[] {"f() == f()", "\"\" + f()", "#[f()]", "f()"})
            equal("{\"Resource\",", eval(nest + use).substring(0, 12));
        equal("{\"Resource\",{1,43},[{1,43,\"<top-level>\"}]}", eval("let x = bit_shift_left(1, 2147483640); (x * 1024) |> size"));
        equal("{\"Resource\",{2,9},[]}", eval("1\nlet f = " + "[".repeat(200_000)).replaceAll("\\{2,\\d+\\}", "{2,9}"));
    }

    private static void patterns() {
        // Each later pull still belongs to the bracket.
        String xs = "let xs = 1.. |> map(|q| if q == 3 { 1/0 } else { q })\n";
        String pull = "{\"ZeroDivision\",{1,38},[{1,38,\"<lambda>\"},{2,%d,\"<top-level>\"}]}";
        equal(pull.formatted(5), eval(xs + "let [a, b, c] = xs"));
        equal(pull.formatted(5), eval(xs + "let [a, ..r, c] = xs"));
        equal(pull.formatted(12), eval(xs + "match xs { [a, b] { 1 } }"));
    }

    // Native code and the Santa definitions must blame the same call and argument.
    private static void messages() {
        for (String[] test : new String[][] {
                {"let xs = map(lines, 1..); xs[0]", "`map` got a value of the wrong type."},
                {"[1] |> map(lines)", "`map` got a value of the wrong type."},
                {"[1] |> map(|x| lines(x))", "`lines` needs a String, but got an Integer."},
                {"first(5)", "`first` needs a sequence, but got an Integer."},
                {"let all = list(_); all(nil)", "`list` needs a collection or sequence, but got nil."},
                {"breakable(1)", "`breakable` needs a function, but got an Integer."},
                {"map(require(false), [\"Domain\"])", "`map` got a value out of range."},
                {"iterate(_ + nil, 1) |> take(2)", "Cannot use `+` on an Integer and nil."},
                {"let m = memoize(|x| x); m(1, 2)", "`m` takes 1 argument, but got 2."},
                {"read(1)", "`read` needs a String, but got an Integer."}, {"putz(1)", "Unknown name `putz`. Did you mean `puts`?"},
                {"let UnboundedRange(r) = 1..2", "Expected an open range, but got a bounded range."},
                {"@fast bad: 1", "`bad` cannot go here."}, {"let \"a\nb\" = 1", "Did not expect `\"a` here."},
                {"@slow test: { part_one: 1 }; part_one: slw", "Unknown name `slw`."}}) {
            var lines = text(test[0]).lines().toList();
            equal(test[1], lines.get(lines.indexOf("") + 3));
        }
        String wide = "[" + "1, ".repeat(60) + "nil + 1" + ", 1".repeat(60) + "]";
        equal("  1 | ..." + wide.substring(135, 235) + "...\n" + " ".repeat(59) + "^", text(wide).lines().skip(2).limit(2)
                .collect(java.util.stream.Collectors.joining("\n")));
    }

    private static String text(String source) {
        var err = new ByteArrayOutputStream();
        equal(2, Main.invoke(new String[] {"-e", source}, null, null, new PrintStream(err, true, UTF_8),
                Path.of("").toAbsolutePath(), false, Read::request));
        return err.toString(UTF_8);
    }

    private static void redirects() {
        for (var test : new String[][] {{"../../../ok", "http://h/ok"}, {"../../..", "http://h/"}, {"?q=1", "http://h/a/b?q=1"},
                {"c/./d/../e", "http://h/a/c/e"}, {"/x//y/../z?w", "http://h/x//z?w"}, {"//k:8", "http://k:8"},
                {"https://k/../a", "https://k/a"}, {".", "http://h/a/"}, {"#f", "http://h/a/b?old"}})
            equal(test[1], Read.resolve(URI.create("http://h/a/b?old"), URI.create(test[0])).toString());
        equal("http://h/x", Read.resolve(URI.create("http://h"), URI.create("x")).toString());
        equal("mailto:x", Read.resolve(URI.create("http://h"), URI.create("mailto:x")).toString());
    }

    private static void deadline() throws Exception {
        try (var server = new ServerSocket(0, 1, InetAddress.getLoopbackAddress())) {
            var slow = Thread.startVirtualThread(() -> {
                try (var client = server.accept()) {
                    client.getOutputStream().write("HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc".getBytes(UTF_8));
                    client.getInputStream().transferTo(PrintStream.nullOutputStream()); // until the client gives up
                } catch (IOException closed) { }
            });
            try {
                Read.request(URI.create("http://127.0.0.1:" + server.getLocalPort()), null, Duration.ofMillis(500));
                throw new AssertionError("Read a body that never ends");
            } catch (IOException expected) { }
            slow.join(Duration.ofSeconds(20));
            if (slow.isAlive()) throw new AssertionError("The connection outlives its deadline");
        }
    }

    public static void main(String[] args) throws Exception {
        syntax();
        sections();
        limits();
        patterns();
        messages();
        redirects();
        deadline();
        var dir = Files.createTempDirectory("donner host ").toRealPath();
        try {
            files(dir);
        } finally {
            try (var paths = Files.walk(dir)) {
                for (var path : paths.sorted(Comparator.reverseOrder()).toList()) Files.delete(path);
            }
        }
        System.out.println("Diagnostics, resource limits and HTTP rules passed");
    }
}
