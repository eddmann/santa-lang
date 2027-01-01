import donner.Program;
import donner.Values;
import java.lang.management.ManagementFactory;
import java.util.Arrays;
import java.util.Map;
import jdk.jfr.Recording;
import jdk.jfr.consumer.RecordingFile;
import java.time.Duration;
import java.nio.file.Path;
import java.util.HashMap;

/** A diagnostic for generated code, independent of puzzle inputs and CLI startup. */
public class Profile {
    record Work(String name, String source, String expected) {}
    static final Work[] cases = {
        new Work("pipeline", "1..=25000 |> map(_ * 2) |> sum", "625025000"),
        new Work("tuples", "1..=25000 |> map(|x| [x, x+1]) |> map(|[a,b]| a+b) |> sum", "625050000"),
        new Work("tail", "let go = |n,x| if n==0 { x } else { go(n-1,x+n) }; go(25000,0)", "312512500"),
        new Work("bindings", "1..=25000 |> fold(0, |s,x| { let a = x * 2; let b = a + 1; s + b })", "625050000")
    };

    static void exercise(Work w) {
        var counters = (com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();
        Program p = Program.compile(w.source);
        long id = Thread.currentThread().threadId();
        long[] cpu = new long[9], bytes = new long[9];
        for (int i = -4; i < cpu.length; i++) {
            long start = counters.getCurrentThreadCpuTime();
            long alloc = counters.getThreadAllocatedBytes(id);
            Object result = p.start(Map.of()).run();
            long used = counters.getThreadAllocatedBytes(id) - alloc;
            long elapsed = counters.getCurrentThreadCpuTime() - start;
            if (!Values.display(result).equals(w.expected)) throw new AssertionError(w.name + ": " + result);
            if (i >= 0) { cpu[i] = elapsed; bytes[i] = used; }
        }
        Arrays.sort(cpu);
        Arrays.sort(bytes);
        System.out.printf("%s  class_bytes=%d  median_ns=%d  allocated_bytes=%d%n",
            w.name, p.classBytes().length, cpu[4], bytes[4]);
    }

    public static void main(String[] args) throws Exception {
        if (args.length == 0) {
            for (var w : cases) exercise(w);
            return;
        }
        Path path = Path.of(args[0]);
        try (Recording rec = new Recording()) {
            rec.enable("jdk.ExecutionSample").withPeriod(Duration.ofMillis(5)).withStackTrace();
            rec.enable("jdk.ObjectAllocationSample").withStackTrace();
            rec.start();
            for (var w : cases) exercise(w);
            rec.stop();
            rec.dump(path);
        }
        var samples = new HashMap<String,Long>();
        try (var file = new RecordingFile(path)) {
            while (file.hasMoreEvents()) {
                var event = file.readEvent();
                var trace = event.getStackTrace();
                if (trace == null) continue;
                boolean alloc = event.getEventType().getName().equals("jdk.ObjectAllocationSample");
                String site = null;
                boolean compiled = false;
                for (var frame : trace.getFrames()) {
                    var m = frame.getMethod();
                    String type = m.getType().getName();
                    if (type.startsWith("donner.Compiled")) compiled = true;
                    if (site == null && type.startsWith("donner."))
                        site = type.split("/")[0] + "." + m.getName();
                }
                if (site != null) {
                    String key = (alloc ? "bytes " : "ticks ") + site;
                    samples.merge(key, alloc ? event.getLong("weight") : 1L, Long::sum);
                    if (compiled && !alloc) samples.merge("ticks [generated caller]", 1L, Long::sum);
                }
            }
        }
        samples.entrySet().stream().sorted(Map.Entry.<String,Long>comparingByValue().reversed())
            .forEach(e -> System.out.println(e.getKey()+" "+e.getValue()));
    }
}
