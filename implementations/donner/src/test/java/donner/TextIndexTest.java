package donner;

import java.math.BigInteger;
import java.util.Map;
import static donner.Values.*;

/** Compare cached indexing to independent, uncached ICU cursor walks. */
final class TextIndexTest {
    private static void same(String text, TextIndex index, Object key) {
        Object expected = Values.get(text, key);
        Object actual = index.get(key);
        if (!expected.equals(actual))
            throw new AssertionError("Text index mismatch for " + key);
    }

    static void run() {
        var huge = BigInteger.ONE.shiftLeft(120);
        for (String text : new String[] {
                "abc".repeat(24), "x\r\ny".repeat(28),
                "é🌱e\u0301🇦🇷👨‍👩‍👦".repeat(8), "e" + "\u0301".repeat(60)
        }) {
            var index = new TextIndex(text);
            int n = units(text).size();
            if (index.count != n || graphemeCount(text) != n) throw new AssertionError("Bad size");
            BigInteger[] points = {huge.negate(), BigInteger.valueOf(-n - 1), BigInteger.valueOf(-n),
                    BigInteger.valueOf(-1), BigInteger.ZERO, BigInteger.ONE, BigInteger.valueOf(n), huge};
            for (BigInteger lo : points) {
                same(text, index, lo);
                same(text, index, new Range(lo, null, false));
                for (BigInteger hi : points) {
                    same(text, index, new Range(lo, hi, false));
                    same(text, index, new Range(lo, hi, true));
                }
            }
        }

        Session a = Program.compile("0").start(Map.of());
        String input = "xyz".repeat(30);
        if (a.index(input) != null || a.index(input) == null || a.fork().index(input) != null)
            throw new AssertionError("Index lifetime must be limited to repeated branch-local lookups");
        var large = "x".repeat((1 << 20) + 1);
        if (a.index(large) != null || a.index(large) != null)
            throw new AssertionError("Oversized input retained");
        if (!Tests.result("""
                let s = "a🌱é" * 120
                size(s) == 360 && s[-1] == "é" && s[0..=1] == "a🌱" &&
                  s[357..] == "a🌱é" && s[0..=-1] == s && s[-361] == nil
                """).equals(true)) throw new AssertionError("Repeated text reads");
    }
}
