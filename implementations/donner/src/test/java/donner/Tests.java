package donner;

import java.util.Arrays;
import java.util.Map;
import java.io.*;
import java.lang.classfile.ClassFile;

public class Tests {
    static void check(boolean b) { if (!b) throw new AssertionError(); }
    static Object result(String source) { return Program.compile(source).start(Map.of()).run(); }
    public static void main(String[] args) throws Exception {
        CompilerTest.main(args);
        PackedLoopTest.main(args);
        CollectionTest.main(args);
        SegmentTest.main(args);
        TextIndexTest.run();
        HostTest.main(args);
        PersistentTest.main(args);
        var program = Program.compile("let mut x = 0; x = x + 1; x");
        check(!ClassFile.of().parse(program.classFiles().getFirst()).methods().isEmpty());
        check(program.start(Map.of()).run().equals(program.start(Map.of()).run()));
        var bytes = new ByteArrayOutputStream();
        program.writeTo(bytes);
        var copy = Program.readFrom(new ByteArrayInputStream(bytes.toByteArray()));
        check(Arrays.equals(program.classFiles().getFirst(),copy.classFiles().getFirst()));
        check(Values.display(copy.start(Map.of()).run()).equals("1"));
        check(Values.display(result("9223372036854775807 + 1")).equals("9223372036854775808"));
        check(result("let even = |n| if n == 0 { true } else { odd(n-1) }; " +
            "let odd = |n| if n == 0 { false } else { even(n-1) }; even(100000)").equals(true));
        check(Values.display(result("1.. |> map(_ * 2) |> take(3) |> list")).equals("[2, 4, 6]"));
        check(Values.display(result("let inc = |Integer(n)| n + 1; inc(2)")).equals("3"));
        try {
            result("let inc = |Integer(n)| n + 1; inc(false)");
            throw new AssertionError();
        } catch (Fault f) {
            check("Type".equals(f.code()) && !f.frames().isEmpty());
        }
        System.out.println("Donner JVM execution, module round-trip and runtime tests passed");
    }
}
