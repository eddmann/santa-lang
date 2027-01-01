package donner;

import java.math.BigInteger;
import java.util.ArrayList;
import java.util.BitSet;
import java.util.HashMap;
import java.util.Iterator;
import java.util.Map;
import java.util.StringJoiner;

import static donner.Values.*;
import static java.math.BigInteger.*;

/** Optional specializations of standard.santa. All callback invocations go
 * through normal function application, with the original library call site. */
final class Fast {
    private Fast() {}

    static Map<String, Fn> operations() {
        Map<String, Fn> ops = new HashMap<>();
        ops.put("uncons", Fn.of(1, 1, a -> uncons(a[0])));
        ops.put("size", Fn.of(1, 1, a -> size(a[0])));
        ops.put("list", Fn.of(1, 1, a -> Vec.collect(a[0])));
        ops.put("set", Fn.of(1, 1, a -> into(new Bag(), a[0])));
        ops.put("dict", Fn.of(1, 1, a -> into(new Dict(), a[0])));
        ops.put("into", Fn.of(2, 2, a -> into(a[0], a[1])));
        ops.put("push", Fn.of(2, 2, a -> push(a[0], a[1])));
        ops.put("assoc", Fn.of(3, 3, a -> assoc(a[0], a[1], a[2])));
        ops.put("update", Fn.service(3, 3, (site, a) -> update(a[0], Fn.require(a[1]), a[2], site)));
        ops.put("includes?", Fn.of(2, 2, a -> includes(a[0], a[1])));
        ops.put("excludes?", Fn.of(2, 2, a -> !includes(a[0], a[1])));

        for (String op : new String[]{"map", "filter", "filter_map", "transform"}) {
            ops.put(op, Fn.service(2, 2, (site, a) -> transform(op, Fn.require(a[0]), a[1], site)));
        }
        for (String op : new String[]{"find", "find_map", "any?", "all?", "count"}) {
            ops.put(op, Fn.service(2, 2, (site, a) -> search(op, Fn.require(a[0]), a[1], site)));
        }
        ops.put("fold", Fn.service(3, 3, (site, a) -> fold(a[0], Fn.require(a[1]), a[2], site)));
        ops.put("reduce", Fn.service(2, 2, (site, a) -> fold(null, Fn.require(a[0]), a[1], site)));
        ops.put("each", Fn.service(2, 2, (site, a) -> each(Fn.require(a[0]), a[1], site)));
        ops.put("sum", Fn.of(1, 1, a -> sum(a[0])));
        ops.put("sort", Fn.service(2, 2, (site, a) -> sort(Fn.require(a[0]), sequence(a[1]), site)));
        ops.put("skip", Fn.of(2, 2, a -> skip(integer(a[0]), sequence(a[1]))));
        ops.put("rest", Fn.of(1, 1, a -> skip(ONE, sequence(a[0]))));
        ops.put("take", Fn.of(2, 2, a -> take(integer(a[0]), sequence(a[1]))));
        ops.put("by", Fn.of(2, 2, a -> by(integer(a[0]), sequence(a[1]))));
        ops.put("limit", Fn.of(2, 2, a -> limit(integer(a[0]), a[1])));
        ops.put("range", Fn.of(3, 3, a -> range(integer(a[0]), integer(a[1]), integer(a[2]))));

        ops.put("bit_and", Fn.of(2, 2, a -> integer(a[0]).and(integer(a[1]))));
        ops.put("bit_or", Fn.of(2, 2, a -> integer(a[0]).or(integer(a[1]))));
        ops.put("bit_xor", Fn.of(2, 2, a -> integer(a[0]).xor(integer(a[1]))));
        ops.put("bit_not", Fn.of(1, 1, a -> integer(a[0]).not()));
        ops.put("bit_shift_left", Fn.of(2, 2, a -> shift(integer(a[0]), integer(a[1]), true)));
        ops.put("bit_shift_right", Fn.of(2, 2, a -> shift(integer(a[0]), integer(a[1]), false)));
        ops.put("join", Fn.of(2, 2, a -> join(string(a[0]), sequence(a[1]))));
        ops.put("replace", Fn.of(3, 3, a -> replace(string(a[0]), string(a[1]), string(a[2]))));
        ops.put("lines", Fn.of(1, 1, a -> lines(string(a[0]))));
        ops.put("min", Fn.of(1, Integer.MAX_VALUE, a -> extremum(a, false)));
        ops.put("max", Fn.of(1, Integer.MAX_VALUE, a -> extremum(a, true)));
        ops.put("first", Fn.of(1, 1, a -> position(sequence(a[0]), ZERO)));
        ops.put("second", Fn.of(1, 1, a -> position(sequence(a[0]), ONE)));
        ops.put("last", Fn.of(1, 1, a -> position(sequence(a[0]), ONE.negate())));
        ops.put("keys", Fn.of(1, 1, a -> column(a[0], 0)));
        ops.put("values", Fn.of(1, 1, a -> a[0] instanceof Dict ? column(a[0], 1) : sequence(a[0])));
        ops.put("flat_map", Fn.service(2, 2, (site, a) -> flatMap(Fn.require(a[0]), a[1], site)));
        ops.put("scan", Fn.service(3, 3, (site, a) -> scan(a[0], Fn.require(a[1]), a[2], site)));
        ops.put("reverse", Fn.of(1, 1, a -> reverse(sequence(a[0]))));
        ops.put("rotate", Fn.of(2, 2, a -> rotate(integer(a[0]), sequence(a[1]))));
        ops.put("chunk", Fn.of(2, 2, a -> chunk(integer(a[0]), sequence(a[1]))));
        ops.put("zip", Fn.of(1, Integer.MAX_VALUE, Fast::zip));
        ops.put("iterate", Fn.service(2, 2, (site, a) -> iterate(Fn.require(a[0]), a[1], site, true)));
        ops.put("repeat", Fn.of(1, 1, a -> repeat(a[0])));
        ops.put("cycle", Fn.of(1, 1, a -> cycle(Vec.from(items(sequence(a[0]))), 0)));
        ops.put("combinations", Fn.of(2, 2, a -> combinations(integer(a[0]), sequence(a[1]))));
        ops.put("vec_add", Fn.of(2, 2, a -> vecAdd(positional(a[0]), positional(a[1]))));
        ops.put("ints", Fn.of(1, 1, a -> ints(string(a[0]))));
        return Map.copyOf(ops);
    }

    private static String string(Object x) {
        if (x instanceof String s) return s;
        throw new Fault("Type");
    }

    private static BigInteger integer(Object x) {
        if (x instanceof BigInteger i) return i;
        throw new Fault("Type");
    }

    private static Object sequence(Object xs) {
        if (xs instanceof Vec || xs instanceof Bag || xs instanceof String ||
                xs instanceof Range || xs instanceof Lazy) return xs;
        throw new Fault("Type");
    }

    private static BigInteger shift(BigInteger a, BigInteger count, boolean left) {
        if (count.signum() < 0) throw new Fault("Domain");
        if (a.signum() == 0) return ZERO;
        if (!left) {
            if (count.compareTo(valueOf(a.bitLength())) >= 0) return a.signum() < 0 ? ONE.negate() : ZERO;
            return a.shiftRight(count.intValue());
        }
        if (count.compareTo(valueOf(Integer.MAX_VALUE - a.abs().bitLength())) > 0) throw new Fault("Resource");
        return a.shiftLeft(count.intValue());
    }

    private static BigInteger size(Object xs) {
        if (xs instanceof Vec v) return valueOf(v.size());
        if (xs instanceof Bag s) return valueOf(s.size());
        if (xs instanceof String s) return valueOf(graphemeCount(s));
        if (xs instanceof Dict d) return valueOf(d.size());
        if (xs instanceof Range r && r.end() != null) return r.size();
        BigInteger n = ZERO;
        for (Object _ : items(xs)) n = n.add(ONE);
        return n;
    }

    private static Object push(Object x, Object target) {
        if (target instanceof Vec v) return v.add(x);
        if (target instanceof Bag s) return s.add(x);
        if (target instanceof String t) return t + text(x);
        if (target instanceof Dict d) {
            if (!(x instanceof Vec pair) || pair.size() != 2) throw new Fault("Pattern");
            return d.put(pair.get(0), pair.get(1));
        }
        throw new Fault("Type");
    }

    private static Object into(Object target, Object xs) {
        if (target instanceof String t) {
            StringBuilder out = new StringBuilder(t);
            for (Object item : items(xs)) out.append(text(item));
            return out.toString();
        }
        if (!(target instanceof Vec || target instanceof Bag || target instanceof Dict)) throw new Fault("Type");
        for (Object item : items(xs)) target = push(item, target);
        return target;
    }

    private static Object assoc(Object key, Object x, Object xs) {
        if (xs instanceof Dict d) return d.put(key, x);
        if (xs instanceof Vec v) return v.assoc(integer(key), x);
        throw new Fault("Type");
    }

    private static Object update(Object key, Fn f, Object xs, long site) {
        if (xs instanceof Vec v) {
            if (integer(key).compareTo(valueOf(-v.size())) < 0) throw new Fault("Domain");
        } else if (!(xs instanceof Dict)) throw new Fault("Type");
        Object result = Fn.apply(f, new Object[]{get(xs, key)}, site);
        return assoc(key, result, xs);
    }

    private static boolean includes(Object xs, Object x) {
        if (xs instanceof Dict d) return d.contains(x);
        if (xs instanceof Bag s) return s.contains(x);
        if (xs instanceof String text) return text.contains(string(x));
        if (xs instanceof Range r) {
            if (!(x instanceof BigInteger n)) return false;
            if (r.end() == null) return n.compareTo(r.start()) >= 0;
            int sign = r.end().compareTo(r.start()) < 0 ? -1 : 1;
            return n.compareTo(r.start()) * sign >= 0 && n.compareTo(r.end()) * sign <= (r.inclusive() ? 0 : -1);
        }
        for (Object item : items(xs)) if (item.equals(x)) return true;
        return false;
    }

    // Java null marks a skipped item. Santa nil is always an ordinary value.
    private static Object transformed(String op, Object x, Object y, long site) {
        return switch (op) {
            case "map" -> y;
            case "filter" -> truth(y) ? x : null;
            case "filter_map" -> y == NIL ? null : y;
            default -> {
                if (y == NIL) yield null;
                if (!(y instanceof Vec v) || v.size() != 1) throw new Fault("Pattern", site);
                yield v.get(0);
            }
        };
    }

    // A transform has identity like every other lazy sequence. Each traversal
    // gets a new iterator, while public uncons still returns a reusable tail.
    private static final class Transform implements Traversable {
        private final String op;
        private final Fn f;
        private final Object xs;
        private final long site;

        Transform(String op, Fn f, Object xs, long site) {
            this.op = op;
            this.f = f;
            this.xs = xs;
            this.site = site;
        }

        public Object uncons() {
            Object remaining = xs;
            while (Values.uncons(remaining) instanceof Vec step) {
                Object x = step.get(0);
                Object out = transformed(op, x, Fn.apply(f, new Object[]{x}, site), site);
                remaining = step.get(1);
                if (out != null) return Vec.of(out, new Transform(op, f, remaining, site));
            }
            return NIL;
        }

        public Iterator<Object> iterator() {
            return new Iterator<>() {
                final Iterator<Object> input = items(xs).iterator();
                final Fn.Callback callback = new Fn.Callback(f, 1, site);
                Object pending;
                public boolean hasNext() {
                    while (pending == null && input.hasNext()) {
                        Object x = input.next();
                        pending = transformed(op, x, callback.invoke(x), site);
                    }
                    return pending != null;
                }
                public Object next() {
                    if (!hasNext()) throw new java.util.NoSuchElementException();
                    Object item = pending;
                    pending = null;
                    return item;
                }
            };
        }
    }

    private static Object value(Object xs, Object item) {
        return xs instanceof Dict ? ((Vec) item).get(1) : item;
    }

    private static Object transform(String op, Fn f, Object xs, long site) {
        if (xs instanceof Range || xs instanceof Lazy) return new Transform(op, f, xs, site);
        var callback = new Fn.Callback(f, 1, site);
        if (xs instanceof Vec || xs instanceof String) {
            var builder = new Vec.Builder();
            for (Object item : items(xs)) {
                Object y = transformed(op, item, callback.invoke(item), site);
                if (y != null) builder.add(y);
            }
            return builder.finish();
        }
        if (op.equals("filter")) return filter(callback, xs);
        Object out = xs instanceof Bag ? new Bag() : new Dict();
        for (Object item : items(xs)) {
            Object x = value(xs, item);
            Object y = transformed(op, x, callback.invoke(x), site);
            if (y == null) continue;
            if (out instanceof Dict d) out = d.put(((Vec) item).get(0), y);
            else out = push(y, out);
        }
        return out;
    }

    // Add the items that stay to a new collection or remove the others from
    // the old one, whichever are fewer.
    private static Object filter(Fn.Callback callback, Object xs) {
        var stays = new BitSet();
        int size = 0;
        for (Object item : items(xs)) stays.set(size++, truth(callback.invoke(value(xs, item))));
        boolean add = stays.cardinality() < size / 2;
        Object out = !add ? xs : xs instanceof Bag ? new Bag() : new Dict();
        int i = 0;
        for (Object item : items(xs)) {
            if (stays.get(i++) != add) continue;
            if (add) out = push(item, out);
            else out = out instanceof Bag s ? s.remove(item) : ((Dict) out).remove(((Vec) item).get(0));
        }
        return out;
    }

    private static Object fold(Object seed, Fn f, Object xs, long site) {
        Object acc = seed;
        var callback = new Fn.Callback(f, 2, site);
        try {
            for (Object item : items(xs)) {
                Object x = value(xs, item);
                acc = acc == null ? x : callback.invoke(acc, x);
            }
        } catch (Fn.Break b) {
            return b.value;
        }
        if (acc == null) throw new Fault("Empty");
        return acc;
    }

    private static Object each(Fn f, Object xs, long site) {
        try {
            var callback = new Fn.Callback(f, 1, site);
            for (Object item : items(xs)) callback.invoke(value(xs, item));
        } catch (Fn.Break ignored) {
            // Each discards the payload as well as ordinary callback results.
        }
        return NIL;
    }

    private static Object search(String op, Fn f, Object xs, long site) {
        BigInteger n = ZERO;
        var callback = new Fn.Callback(f, 1, site);
        for (Object item : items(xs)) {
            Object x = value(xs, item);
            Object result = callback.invoke(x);
            switch (op) {
                case "find" -> { if (truth(result)) return x; }
                case "find_map" -> { if (result != NIL) return result; }
                case "any?" -> { if (truth(result)) return true; }
                case "all?" -> { if (!truth(result)) return false; }
                case "count" -> { if (truth(result)) n = n.add(ONE); }
            }
        }
        return switch (op) {
            case "any?" -> false;
            case "all?" -> true;
            case "count" -> n;
            default -> NIL;
        };
    }

    private static Object sum(Object xs) {
        if (xs instanceof String) throw new Fault("Type");
        if (xs instanceof Range r && r.end() != null) {
            BigInteger n = r.size();
            if (n.signum() == 0) return ZERO;
            return n.multiply(r.start().add((BigInteger) get(r, ONE.negate()))).shiftRight(1);
        }
        // Keep both possible totals until we see a decimal. Defer the
        // finiteness check so any later type error or transfer takes priority.
        BigInteger integral = ZERO;
        double floating = 0;
        boolean mixed = false;
        for (Object item : items(xs)) {
            if (!(value(xs, item) instanceof Number x)) throw new Fault("Type");
            if (x instanceof Double) mixed = true;
            if (!mixed) integral = integral.add((BigInteger) x);
            floating += x.doubleValue();
        }
        if (mixed) return decimal(floating);
        return integral;
    }

    // Bottom-up stable sort. The comparator's argument order, invocation
    // count and handling of a spare run are all observable in Santa.
    private static Vec sort(Fn f, Object xs, long site) {
        var buffer = new ArrayList<Object>();
        items(xs).forEach(buffer::add);
        Object[] src = buffer.toArray(), dst = new Object[src.length];
        int n = src.length;
        for (long width = 1; width < n; width *= 2) {
            for (int start = 0; start < n; ) {
                int split = (int) Math.min(start + width, n);
                int end = (int) Math.min(start + 2 * width, n);
                int i = start, j = split, k = start;
                while (i < split && j < end) {
                    Object result = Fn.apply(f, new Object[]{src[j], src[i]}, site);
                    boolean rightFirst = result instanceof Boolean b ? b : integer(result).signum() < 0;
                    dst[k++] = rightFirst ? src[j++] : src[i++];
                }
                while (i < split) dst[k++] = src[i++];
                while (j < end) dst[k++] = src[j++];
                start = end;
            }
            Object[] old = src;
            src = dst;
            dst = old;
        }
        return Vec.of(src);
    }

    private static Object take(BigInteger n, Object xs) {
        if (n.signum() < 0) throw new Fault("Domain");
        if (xs instanceof Vec || xs instanceof String) return get(xs, new Range(ZERO, n, false));
        Vec out = new Vec();
        Iterator<Object> input = items(xs).iterator();
        while (n.signum() > 0 && input.hasNext()) {
            out = out.add(input.next());
            n = n.subtract(ONE);
        }
        return out;
    }

    private static Lazy limit(BigInteger n, Object xs) {
        if (!(xs instanceof Dict)) sequence(xs);
        if (n.signum() < 0) throw new Fault("Domain");
        return () -> {
            if (n.signum() == 0 || !(uncons(xs) instanceof Vec step)) return NIL;
            return Vec.of(step.get(0), limit(n.subtract(ONE), step.get(1)));
        };
    }

    private static Object skip(BigInteger n, Object xs) {
        if (n.signum() < 0) throw new Fault("Domain");
        if (xs instanceof Vec || xs instanceof String) return get(xs, new Range(n, null, false));
        if (xs instanceof Bag) {
            while (n.signum() > 0 && uncons(xs) instanceof Vec pair) {
                xs = pair.get(1);
                n = n.subtract(ONE);
            }
            return xs;
        }
        if (xs instanceof Range r && r.end() != null) {
            if (n.compareTo(r.size()) >= 0) return new Range(r.end(), r.end(), false);
            return new Range((BigInteger) get(r, n), r.end(), r.inclusive());
        }
        return stride(xs, n, ZERO);
    }

    private static Object by(BigInteger n, Object xs) {
        if (n.signum() <= 0) throw new Fault("Domain");
        if (xs instanceof Range || xs instanceof Lazy) return stride(xs, ZERO, n.subtract(ONE));
        StringBuilder text = xs instanceof String ? new StringBuilder() : null;
        Vec out = new Vec();
        BigInteger gap = ZERO;
        for (Object x : items(xs)) {
            if (gap.signum() == 0) {
                if (text != null) text.append(x);
                else out = out.add(x);
                gap = n;
            }
            gap = gap.subtract(ONE);
        }
        return text == null ? out : text.toString();
    }

    // Both skip and by wait for a pull before discarding anything. Only
    // syntax ranges allow jumping directly over the discarded prefix.
    private static Lazy stride(Object xs, BigInteger initial, BigInteger gap) {
        return () -> {
            if (xs instanceof Range r) {
                Object x = get(r, initial);
                if (x == NIL) return NIL;
                BigInteger next = initial.add(gap).add(ONE);
                return Vec.of(x, stride(r, next, gap));
            }
            Object cursor = xs;
            BigInteger left = initial;
            while (uncons(cursor) instanceof Vec step) {
                cursor = step.get(1);
                if (left.signum() == 0) return Vec.of(step.get(0), stride(cursor, gap, gap));
                left = left.subtract(ONE);
            }
            return NIL;
        };
    }

    private static Lazy range(BigInteger a, BigInteger b, BigInteger step) {
        if (step.signum() == 0 || b.compareTo(a) * step.signum() < 0) throw new Fault("Domain");
        return progression(a, b, step);
    }

    private static Lazy progression(BigInteger current, BigInteger end, BigInteger step) {
        return () -> current.compareTo(end) * step.signum() > 0 ? NIL
                : Vec.of(current, progression(current.add(step), end, step));
    }

    private static String join(String separator, Object xs) {
        StringJoiner out = new StringJoiner(separator);
        for (Object x : items(xs)) out.add(text(x));
        return out.toString();
    }

    private static String replace(String old, String replacement, String s) {
        if (!old.isEmpty()) return s.replace(old, replacement);
        StringBuilder out = new StringBuilder(replacement);
        for (Object x : items(s)) out.append(x).append(replacement);
        return out.toString();
    }

    private static Vec lines(String s) {
        Vec out = new Vec();
        int start = 0, end;
        while ((end = s.indexOf('\n', start)) >= 0) {
            int cut = end > start && s.charAt(end - 1) == '\r' ? end - 1 : end;
            out = out.add(s.substring(start, cut));
            start = end + 1;
        }
        return start == s.length() ? out : out.add(s.substring(start));
    }

    private static Object extremum(Object[] args, boolean maximum) {
        Object xs = args.length == 1 ? args[0] : Vec.of(args);
        if (xs instanceof String) throw new Fault("Type");
        Iterator<Object> it = items(xs).iterator();
        if (!it.hasNext()) return NIL;
        Object best = value(xs, it.next());
        while (it.hasNext()) {
            Object x = value(xs, it.next());
            int order = compare(x, best);
            if (maximum ? order > 0 : order < 0) best = x;
        }
        return best;
    }

    private static Object position(Object xs, BigInteger index) {
        if (!(xs instanceof Bag s)) return get(xs, index);
        int target = index.signum() < 0 ? s.size() - 1 : index.intValue();
        for (Object item : s) if (target-- == 0) return item;
        return NIL;
    }

    private static Vec column(Object xs, int index) {
        if (!(xs instanceof Dict d)) throw new Fault("Type");
        Vec out = new Vec();
        for (Object row : d) out = out.add(((Vec) row).get(index));
        return out;
    }

    private static boolean lazy(Object xs) {
        return xs instanceof Range || xs instanceof Lazy;
    }

    private static Object positional(Object xs) {
        if (xs instanceof Vec || lazy(xs)) return xs;
        throw new Fault("Type");
    }

    private static Object flatMap(Fn f, Object xs, long site) {
        if (lazy(xs)) return flattened(f, xs, new Vec(), site);
        var out = new Vec.Builder();
        var callback = new Fn.Callback(f, 1, site);
        for (Object item : items(xs)) {
            Object group = callback.invoke(value(xs, item));
            for (Object x : items(positional(group))) out.add(x);
        }
        return out.finish();
    }

    private static Lazy flattened(Fn f, Object xs, Object group, long site) {
        return () -> {
            Object outer = xs, inner = group;
            while (true) {
                if (uncons(inner) instanceof Vec item) {
                    return Vec.of(item.get(0), flattened(f, outer, item.get(1), site));
                }
                if (!(uncons(outer) instanceof Vec step)) return NIL;
                inner = Fn.apply(f, new Object[]{step.get(0)}, site);
                if (!(inner instanceof Vec || lazy(inner))) throw new Fault("Type", site);
                outer = step.get(1);
            }
        };
    }

    private static Object scan(Object seed, Fn f, Object xs, long site) {
        if (lazy(xs)) return (Lazy) () -> Vec.of(seed, scanned(seed, f, xs, site));
        Vec out = Vec.of(seed);
        Object acc = seed;
        try {
            for (Object item : items(xs)) {
                acc = Fn.apply(f, new Object[]{acc, value(xs, item)}, site);
                out = out.add(acc);
            }
            return out;
        } catch (Fn.Break b) {
            return b.value;
        }
    }

    private static Lazy scanned(Object seed, Fn f, Object xs, long site) {
        return () -> {
            if (!(uncons(xs) instanceof Vec pair)) return NIL;
            Object acc = Fn.apply(f, new Object[]{seed, pair.get(0)}, site);
            return Vec.of(acc, scanned(acc, f, pair.get(1), site));
        };
    }

    private static Object reverse(Object xs) {
        Vec values = Vec.from(items(xs));
        if (xs instanceof String) {
            StringBuilder out = new StringBuilder();
            for (int i = values.size() - 1; i >= 0; i--) out.append(values.get(i));
            return out.toString();
        }
        Object[] out = new Object[values.size()];
        for (int i = 0; i < out.length; i++) out[i] = values.get(out.length - i - 1);
        return Vec.of(out);
    }

    private static Object rotate(BigInteger n, Object xs) {
        Vec v = Vec.from(items(xs));
        if (v.size() == 0) return v;
        int pivot = v.size() - n.mod(valueOf(v.size())).intValue();
        return binary("+", v.slice(pivot, v.size()), v.slice(0, pivot));
    }

    private static Object chunk(BigInteger n, Object xs) {
        if (n.signum() <= 0) throw new Fault("Domain");
        if (lazy(xs)) return chunked(n, xs);
        Vec v = Vec.from(items(xs)), out = new Vec();
        int width = n.min(valueOf(v.size())).intValue();
        for (int i = 0; i < v.size();) {
            int end = i + Math.min(width, v.size() - i);
            Vec slice = v.slice(i, end);
            out = out.add(xs instanceof String ? join("", slice) : slice);
            i = end;
        }
        return out;
    }

    private static Lazy chunked(BigInteger n, Object xs) {
        return () -> {
            Object remaining = xs;
            Vec chunk = new Vec();
            while (remaining != null && n.compareTo(valueOf(chunk.size())) > 0) {
                if (!(uncons(remaining) instanceof Vec step)) {
                    // A partial final chunk remembers End, avoiding a repeat
                    // of a producer's potentially effectful terminal pull.
                    remaining = null;
                    break;
                }
                chunk = chunk.add(step.get(0));
                remaining = step.get(1);
            }
            return chunk.size() == 0 ? NIL : Vec.of(chunk, chunked(n, remaining));
        };
    }

    private static Object zip(Object[] sources) {
        boolean deferred = false;
        for (Object xs : sources) deferred |= lazy(sequence(xs));
        if (deferred) return zipped(sources);
        var cursors = new ArrayList<Iterator<Object>>();
        for (Object xs : sources) cursors.add(items(xs).iterator());
        Vec rows = new Vec();
        while (true) {
            Vec row = new Vec();
            for (var it : cursors) {
                if (!it.hasNext()) return rows;
                row = row.add(it.next());
            }
            rows = rows.add(row);
        }
    }

    private static Lazy zipped(Object[] sources) {
        return () -> {
            Object[] tails = new Object[sources.length];
            Vec row = new Vec();
            for (int i = 0; i < sources.length; i++) {
                if (!(uncons(sources[i]) instanceof Vec pair)) return NIL;
                row = row.add(pair.get(0));
                tails[i] = pair.get(1);
            }
            return Vec.of(row, zipped(tails));
        };
    }

    private static Lazy iterate(Fn f, Object previous, long site, boolean first) {
        return () -> {
            Object x = first ? previous : Fn.apply(f, new Object[]{previous}, site);
            return Vec.of(x, iterate(f, x, site, false));
        };
    }

    private static Lazy repeat(Object x) {
        return () -> Vec.of(x, repeat(x));
    }

    private static Lazy cycle(Vec values, int i) {
        return () -> values.size() == 0 ? NIL
                : Vec.of(values.get(i), cycle(values, i + 1 == values.size() ? 0 : i + 1));
    }

    private static Lazy combinations(BigInteger n, Object xs) {
        if (n.signum() < 0) throw new Fault("Domain");
        Vec values = Vec.from(items(xs));
        int width = n.compareTo(valueOf(values.size())) > 0 ? -1 : n.intValue();
        return selections(values, width, null);
    }

    // Each continuation owns the previous tuple. Never mutate it, because
    // traversing that continuation again must produce the same selection.
    private static Lazy selections(Vec values, int width, int[] previous) {
        return () -> {
            if (width < 0) return NIL;
            int[] indices;
            if (previous == null) {
                indices = new int[width];
                for (int i = 0; i < width; i++) indices[i] = i;
            } else {
                int i = width - 1;
                while (i >= 0 && previous[i] == values.size() - width + i) i--;
                if (i < 0) return NIL;
                indices = previous.clone();
                indices[i]++;
                for (i++; i < width; i++) indices[i] = indices[i - 1] + 1;
            }
            Vec selected = new Vec();
            for (int i : indices) selected = selected.add(values.get(i));
            return Vec.of(selected, selections(values, width, indices));
        };
    }

    private static Vec vecAdd(Object a, Object b) {
        Vec left = Vec.from(items(a)), right = Vec.from(items(b));
        if (left.size() != right.size()) throw new Fault("Domain");
        Vec result = new Vec();
        for (int i = 0; i < left.size(); i++) {
            Object x = left.get(i), y = right.get(i);
            if (!(x instanceof Number && y instanceof Number)) throw new Fault("Type");
            result = result.add(binary("+", x, y));
        }
        return result;
    }

    private static Vec ints(String s) {
        Vec out = new Vec();
        int i = 0;
        while (i < s.length()) {
            char c = s.charAt(i);
            if (c < '0' || c > '9') {
                i++;
                continue;
            }
            int start = i > 0 && s.charAt(i - 1) == '-' ? i - 1 : i;
            while (i < s.length() && s.charAt(i) >= '0' && s.charAt(i) <= '9') i++;
            out = out.add(new BigInteger(s.substring(start, i)));
        }
        return out;
    }
}
