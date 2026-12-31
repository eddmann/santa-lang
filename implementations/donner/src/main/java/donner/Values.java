package donner;

import com.ibm.icu.text.BreakIterator;
import com.ibm.icu.util.ULocale;
import java.math.BigDecimal;
import java.math.BigInteger;
import java.math.MathContext;
import java.math.RoundingMode;
import java.util.ArrayDeque;
import java.util.Arrays;
import java.util.Collection;
import java.util.Iterator;
import java.util.NoSuchElementException;

import static java.math.BigInteger.ONE;
import static java.math.BigInteger.ZERO;

/** Santa values, structural operations and demand-driven traversal (§§4, 5 and 8). */
public final class Values {
    private Values() {}

    public static final Object NIL = new Object() {
        @Override public String toString() { return "nil"; }
    };

    /** One pull returns nil or [item, fresh continuation]. Never cache a pull here. */
    @FunctionalInterface
    public interface Lazy {
        Object uncons();
    }

    // Bulk consumers can use an independent cursor instead of constructing
    // a Santa pair and a new continuation for every internal pull.
    interface Traversable extends Lazy, Iterable<Object> {}

    public record Range(BigInteger start, BigInteger end, boolean inclusive) {
        public BigInteger size() {
            if (end == null) return null;
            var distance = end.subtract(start).abs();
            return inclusive ? distance.add(ONE) : distance;
        }

        private BigInteger at(BigInteger i) {
            return end != null && start.compareTo(end) > 0 ? start.subtract(i) : start.add(i);
        }

        private Iterator<Object> cursor() {
            return new Iterator<>() {
                private BigInteger current = start;
                private final BigInteger step = end != null && start.compareTo(end) > 0 ? ONE.negate() : ONE;
                public boolean hasNext() {
                    return current != null && (inclusive || !current.equals(end));
                }
                public Object next() {
                    if (!hasNext()) throw new NoSuchElementException();
                    var item = current;
                    current = item.equals(end) ? null : item.add(step);
                    return item;
                }
            };
        }

        private Object pull() {
            if (start.equals(end)) {
                return inclusive ? Vec.of(start, new Range(end, end, false)) : NIL;
            }
            return Vec.of(start, new Range(at(ONE), end, inclusive));
        }
    }

    /**
     * Persistent AVL rope with small array leaves. Slices and concatenation
     * copy only the two boundary paths, even for repeated tail extraction.
     */
    public static final class Vec implements Iterable<Object> {
        private static final int CHUNK = 32;
        private static final Vec EMPTY = new Vec();
        private final Object leaf; // Ordinary Object[] or a page transferred by PackedLoop.
        private final Vec left, right;
        private final int length, height;
        // A nonzero entry certifies successful Santa key validation too.
        // Zero is a valid hash and simply gets recomputed. Only immutable
        // nodes publish this scalar, so a racing reader can safely miss.
        private int verifiedHash;

        public Vec() { this(new Object[0]); }

        private Vec(Object[] data) {
            leaf = data;
            left = right = null;
            length = data.length;
            height = length == 0 ? 0 : 1;
        }

        private Vec(Object data) {
            leaf = data;
            left = right = null;
            length = data instanceof int[] small ? small.length : ((long[]) data).length;
            height = 1;
        }

        // A dirty page becomes immutable at commit. Untouched spans remain shared.
        static Vec commit(Vec source, Object[] pages, java.util.BitSet dirty, int lo, int hi) {
            int page = dirty.nextSetBit(lo);
            if (page < 0 || page >= hi) {
                int end = hi == pages.length ? source.length : hi * PackedLoop.WIDTH;
                return source.slice(lo * PackedLoop.WIDTH, end);
            }
            if (hi - lo == 1) return new Vec(pages[lo]);
            int mid = (lo + hi) >>> 1;
            return commit(source, pages, dirty, lo, mid).concat(commit(source, pages, dirty, mid, hi));
        }

        void copyPage(int offset, long[] target, int from, int count) {
            if (leaf instanceof int[] small) {
                for (int i = 0; i < count; i++) target[from + i] = PackedLoop.widen(small[offset + i]);
            } else if (leaf instanceof long[] packed) {
                System.arraycopy(packed, offset, target, from, count);
            } else if (leaf instanceof Object[] objects) {
                for (int i = 0; i < count; i++) target[from + i] = PackedLoop.word(objects[offset + i]);
            } else {
                int n = Math.min(count, Math.max(0, left.length - offset));
                if (n > 0) left.copyPage(offset, target, from, n);
                if (count > n) right.copyPage(offset + n - left.length, target, from + n, count - n);
            }
        }

        private Vec(Vec a, Vec b) {
            leaf = null;
            left = a;
            right = b;
            height = 1 + Math.max(a.height, b.height);
            length = a.length + b.length;
            if (length < 0) throw new Fault("Resource");
        }

        // Only for newly allocated arrays that are never exposed to callers.
        static Vec owned(Object[] values) {
            return values.length == 0 ? EMPTY : values.length <= CHUNK
                    ? new Vec(values) : build(values, 0, values.length);
        }

        // Pairs are the common case for sequences and dictionary entries.
        public static Vec of(Object first, Object second) {
            return new Vec(new Object[]{first, second});
        }

        public static Vec of(Object... values) {
            return build(values, 0, values.length);
        }

        private static Vec build(Object[] values, int lo, int hi) {
            if (hi == lo) return EMPTY;
            if (hi - lo <= CHUNK) return new Vec(Arrays.copyOfRange(values, lo, hi, Object[].class));
            int mid = (lo + hi) >>> 1;
            return new Vec(build(values, lo, mid), build(values, mid, hi));
        }

        static Vec collect(Object xs) {
            if (xs instanceof Range r && r.end != null && r.size().bitLength() < 26
                    && PackedLoop.fits(r.start) && PackedLoop.fits(r.end)) {
                int n = r.size().intValue();
                if (n >= PackedLoop.WIDTH)
                    return sequence(r.start.longValue(), r.start.compareTo(r.end) > 0 ? -1 : 1, n);
            }
            return from(items(xs));
        }

        private static Vec sequence(long start, int step, int length) {
            if (length > PackedLoop.WIDTH) {
                int half = length / 2;
                return new Vec(sequence(start, step, half), sequence(start + step * half, step, length - half));
            }
            long[] page = new long[length];
            for (int i = 0; i < length; i++) page[i] = start + step * i;
            return new Vec(page);
        }

        // Append to private chunks. Only full leaves and the final prefix
        // transfer to the immutable tree, no per-item persistent path copy.
        static final class Builder {
            private Vec result = EMPTY;
            private Object[] values = new Object[CHUNK];
            private int used;

            void add(Object value) {
                if (used == CHUNK) {
                    result = result.concat(new Vec(values));
                    values = new Object[CHUNK];
                    used = 0;
                }
                values[used++] = value;
            }

            // Share a long list instead of copying its items.
            void addAll(Vec more) {
                if (more.length <= CHUNK) {
                    for (Object value : more) add(value);
                } else {
                    result = finish().concat(more);
                    used = 0;
                }
            }

            Vec finish() {
                return used == 0 ? result : result.concat(new Vec(Arrays.copyOf(values, used)));
            }
        }

        public static Vec from(Iterable<?> values) {
            if (values instanceof Vec v) return v;
            if (values instanceof Collection<?> c) return of(c.toArray());
            var out = new Builder();
            for (Object value : values) out.add(value);
            return out.finish();
        }

        public int size() { return length; }

        Object[] toArray() {
            var values = new Object[length];
            int i = 0;
            for (Object value : this) values[i++] = value;
            return values;
        }

        public Object get(int index) {
            Vec node = this;
            while (node.leaf == null) {
                if (index < node.left.length) node = node.left;
                else {
                    index -= node.left.length;
                    node = node.right;
                }
            }
            if (node.leaf instanceof Object[] objects) return objects[index];
            return PackedLoop.box(node.leaf instanceof int[] small
                    ? PackedLoop.widen(small[index]) : ((long[]) node.leaf)[index]);
        }

        public Vec slice(int lo, int hi) {
            lo = Math.max(0, lo);
            hi = Math.min(length, hi);
            if (lo >= hi) return EMPTY;
            if (lo == 0 && hi == length) return this;
            if (leaf instanceof int[] small) return new Vec(Arrays.copyOfRange(small, lo, hi));
            if (leaf instanceof long[] packed) return new Vec(Arrays.copyOfRange(packed, lo, hi));
            if (leaf instanceof Object[] values) return new Vec(Arrays.copyOfRange(values, lo, hi));
            int pivot = left.length;
            if (hi <= pivot) return left.slice(lo, hi);
            if (lo >= pivot) return right.slice(lo - pivot, hi - pivot);
            return left.slice(lo, pivot).concat(right.slice(0, hi - pivot));
        }

        public Vec add(Object item) {
            if (leaf == null) return balance(left, right.add(item));
            if (length >= CHUNK || !(leaf instanceof Object[])) return new Vec(this, new Vec(new Object[]{item}));
            Object[] copy = Arrays.copyOf((Object[]) leaf, length + 1);
            copy[length] = item;
            return new Vec(copy);
        }

        public Vec assoc(BigInteger index, Object item) {
            if (index.bitLength() <= 31) {
                int offset = index.intValue();
                if (offset < 0) offset += length;
                if (offset >= 0 && offset < length) return replace(offset, item);
            }
            BigInteger i = normalize(index, BigInteger.valueOf(length));
            if (i.signum() < 0) throw new Fault("Domain");
            if (i.compareTo(BigInteger.valueOf(Integer.MAX_VALUE)) >= 0) throw new Fault("Resource");
            int pos = i.intValue();
            if (pos < length) return replace(pos, item);
            return concat(Vec.of(NIL).repeat(pos - length)).add(item);
        }

        private Vec replace(int index, Object item) {
            if (leaf != null && !(leaf instanceof Object[])) {
                if (leaf instanceof int[] small && PackedLoop.fits(item) && PackedLoop.narrow(PackedLoop.word(item))) {
                    int[] copy = small.clone();
                    copy[index] = PackedLoop.compact(PackedLoop.word(item));
                    return new Vec(copy);
                }
                if (leaf instanceof long[] packed && PackedLoop.fits(item)) {
                    var copy = packed.clone();
                    copy[index] = PackedLoop.word(item);
                    return new Vec(copy);
                }
                Object[] copy = new Object[length];
                for (int i = 0; i < length; i++) copy[i] = get(i);
                copy[index] = item;
                return new Vec(copy);
            }
            if (leaf instanceof Object[] values) {
                Object[] copy = values.clone();
                copy[index] = item;
                return new Vec(copy);
            }
            return index < left.length ? new Vec(left.replace(index, item), right)
                    : new Vec(left, right.replace(index - left.length, item));
        }

        private Vec repeat(int count) {
            if (length == 1 && count >= PackedLoop.WIDTH && PackedLoop.fits(get(0))) {
                long[] run = new long[PackedLoop.WIDTH];
                Arrays.fill(run, PackedLoop.word(get(0)));
                return new Vec(run).repeat(count / run.length).concat(repeat(count % run.length));
            }
            Vec result = EMPTY, block = this;
            while (count > 0) {
                if ((count & 1) != 0) result = result.concat(block);
                count >>>= 1;
                if (count > 0) block = block.concat(block);
            }
            return result;
        }

        private Vec concat(Vec other) {
            if (length == 0) return other;
            if (other.length == 0) return this;
            if (height > other.height + 1) return balance(left, right.concat(other));
            if (other.height > height + 1) return balance(concat(other.left), other.right);
            if (leaf instanceof Object[] values && other.leaf instanceof Object[] && length + other.length <= CHUNK) {
                Object[] data = Arrays.copyOf(values, length + other.length);
                System.arraycopy(other.leaf, 0, data, length, other.length);
                return new Vec(data);
            }
            return new Vec(this, other);
        }

        // Concatenation can leave a height difference of two. Rotate only
        // that branch, preserving the order and sharing all untouched nodes.
        private static Vec balance(Vec a, Vec b) {
            if (a.height > b.height + 1) {
                Vec inner = a.right;
                if (a.left.height >= inner.height) return new Vec(a.left, new Vec(inner, b));
                return new Vec(new Vec(a.left, inner.left), new Vec(inner.right, b));
            }
            if (b.height > a.height + 1) {
                Vec inner = b.left;
                if (b.right.height >= inner.height) return new Vec(new Vec(a, inner), b.right);
                return new Vec(new Vec(a, inner.left), new Vec(inner.right, b.right));
            }
            return new Vec(a, b);
        }

        @Override public Iterator<Object> iterator() {
            return new Iterator<>() {
                private int i;
                public boolean hasNext() { return i < length; }
                public Object next() {
                    if (!hasNext()) throw new NoSuchElementException();
                    return get(i++);
                }
            };
        }

        @Override public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof Vec v) || length != v.length) return false;
            int aHash = verifiedHash, bHash = v.verifiedHash;
            if (aHash != 0 && bHash != 0 && aHash != bHash) return false;
            if (leaf instanceof Object[] a && v.leaf instanceof Object[] b) return Arrays.equals(a, b);
            if (leaf instanceof int[] a && v.leaf instanceof int[] b) return Arrays.equals(a, b);
            if (leaf instanceof long[] a && v.leaf instanceof long[] b) return Arrays.equals(a, b);
            if (left != null && v.left != null && left.length == v.left.length)
                return left.equals(v.left) && right.equals(v.right);
            // Equal vectors can have unrelated tree shapes and leaf formats.
            for (int i = 0; i < length; i++) if (!get(i).equals(v.get(i))) return false;
            return true;
        }

        private void validateKey() {
            if (verifiedHash != 0) return;
            if (leaf == null) {
                left.validateKey();
                right.validateKey();
            } else if (leaf instanceof Object[] values) {
                for (Object item : values) checkHash(item);
            }
            // Packed pages contain only integers and nil. Never mark a
            // vector valid merely because Java called hashCode on it.
            verifiedHash = hashCode();
        }

        @Override public int hashCode() {
            int cached = verifiedHash;
            if (cached != 0) return cached;
            if (leaf instanceof Object[] values) return Arrays.hashCode(values);
            if (leaf == null) {
                // Preserve the flat List hash across arbitrary concatenations.
                // Subtract the left seed before multiplying by 31^right.length.
                int scale = 1;
                for (int n = right.length, power = 31; n > 0; n >>>= 1, power *= power)
                    if ((n & 1) != 0) scale *= power;
                return (left.hashCode() - 1) * scale + right.hashCode();
            }
            int hash = 1;
            for (int i = 0; i < length; i++) hash = 31 * hash + get(i).hashCode();
            return hash;
        }
    }

    /**
     * Ordered entries and hash buckets are separate persistent vectors.
     * Buckets contain absolute positions, so an entry can go without renumbering
     * any others. It leaves null in the rows, except that the first row is always
     * live. Rehashing compacts discarded positions, at the latest once they
     * outnumber the entries.
     */
    public static final class Dict implements Iterable<Object> {
        private record Slot(int index, Slot next) {}
        private static final Vec INITIAL = Vec.of(new Object[8]);
        private final Vec rows, buckets;
        private final int offset, size;
        private int cachedHash; // Zero means unknown.

        public Dict() { this(Vec.EMPTY, INITIAL, 0, 0); }

        private Dict(Vec rows, Vec buckets, int offset, int size) {
            this.rows = rows;
            this.buckets = buckets;
            this.offset = offset;
            this.size = size;
        }

        private static Dict indexed(Vec rows, int capacity) {
            Slot[] index = new Slot[capacity];
            for (int i = 0; i < rows.size(); i++) {
                int b = bucket(((Vec) rows.get(i)).get(0), capacity);
                index[b] = new Slot(i, index[b]);
            }
            return new Dict(rows, Vec.of((Object[]) index), 0, rows.size());
        }

        public int size() { return size; }

        private Vec row(int index) { return (Vec) rows.get(index); }

        private static int bucket(Object key, int capacity) {
            int hash = key.hashCode();
            return (hash ^ (hash >>> 16)) & (capacity - 1);
        }

        private int find(Object key) {
            checkHash(key);
            int b = bucket(key, buckets.size());
            for (Slot p = (Slot) buckets.get(b); p != null; p = p.next) {
                if (p.index < offset) break;
                Vec entry = row(p.index - offset);
                if (entry != null && entry.get(0).equals(key)) return p.index - offset;
            }
            return -1;
        }

        public boolean contains(Object key) { return find(key) >= 0; }

        public Object get(Object key) {
            int pos = find(key);
            return pos < 0 ? NIL : row(pos).get(1);
        }

        public Dict put(Object key, Object value) {
            int pos = find(key);
            if (pos >= 0) {
                Vec original = row(pos);
                if (original.get(1) == value) return this;
                return new Dict(rows.replace(pos, Vec.of(original.get(0), value)), buckets, offset, size);
            }
            int next = offset + rows.size();
            Vec entry = Vec.of(key, value);
            if (next == buckets.size()) {
                int capacity = buckets.size();
                if (size >= capacity / 2) {
                    if (capacity == (1 << 30)) throw new Fault("Resource");
                    capacity *= 2;
                }
                return indexed(Vec.from(this).add(entry), capacity);
            }
            int b = bucket(key, buckets.size());
            Slot head = new Slot(next, (Slot) buckets.get(b));
            return new Dict(rows.add(entry), buckets.replace(b, head), offset, size + 1);
        }

        public Dict remove(Object key) {
            int pos = find(key);
            if (pos < 0) return this;
            if (pos == 0) return tail();
            int b = bucket(key, buckets.size());
            Vec index = buckets.replace(b, without((Slot) buckets.get(b), offset + pos));
            return new Dict(rows.replace(pos, null), index, offset, size - 1).compact();
        }

        // Keeps the others in descending order, where find can stop early.
        private static Slot without(Slot chain, int index) {
            var newer = new ArrayDeque<Slot>();
            for (; chain.index != index; chain = chain.next) newer.push(chain);
            Slot result = chain.next;
            for (Slot p : newer) result = new Slot(p.index, result);
            return result;
        }

        private Dict tail() {
            if (size == 1) return new Dict();
            int first = 1;
            while (rows.get(first) == null) first++;
            return new Dict(rows.slice(first, rows.size()), buckets, offset + first, size - 1).compact();
        }

        private Dict compact() {
            if (rows.size() - size <= size) return this;
            int capacity = buckets.size();
            while (capacity > 8 && capacity / 4 >= size) capacity /= 2;
            return indexed(Vec.from(this), capacity);
        }

        @Override public Iterator<Object> iterator() {
            var all = rows.iterator();
            if (rows.size() == size) return all;
            return new Iterator<>() {
                private int left = size;
                public boolean hasNext() { return left > 0; }
                public Object next() {
                    if (left-- <= 0) throw new NoSuchElementException();
                    Object row = all.next();
                    while (row == null) row = all.next();
                    return row;
                }
            };
        }

        @Override public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof Dict d) || size() != d.size()) return false;
            if (cachedHash != 0 && d.cachedHash != 0 && cachedHash != d.cachedHash) return false;
            for (Object row : this) {
                Vec pair = (Vec) row;
                int j = d.find(pair.get(0));
                if (j < 0 || !pair.get(1).equals(d.row(j).get(1))) return false;
            }
            return true;
        }

        @Override public int hashCode() {
            int hash = cachedHash;
            if (hash != 0) return hash;
            for (Object pair : this) hash += mix(pair.hashCode());
            return cachedHash = hash;
        }
    }

    /** Sets use the ordered dictionary with nil payloads. */
    public static final class Bag implements Iterable<Object> {
        private final Dict entries;
        public Bag() { this(new Dict()); }
        private Bag(Dict entries) { this.entries = entries; }
        public int size() { return entries.size(); }
        public Bag add(Object key) { return new Bag(entries.put(key, NIL)); }
        public Bag remove(Object key) {
            Dict rest = entries.remove(key);
            return rest == entries ? this : new Bag(rest);
        }
        public boolean contains(Object key) { return entries.contains(key); }

        @Override public Iterator<Object> iterator() {
            return new Iterator<>() {
                private final Iterator<Object> pairs = entries.iterator();
                public boolean hasNext() { return pairs.hasNext(); }
                public Object next() { return ((Vec) pairs.next()).get(0); }
            };
        }

        @Override public boolean equals(Object other) {
            return other instanceof Bag b && entries.equals(b.entries);
        }

        @Override public int hashCode() { return entries.hashCode(); }
    }

    // Integers hash to themselves. A sum without this step gives all Sets
    // of the same size and total one hash.
    static int mix(int hash) {
        hash = (hash ^ hash >>> 16) * 0x85EBCA6B;
        hash = (hash ^ hash >>> 13) * 0xC2B2AE35;
        return hash ^ hash >>> 16;
    }

    public static void checkHash(Object value) {
        if (value instanceof Vec v) {
            v.validateKey();
        } else if (value instanceof Dict || value instanceof Lazy || value instanceof Range || value instanceof Fn) {
            throw new Fault("Hash", "Cannot use " + Messages.kind(value) + " as a key or a Set member.");
        }
    }

    public static String type(Object x) {
        return switch (x) {
            case Boolean _ -> "Boolean";
            case BigInteger _ -> "Integer";
            case Double _ -> "Decimal";
            case String _ -> "String";
            case Vec _ -> "List";
            case Bag _ -> "Set";
            case Dict _ -> "Dictionary";
            case Range r -> r.end == null ? "UnboundedRange" : "BoundedRange";
            case Lazy _ -> "LazySequence";
            case Fn _ -> "Function";
            default -> "Nil";
        };
    }

    public static boolean truth(Object x) {
        return switch (x) {
            case Boolean b -> b;
            case BigInteger i -> i.signum() != 0;
            case Double d -> d != 0;
            case String s -> !s.isEmpty();
            case Vec v -> v.size() != 0;
            case Bag s -> s.size() != 0;
            case Dict d -> d.size() != 0;
            default -> x != NIL;
        };
    }

    public static double decimal(double x) {
        if (!Double.isFinite(x)) throw new Fault("Numeric");
        return x == 0 ? 0 : x;
    }

    private static String format(double value) {
        if (value == 0) return "0.0";
        BigDecimal d = BigDecimal.valueOf(value).stripTrailingZeros();
        // JDK chooses the closer of one and two digits if both round-trip.
        // Santa always prefers the shorter one, even for tiny subnormals.
        if (d.precision() == 2) {
            BigDecimal shorter = new BigDecimal(value).round(new MathContext(1, RoundingMode.HALF_EVEN));
            if (shorter.doubleValue() == value) d = shorter;
        }
        return d.scale() > 0 ? d.toPlainString() : d.toPlainString() + ".0";
    }

    public static String text(Object x) {
        return x instanceof String s ? s : display(x);
    }

    public static String display(Object x) {
        StringBuilder out = new StringBuilder();
        append(out, x);
        return out.toString();
    }

    private static void append(StringBuilder out, Object value) {
        switch (value) {
            case Double d -> out.append(format(d));
            case Lazy _ -> out.append("<LazySequence>");
            case Fn _ -> out.append("<Function>");
            case Range r -> {
                out.append(r.start).append("..");
                if (r.inclusive) out.append('=');
                if (r.end != null) out.append(r.end);
            }
            case String s -> {
                out.append('"');
                for (int i = 0; i < s.length(); i++) {
                    char c = s.charAt(i);
                    switch (c) {
                        case '"', '\\' -> out.append('\\').append(c);
                        case '\n' -> out.append("\\n");
                        case '\r' -> out.append("\\r");
                        case '\t' -> out.append("\\t");
                        case '\b' -> out.append("\\b");
                        case '\f' -> out.append("\\f");
                        default -> out.append(c);
                    }
                }
                out.append('"');
            }
            case Iterable<?> xs -> {
                out.append(xs instanceof Dict ? "#{" : xs instanceof Vec ? "[" : "#[");
                boolean first = true;
                for (Object item : xs) {
                    if (!first) out.append(", ");
                    first = false;
                    if (xs instanceof Dict) {
                        Vec pair = (Vec) item;
                        append(out, pair.get(0));
                        out.append(": ");
                        append(out, pair.get(1));
                    } else append(out, item);
                }
                out.append(xs instanceof Dict ? '}' : ']');
            }
            default -> out.append(value);
        }
    }

    public static int compare(Object a, Object b) {
        if (a instanceof BigInteger x && b instanceof BigInteger y) return x.compareTo(y);
        if (a instanceof Double x && b instanceof Double y) return x.compareTo(y);
        // Construct exactly from binary64; valueOf would compare display decimals.
        if (a instanceof BigInteger x && b instanceof Double y) return new BigDecimal(x).compareTo(new BigDecimal(y));
        if (a instanceof Double x && b instanceof BigInteger y) return new BigDecimal(x).compareTo(new BigDecimal(y));
        if (a instanceof String x && b instanceof String y) {
            int i = 0;
            while (i < x.length() && i < y.length()) {
                int p = x.codePointAt(i), q = y.codePointAt(i);
                if (p != q) return Integer.compare(p, q);
                i += Character.charCount(p);
            }
            return Integer.compare(x.length(), y.length());
        }
        throw new Fault("Type");
    }

    static BigInteger multiply(BigInteger x, BigInteger y, int at) {
        try {
            return x.multiply(y);
        } catch (ArithmeticException tooLarge) {
            throw new Fault("Resource", at);
        }
    }

    public static Object negate(Object x) {
        if (x instanceof BigInteger i) return i.negate();
        if (x instanceof Double d) return decimal(-d);
        throw new Fault("Type");
    }

    /** Describe an operator that does not accept its operands. */
    static Fault misused(Fault fault, String op, Object a, Object b) {
        if (!fault.open()) return fault;
        return switch (fault.code()) {
            case "Type" -> fault.say(Messages.operands(op, a, b));
            case "Domain" -> fault.say("`" + op + "` got a value out of range.");
            default -> fault;
        };
    }

    private static int copies(int length, BigInteger n) {
        if (n.signum() < 0) throw new Fault("Domain");
        if (length == 0) return 0;
        if (n.compareTo(BigInteger.valueOf(Integer.MAX_VALUE / length)) > 0) throw new Fault("Resource");
        return n.intValue();
    }

    public static Object binary(String op, Object a, Object b) {
        switch (op) {
            case "==" -> { return a.equals(b); }
            case "!=" -> { return !a.equals(b); }
            case "<" -> { return compare(a, b) < 0; }
            case "<=" -> { return compare(a, b) <= 0; }
            case ">" -> { return compare(a, b) > 0; }
            case ">=" -> { return compare(a, b) >= 0; }
            case "&&" -> { return truth(a) && truth(b); }
            case "||" -> { return truth(a) || truth(b); }
            case "??" -> { return a == NIL ? b : a; }
            case "..", "..=" -> {
                if (!(a instanceof BigInteger i) || (b != null && !(b instanceof BigInteger))) throw new Fault("Type");
                return new Range(i, (BigInteger) b, op.equals("..="));
            }
            case "+" -> {
                if (a instanceof String s) return s + text(b);
                if (a instanceof Vec x && b instanceof Vec y) return x.concat(y);
                if (a instanceof Bag x && b instanceof Bag y) {
                    for (Object item : y) x = x.add(item);
                    return x;
                }
                if (a instanceof Dict x && b instanceof Dict y) {
                    for (Object row : y) {
                        Vec pair = (Vec) row;
                        x = x.put(pair.get(0), pair.get(1));
                    }
                    return x;
                }
            }
            case "-" -> {
                if (a instanceof Bag x && b instanceof Bag y) {
                    if (y.size() < x.size() / 3) {
                        for (Object item : y) x = x.remove(item);
                        return x;
                    }
                    Bag result = new Bag();
                    for (Object item : x) if (!y.contains(item)) result = result.add(item);
                    return result;
                }
            }
            case "*" -> {
                if (a instanceof Vec v && b instanceof BigInteger n) return v.repeat(copies(v.size(), n));
                if (a instanceof String s && b instanceof BigInteger n) return s.repeat(copies(s.length(), n));
            }
        }
        if (a instanceof BigInteger x && b instanceof BigInteger y) {
            return switch (op) {
                case "+" -> x.add(y);
                case "-" -> x.subtract(y);
                case "*" -> x.multiply(y);
                case "/", "%" -> {
                    if (y.signum() == 0) throw new Fault("ZeroDivision");
                    BigInteger[] qr = x.divideAndRemainder(y);
                    boolean floor = qr[1].signum() != 0 && x.signum() != y.signum();
                    if (op.equals("/")) yield floor ? qr[0].subtract(ONE) : qr[0];
                    yield floor ? qr[1].add(y) : qr[1];
                }
                default -> throw new Fault("Type");
            };
        }
        if (!(a instanceof Number left && b instanceof Number right) || op.equals("%")) throw new Fault("Type");
        if (op.equals("/") && !truth(b)) throw new Fault("ZeroDivision");
        double x = decimal(left.doubleValue()), y = decimal(right.doubleValue());
        return switch (op) {
            case "+" -> decimal(x + y);
            case "-" -> decimal(x - y);
            case "*" -> decimal(x * y);
            case "/" -> decimal(x / y);
            default -> throw new Fault("Type");
        };
    }

    private static BreakIterator boundaries(String s) {
        BreakIterator it = BreakIterator.getCharacterInstance(ULocale.ROOT);
        it.setText(s);
        return it;
    }

    // Plain ASCII has exactly one grapheme per code unit except for CRLF.
    private static boolean simple(String text) { return simple(text, 0, text.length()); }

    private static boolean simple(String text, int from, int to) {
        for (int i = from; i < to; i++) {
            char ch = text.charAt(i);
            if (ch > 127 || ch == '\r') return false;
        }
        return true;
    }

    // Many short texts, such as the rows of a grid, are never read twice in
    // a row. Between an end and a unit's neighbour, plain text is countable.
    private static Object simpleUnit(String text, int index) {
        int n = text.length(), at = index < 0 ? index + n : index;
        boolean plain = index < 0 ? simple(text, Math.max(0, at - 1), n) : simple(text, 0, (int) Math.min(n, at + 2L));
        if (!plain) return null;
        return at < 0 || at >= n ? NIL : text.substring(at, at + 1);
    }

    private static TextIndex cached(String text) {
        Session session = Session.current();
        return session == null ? null : session.index(text);
    }

    static int graphemeCount(String text) {
        TextIndex index = cached(text);
        if (index != null) return index.count;
        if (simple(text)) return text.length();
        BreakIterator it = boundaries(text);
        int count = 0;
        while (it.next() != BreakIterator.DONE) count++;
        return count;
    }

    // Store immutable UTF-16 boundaries, never sliced Strings or a shared
    // mutable ICU cursor. Inclusive negative ends normalize before adding one.
    static final class TextIndex {
        final String text;
        final int count;
        private final int[] offsets;

        TextIndex(String text) {
            this.text = text;
            if (simple(text)) {
                count = text.length();
                offsets = null;
                return;
            }
            offsets = new int[text.length() + 1];
            BreakIterator it = boundaries(text);
            int n = 0;
            for (int pos = it.next(); pos != BreakIterator.DONE; pos = it.next())
                offsets[++n] = pos;
            count = n;
        }

        private int position(int index) { return offsets == null ? index : offsets[index]; }

        Object get(Object key) {
            if (key instanceof BigInteger i) {
                if (i.bitLength() > 31) return NIL;
                int offset = i.intValue();
                if (offset < 0) offset += count;
                if (offset < 0 || offset >= count) return NIL;
                return text.substring(position(offset), position(offset + 1));
            }
            if (!(key instanceof Range r)) throw new Fault("Type");
            BigInteger length = BigInteger.valueOf(count);
            int lo = clip(normalize(r.start, length), length);
            int hi = r.end == null ? count : clip(normalize(r.end, length).add(r.inclusive ? ONE : ZERO), length);
            return lo < hi ? text.substring(position(lo), position(hi)) : "";
        }
    }

    public static Vec units(String s) {
        BreakIterator it = boundaries(s);
        var result = new Vec.Builder();
        for (int from = it.first(), to = it.next(); to != BreakIterator.DONE; from = to, to = it.next()) {
            result.add(s.substring(from, to));
        }
        return result.finish();
    }

    public static Object uncons(Object xs) {
        return switch (xs) {
            case Vec v -> v.size() == 0 ? NIL : Vec.of(v.get(0), v.slice(1, v.size()));
            case Bag s -> s.size() == 0 ? NIL : Vec.of(s.entries.row(0).get(0), new Bag(s.entries.tail()));
            case Dict d -> d.size() == 0 ? NIL : Vec.of(d.row(0), d.tail());
            case String s -> {
                if (s.isEmpty()) yield NIL;
                int split = boundaries(s).next();
                yield Vec.of(s.substring(0, split), s.substring(split));
            }
            case Range r -> r.pull();
            case Lazy l -> l.uncons();
            default -> throw new Fault("Type");
        };
    }

    /** Each iterator makes an independent traversal. hasNext probes at most
     * once per position and never requests the continuation until needed. */
    public static Iterable<Object> items(Object xs) {
        if (xs instanceof Vec v) return v;
        if (xs instanceof Bag s) return s;
        if (xs instanceof Dict d) return d;
        if (xs instanceof String s) {
            return () -> new Iterator<>() {
                private final BreakIterator it = boundaries(s);
                private int start;
                public boolean hasNext() { return start < s.length(); }
                public Object next() {
                    if (!hasNext()) throw new NoSuchElementException();
                    int end = it.next();
                    String unit = s.substring(start, end);
                    start = end;
                    return unit;
                }
            };
        }
        if (xs instanceof Range r) return r::cursor;
        if (xs instanceof Traversable t) return t;
        if (!(xs instanceof Lazy)) throw new Fault("Type");
        return () -> new Iterator<>() {
            private Object tail = xs, step;
            public boolean hasNext() {
                if (step == null) step = uncons(tail);
                return step != NIL;
            }
            public Object next() {
                if (!hasNext()) throw new NoSuchElementException();
                Vec pair = (Vec) step;
                tail = pair.get(1);
                step = null;
                return pair.get(0);
            }
        };
    }

    private static BigInteger normalize(BigInteger i, BigInteger n) {
        return i.signum() < 0 ? i.add(n) : i;
    }

    private static int clip(BigInteger i, BigInteger n) {
        return i.max(ZERO).min(n).intValue();
    }

    private static Object lookup(Vec v, Object key) {
        if (key instanceof BigInteger i) {
            if (i.bitLength() > 31) return NIL;
            int offset = i.intValue();
            if (offset < 0) offset += v.size();
            return offset < 0 || offset >= v.size() ? NIL : v.get(offset);
        }
        BigInteger n = BigInteger.valueOf(v.size());
        if (key instanceof Range r) {
            int lo = clip(normalize(r.start, n), n);
            int hi = r.end == null ? v.size() : clip(normalize(r.end, n).add(r.inclusive ? ONE : ZERO), n);
            return v.slice(lo, hi);
        }
        throw new Fault("Type");
    }

    // ICU measures offsets in UTF-16. Walk from the endpoint selected by
    // the original sign and clip before narrowing an arbitrary-size index.
    private static int offset(BreakIterator it, int length, BigInteger index, boolean inclusive) {
        if (index == null) return length;
        boolean fromEnd = index.signum() < 0;
        if (inclusive) index = index.add(ONE);
        int limit = fromEnd ? 0 : length;
        if (index.abs().compareTo(BigInteger.valueOf(length)) >= 0) return limit;
        if (fromEnd) it.last();
        else it.first();
        int pos = it.next(index.intValue());
        return pos == BreakIterator.DONE ? limit : pos;
    }

    public static Object get(Object xs, Object key) {
        if (xs instanceof Dict d) return d.get(key);
        if (xs instanceof Bag s) return s.contains(key) ? key : NIL;
        if (xs instanceof Vec v) return lookup(v, key);
        if (xs instanceof String s) {
            TextIndex index = cached(s);
            if (index != null) return index.get(key);
            if (key instanceof BigInteger i && i.bitLength() <= 31) {
                Object unit = simpleUnit(s, i.intValue());
                if (unit != null) return unit;
            }
            BreakIterator it = boundaries(s);
            if (key instanceof Range r) {
                int from = offset(it, s.length(), r.start, false);
                int to = offset(it, s.length(), r.end, r.inclusive);
                return from < to ? s.substring(from, to) : "";
            }
            if (!(key instanceof BigInteger i)) throw new Fault("Type");
            int from = offset(it, s.length(), i, false);
            int to = offset(it, s.length(), i, true);
            return from < to ? s.substring(from, to) : NIL;
        }
        if (!(key instanceof BigInteger i)) throw new Fault("Type");
        if (xs instanceof Range r) {
            if (r.end == null && i.signum() >= 0) return r.at(i);
            if (r.end != null) {
                BigInteger n = r.size();
                i = normalize(i, n);
                return i.signum() < 0 || i.compareTo(n) >= 0 ? NIL : r.at(i);
            }
        }
        if (i.signum() >= 0) {
            for (Object x : items(xs)) {
                if (i.signum() == 0) return x;
                i = i.subtract(ONE);
            }
            return NIL;
        }
        // Preserve just the requested suffix in one traversal, regardless
        // of the size of the requested index or the effects of the producer.
        BigInteger count = i.negate();
        ArrayDeque<Object> suffix = new ArrayDeque<>();
        for (Object x : items(xs)) {
            if (count.equals(BigInteger.valueOf(suffix.size()))) suffix.removeFirst();
            suffix.addLast(x);
        }
        return count.equals(BigInteger.valueOf(suffix.size())) ? suffix.getFirst() : NIL;
    }
}
