package donner;

import donner.Values.*;
import java.lang.management.ManagementFactory;
import java.math.BigInteger;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Random;

/** Sets and Dictionaries that share storage after additions and removals. */
final class CollectionTest {
    private static void check(boolean ok) { if (!ok) throw new AssertionError(); }

    private record Version(Dict actual, LinkedHashMap<Object, Object> model) {}

    private static void agree(Version v) {
        check(v.actual.size() == v.model.size());
        var rows = v.actual.iterator();
        Dict copy = new Dict();
        for (var entry : v.model.entrySet()) {
            check(rows.next().equals(Vec.of(entry.getKey(), entry.getValue())));
            check(v.actual.get(entry.getKey()).equals(entry.getValue()));
            copy = copy.put(entry.getKey(), entry.getValue());
        }
        check(!rows.hasNext() && copy.equals(v.actual) && v.actual.equals(copy) && copy.hashCode() == v.actual.hashCode());
    }

    // Every edit starts from any earlier version, which must not change.
    private static void versions(int keys, int seed) {
        var random = new Random(seed);
        var versions = new ArrayList<Version>(List.of(new Version(new Dict(), new LinkedHashMap<>())));
        for (int step = 0; step < 4000; step++) {
            var from = versions.get(random.nextInt(4) == 0 ? random.nextInt(versions.size()) : versions.size() - 1);
            Dict actual = from.actual;
            var model = new LinkedHashMap<>(from.model);
            // Runs of one kind of edit reach every size and both kinds of rehashing.
            int kind = (step / 200 + random.nextInt(8) / 7) % 3;
            Object key = BigInteger.valueOf(random.nextInt(keys));
            if (kind == 0) {
                actual = actual.put(key, BigInteger.valueOf(step));
                model.put(key, BigInteger.valueOf(step));
            } else if (kind == 1 || model.isEmpty()) {
                actual = actual.remove(key);
                check(actual != from.actual || !model.containsKey(key));
                model.remove(key);
            } else {
                actual = (Dict) ((Vec) Values.uncons(actual)).get(1);
                model.pollFirstEntry();
            }
            versions.add(new Version(actual, model));
            if (versions.size() > 50) versions.remove(random.nextInt(versions.size()));
            if (step % 7 == 0) agree(versions.getLast());
        }
        versions.forEach(CollectionTest::agree);
    }

    // The cost must not depend on the size of the collection.
    private static void small(String name, Object f, Object... args) {
        var thread = (com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();
        long before = thread.getCurrentThreadAllocatedBytes();
        for (int i = 0; i < 20; i++) Fn.apply(f, args, 0);
        long bytes = (thread.getCurrentThreadAllocatedBytes() - before) / 20;
        if (bytes > 20_000) throw new AssertionError(name + " allocates " + bytes + " bytes");
    }

    public static void main(String[] args) {
        for (int seed = 0; seed < 6; seed++) versions(seed % 2 == 0 ? 40 : 2000, seed);
        // Few or many items stay.
        check(Tests.result("""
            let s = set(0..100); let d = dict(map(|x| [x, -x], s))
            [0, 3, 50, 90, 100] |> all?(|k| list(filter(|x| x >= k, s)) == list(k..100)
                && list(filter(|x| x > -k, d)) == map(|x| [x, -x], list(0..k)))
            """).equals(true));
        Object set = Tests.result("set(0..50000)"), dict = Tests.result("0..50000 |> map(|i| [\"k\" + i, i]) |> dict");
        small("-", Tests.result("|s| s - #[7, 40000, -1]"), set);
        small("Rest", Tests.result("|d| { let #{k9, ..rest} = d; rest }"), dict);
        small("uncons", Tests.result("|s| uncons(s)"), set);
        // Two items remain, with a long gap between them until the first uncons.
        Object gap = Tests.result("0..4999 |> fold(set(0..10000) - set(5000..9999), |s, _| rest(s))");
        check(Values.display(gap).equals("#[4999, 9999]"));
        long start = ManagementFactory.getThreadMXBean().getCurrentThreadCpuTime();
        for (int i = 0; i < 100_000; i++) for (Object _ : Values.items(gap)) {}
        check(ManagementFactory.getThreadMXBean().getCurrentThreadCpuTime() - start < 1_000_000_000);
        // One item leaves and comes back.
        start = ManagementFactory.getThreadMXBean().getCurrentThreadCpuTime();
        check(Tests.result("0..20000 |> fold(set(0..20000), |s, _| (s - #[5]) + #[5]) |> last").equals(BigInteger.valueOf(5)));
        check(ManagementFactory.getThreadMXBean().getCurrentThreadCpuTime() - start < 1_000_000_000);
        System.out.println("Set and Dictionary versions and the cost of removal passed");
    }
}
