package donner;

import java.math.BigInteger;
import java.util.ArrayList;
import java.util.BitSet;

import static donner.Values.*;

/**
 * Per-execution scratch state for a guarded, effect-free range loop.
 * The generated method never mutates a Santa value. A guard miss discards
 * all private pages and scalar writes and executes the original expression.
 */
final class PackedLoop {
    static final int WIDTH = 512;
    private static final long ABSENT = Long.MIN_VALUE;
    static final class Miss extends RuntimeException {
        Miss() { super(null, null, false, false); }
    }
    private static final Miss MISS = new Miss();
    private final Context context;
    private final long start, step;
    private final int count;
    private record Write(Scope.Cell cell, Object value) {}
    private final ArrayList<Write> writes = new ArrayList<>();

    PackedLoop(Context context, Range range) {
        this.context = context;
        requireStandard("each");
        start = range.start().longValueExact();
        long end = range.end().longValueExact();
        if (start == ABSENT || end == ABSENT) throw MISS;
        step = end < start ? -1 : 1;
        count = range.size().intValueExact();
    }

    long start() { return start; }
    long step() { return step; }
    int count() { return count; }

    void requireStandard(String name) {
        if (!Program.standard(name, context.resolve(name).read())) throw MISS;
    }
    private Scope.Cell resolve(String name, boolean writable) {
        Scope.Cell cell = context.resolve(name);
        if (writable && !cell.mutable) throw MISS;
        return cell;
    }
    long scalar(String name, boolean writable) {
        return word(resolve(name, writable).read());
    }
    Table table(String name, boolean writable) {
        if (!(resolve(name, writable).read() instanceof Vec v)) throw MISS;
        return new Table(v);
    }
    void store(String name, long x) {
        writes.add(new Write(resolve(name, true), box(x)));
    }
    void publish(String name, Table table) {
        if (!table.dirty.isEmpty()) {
            writes.add(new Write(resolve(name, true), Vec.commit(table.original, table.pages, table.dirty, 0, table.pages.length)));
        }
    }
    void commit() {
        Session session = Session.current();
        for (Write w : writes) session.write(w.cell, w.value);
    }

    static boolean fits(Object x) {
        return x == NIL || x instanceof BigInteger n && n.bitLength() <= 63 && n.longValue() != ABSENT;
    }
    static long word(Object x) {
        if (!fits(x)) throw MISS;
        return x == NIL ? ABSENT : ((BigInteger) x).longValue();
    }
    static Object box(long x) { return x == ABSENT ? NIL : BigInteger.valueOf(x); }
    static long widen(int x) { return x == Integer.MIN_VALUE ? ABSENT : x; }
    static boolean narrow(long x) {
        return x == ABSENT || (x > Integer.MIN_VALUE && x <= Integer.MAX_VALUE);
    }
    static int compact(long x) { return x == ABSENT ? Integer.MIN_VALUE : (int) x; }

    static long integer(long n) {
        if (n == ABSENT) throw MISS;
        return n;
    }
    static long add(long x, long y) { return integer(Math.addExact(integer(x), integer(y))); }
    static long sub(long x, long y) { return integer(Math.subtractExact(integer(x), integer(y))); }
    static long mul(long x, long y) { return integer(Math.multiplyExact(integer(x), integer(y))); }
    static long mod(long x, long y) { return Math.floorMod(integer(x), integer(y)); }
    static long div(long x, long y) { return Math.floorDiv(integer(x), integer(y)); }
    static long orElse(long x, long y) { return x == ABSENT ? y : x; }

    /** Lazily unpack only pages touched by this invocation. Each Table
     * owns its page arrays until they are transferred to the result Vec. */
    static final class Table {
        private final Vec original;
        private final Object[] pages;
        private final long[] scratch = new long[WIDTH];
        private final BitSet dirty = new BitSet();

        Table(Vec v) {
            original = v;
            pages = new Object[(int) ((v.size() + (long) WIDTH - 1) / WIDTH)];
        }

        private Object load(int p) {
            int base = p * WIDTH;
            int n = Math.min(WIDTH, original.size() - base);
            original.copyPage(base, scratch, 0, n);
            int[] small = new int[n];
            for (int i = 0; i < n; i++) {
                if (!narrow(scratch[i])) return pages[p] = java.util.Arrays.copyOf(scratch, n);
                small[i] = compact(scratch[i]);
            }
            return pages[p] = small;
        }

        long get(long index) {
            if (index < 0 || index >= original.size()) throw MISS;
            int p = (int) index / WIDTH, i = (int) index % WIDTH;
            Object page = pages[p];
            if (page == null) page = load(p);
            return page instanceof int[] small ? widen(small[i]) : ((long[]) page)[i];
        }

        void set(long index, long value) {
            if (index < 0 || index >= original.size()) throw MISS;
            int p = (int) index / WIDTH, i = (int) index % WIDTH;
            Object page = pages[p];
            if (page == null) page = load(p);
            dirty.set(p);
            if (page instanceof int[] small) {
                if (narrow(value)) {
                    small[i] = compact(value);
                    return;
                }
                long[] wide = new long[small.length];
                for (int j = 0; j < small.length; j++) wide[j] = widen(small[j]);
                page = pages[p] = wide;
            }
            ((long[]) page)[i] = value;
        }

        long follow(long index, int count) {
            for (int i = 0; i < count; i++) index = get(index);
            return index;
        }
    }
}
