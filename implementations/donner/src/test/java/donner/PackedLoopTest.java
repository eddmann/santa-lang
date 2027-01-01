package donner;

import static donner.Values.*;
import java.io.*;
import java.lang.classfile.ClassFile;
import java.lang.classfile.Instruction;
import java.lang.classfile.Opcode;
import java.math.BigInteger;
import java.util.Map;

/** Differential checks of generated loops across representation and scope changes. */
final class PackedLoopTest {
    private static void expect(String answer, String code) throws Exception {
        var bytes = new ByteArrayOutputStream();
        Program.compile(code).writeTo(bytes);
        Program p = Program.readFrom(new ByteArrayInputStream(bytes.toByteArray()));
        for (int run = 0; run < 2; run++) {
            String actual = display(p.start(Map.of()).run());
            if (!answer.equals(actual)) throw new AssertionError("Expected " + answer + " got " + actual);
        }
    }

    private static void representation() {
        String script = """
            let previous = [nil] * 4097
            let mut xs = previous
            0..1024 |> each |i| { xs = assoc(i, i * 2, xs) }
            xs = assoc(2048, "hello", xs)
            [previous[12], xs[12], xs[512], xs[2048], xs[-1], xs[511..514]]
            """;
        var model = ClassFile.of().parse(Program.compile(script).classFiles().getFirst());
        boolean backEdge = model.methods().stream().anyMatch(method ->
            method.code().orElseThrow().elementStream().anyMatch(element ->
                element instanceof Instruction x && x.opcode() == Opcode.IINC));
        if (!backEdge) throw new AssertionError("Missing primitive loop");
        String actual = display(Tests.result(script));
        if (!actual.equals("[nil, 24, 1024, \"hello\", nil, [1022, 1024, 1026]]"))
            throw new AssertionError(actual);

        Vec packed = (Vec) Tests.result("list(1024..=1)");
        Vec plain = new Vec();
        for (int i = 1024; i > 0; i--) plain = plain.add(BigInteger.valueOf(i));
        checkHash(packed);
        checkHash(plain);
        Vec joined = (Vec) binary("+", plain.slice(0, 73), packed.slice(73, 1024));
        checkHash(joined);
        if (!packed.equals(joined) || packed.hashCode() != joined.hashCode()
                || !new Dict().put(plain, "found").get(joined).equals("found"))
            throw new AssertionError("Cached hash depends on the tree shape");
        Vec invalid = plain.add(Vec.of(new Dict()));
        invalid.hashCode();
        try {
            checkHash(invalid);
            throw new AssertionError("Unchecked Java hash accepted as a Santa key");
        } catch (Fault f) {
            if (!"Hash".equals(f.code())) throw f;
        }
        Vec zero = Vec.of(BigInteger.valueOf(-31));
        checkHash(zero);
        if (zero.hashCode() != 0 || !new Dict().put(zero, NIL).contains(zero))
            throw new AssertionError("Zero hash lost");
        if (!packed.equals(plain) || packed.hashCode() != plain.hashCode())
            throw new AssertionError("Packed value lost structural identity");
    }

    public static void main(String[] args) throws Exception {
        representation();
        expect("[0, 501, 515, 513, 514]", """
            let original = [0] * 4097
            let mut table = original
            let mut old = 0
            0..1024 |> each |i| {
              table = assoc(i, i + 1, table)
              table = assoc(i, table[i] + 2, table)
              old = table[i]
            }
            [original[1], table[498], table[512], table[510], table[511]]
            """);
        expect("[nil, -2147483648, 4294967296, nil]", """
            let mut xs = [nil] * 4096
            0..=100 |> each |i| {
              xs = assoc(i + 1, 0 - 2147483648, xs)
              xs = assoc(i + 200, 4294967296, xs)
            }
            [xs[0], xs[1], xs[200], xs[-1]]
            """);
        expect("[100, 9223372036854775850]", """
            let mut total = 9223372036854775750
            let mut steps = 0
            0..100 |> each |_| { steps = steps + 1; total = total + 1 }
            [steps, total]
            """);
        expect("[110, 109, 110]", """
            let mut xs = [0] * 65
            let mut calls = 0
            0..110 |> each |i| { calls = calls + 1; xs = assoc(i, i, xs) }
            [size(xs), xs[-1], calls]
            """);
        expect("9", """
            let mut x = 0
            let each = |f, xs| f(9)
            1..100 |> each |i| { x = x + i }
            x
            """);
        expect("[0, 100]", """
            let mut count = 0
            let assoc = |i, x, xs| { count = count + 1; xs }
            let mut xs = [0] * 128
            0..100 |> each |i| { xs = assoc(i, i, xs) }
            [xs[41], count]
            """);
        expect("5050", "let mut x = 0; 100..=1 |> each |i| { x = x + i }; x");
        expect("101", """
            let xs = list(1..=512)
            let mut x = 0
            0..101 |> each |_| { x = iterate(|j| xs[j], x) |> get(1) }
            x
            """);
        expect("[2, 1, 3]", """
            let f = |n,a,b| if n == 0 { [a,b,3] } else { f(n-1,b,a) }
            f(999,1,2)
            """);
        expect("[1, 2, 3]", """
            let callbacks = [1,2,3] |> map(|x| || x)
            callbacks |> map(|f| f())
            """);
        expect("[2, 4, 6]", "[1,2,3] |> map(|x| id(x * 2))");
        System.out.println("Primitive loops, fallback, page ownership and callback lifetimes passed");
    }
}
