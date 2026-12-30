package donner;

import static donner.Ast.*;
import static donner.Values.*;

import java.math.BigInteger;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.Map;

/** Structural tests. Probes live for a single match and are keyed by path, so
 * equal values in two different fields still have independent traversals. */
final class Patterns {
    static final class Probe {
        final Object value;
        private Object remaining;
        private ArrayList<Probe> positions;
        private Map<String, Probe> fields;
        Probe(Object value) { this.value = remaining = value; }

        Probe field(String key) {
            if (fields == null) fields = new HashMap<>();
            return fields.computeIfAbsent(key, k -> new Probe(((Values.Dict) value).get(k)));
        }

        Probe at(int i) {
            if (positions == null) positions = new ArrayList<>();
            while (positions.size() <= i) {
                if (remaining == null) return null;
                if (value instanceof Vec v) {
                    if (positions.size() == v.size()) return null;
                    positions.add(new Probe(v.get(positions.size())));
                } else {
                    Object pair = uncons(remaining);
                    if (pair == NIL) {
                        if (remaining instanceof Lazy) remaining = null;
                        return null;
                    }
                    Vec step = (Vec) pair;
                    positions.add(new Probe(step.get(0)));
                    remaining = step.get(1);
                }
            }
            return positions.get(i);
        }

        Object tail(int i) {
            int seen = positions == null ? 0 : positions.size();
            if (value instanceof Vec v) return v.slice(Math.min(i, v.size()), v.size());
            if (value instanceof Range) {
                if (i >= seen) return remaining;
                Object r = value;
                for (int j = 0; j < i; j++) r = ((Vec) uncons(r)).get(1);
                return r;
            }
            return new Replay(positions, i, seen, (Lazy) remaining);
        }
    }

    private static final class Replay implements Lazy {
        final ArrayList<Probe> saved;
        final int index, limit;
        final Lazy rest;
        Replay(ArrayList<Probe> saved, int index, int limit, Lazy rest) {
            this.saved = saved;
            this.index = index;
            this.limit = limit;
            this.rest = rest;
        }

        public Object uncons() {
            if (index >= limit) return rest == null ? NIL : rest.uncons();
            return Vec.of(saved.get(index).value, new Replay(saved, index + 1, limit, rest));
        }
    }

    private final Context c;
    private final boolean mandatory, match, mutable;

    private Patterns(Context c, boolean mandatory, boolean match, boolean mutable) {
        this.c = c;
        this.mandatory = mandatory;
        this.match = match;
        this.mutable = mutable;
    }

    static void bind(Context c, Pat pat, Object value, boolean mutable) {
        if (pat instanceof Var v) c.put(v.name(), value, mutable);
        else if (pat instanceof Rest r) c.put(r.name(), value, mutable);
        else if (pat instanceof SeqPat seq && value instanceof Vec v && plain(seq)) {
            // Required bindings pad missing items and ignore any excess.
            // Match arms, nested patterns and streams still go through Probe.
            c.mark(seq.pos());
            int i = 0;
            for (Pat item : seq.items()) {
                c.mark(item.pos());
                c.put(((Var) item).name(), i < v.size() ? v.get(i) : NIL, mutable);
                i++;
            }
        } else new Patterns(c, true, false, mutable).walk(pat, new Probe(value));
    }

    private static boolean plain(SeqPat seq) {
        for (Pat item : seq.items()) if (!(item instanceof Var)) return false;
        return true;
    }

    static boolean test(Context c, Pat pat, Probe probe, boolean match) {
        return new Patterns(c, false, match, false).walk(pat, probe);
    }

    private boolean walk(Pat p, Probe probe) {
        Object x = probe.value;
        c.mark(p.pos());
        boolean ok = switch (p) {
            case Var v -> { c.put(v.name(), x, mutable); yield true; }
            case Rest r -> { c.put(r.name(), x, mutable); yield true; }
            case LitPat l -> l.value().equals(x);
            case RangePat r -> x instanceof BigInteger n && within(n, r);
            case Tag t -> t.tag().equals(type(x)) && walk(t.inner(), probe);
            case SeqPat s -> sequence(s, probe);
            case DictPat d -> dictionary(d, probe);
        };
        if (!ok && mandatory) {
            String code = p instanceof Tag ? "Type" : "Pattern";
            throw c.program.library ? new Fault(code) : new Fault(code, Messages.mismatch(p, x));
        }
        return ok;
    }

    private static boolean within(BigInteger n, RangePat r) {
        if (r.end() == null) return n.compareTo(r.start()) >= 0;
        int direction = r.end().compareTo(r.start()) < 0 ? -1 : 1;
        return direction * n.compareTo(r.start()) >= 0 &&
                direction * n.compareTo(r.end()) < (r.inclusive() ? 1 : 0);
    }

    private boolean dictionary(DictPat p, Probe probe) {
        if (!(probe.value instanceof Values.Dict d)) return false;
        for (Field field : p.fields()) {
            if (match && !d.contains(field.key())) return false;
            if (!walk(field.pattern(), probe.field(field.key()))) return false;
        }
        if (p.rest() != null && !p.rest().name().equals("_")) {
            Values.Dict rest = new Values.Dict();
            outer: for (Object pair : d) {
                Vec item = (Vec) pair;
                for (Field f : p.fields()) if (f.key().equals(item.get(0))) continue outer;
                rest = rest.put(item.get(0), item.get(1));
            }
            c.put(p.rest().name(), rest, mutable);
        }
        return true;
    }

    private boolean sequence(SeqPat p, Probe probe) {
        Object x = probe.value;
        if (!(x instanceof Vec || x instanceof Lazy || x instanceof Range)) return false;
        var parts = p.items();
        int prefix = 0;
        while (prefix < parts.size() && !(parts.get(prefix) instanceof Rest)) prefix++;
        boolean rest = prefix < parts.size();
        if (match && x instanceof Vec v &&
                (rest ? v.size() < parts.size() - 1 : v.size() != prefix)) return false;
        for (int i = 0; i < prefix; i++) {
            c.mark(p.pos()); // A subpattern moved the mark. This pull is ours.
            Probe item = probe.at(i);
            if (item == null && match) return false;
            if (!walk(parts.get(i), item == null ? new Probe(NIL) : item)) return false;
        }
        c.mark(p.pos());
        if (!rest) return !match || probe.at(prefix) == null;
        String name = ((Rest) parts.get(prefix)).name();
        int suffix = parts.size() - prefix - 1;
        if (suffix == 0) {
            if (!name.equals("_")) c.put(name, probe.tail(prefix), mutable);
            return true;
        }
        int end = prefix;
        while (probe.at(end) != null) end++;
        if (match && end < prefix + suffix) return false;
        if (!name.equals("_")) {
            Vec mid = new Vec();
            for (int i = prefix; i < end - suffix; i++) mid = mid.add(probe.at(i).value);
            c.put(name, mid, mutable);
        }
        for (int j = 0; j < suffix; j++) {
            int i = end - suffix + j;
            if (!walk(parts.get(prefix + j + 1), i < prefix ? new Probe(NIL) : probe.at(i))) return false;
        }
        return true;
    }
}
