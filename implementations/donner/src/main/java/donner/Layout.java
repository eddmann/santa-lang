package donner;

import static donner.Ast.*;

import java.math.BigInteger;
import java.util.ArrayList;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Decide what a JVM method holds. A method body is limited to 65,535 bytes, so
 * a large literal, match or script must continue in further methods. Costs are
 * rough upper bounds in bytes. Constant collections are folded to one value.
 */
final class Layout {
    /** Lower it with -Ddonner.segment=N to exercise the splitting on small programs. */
    static final int LIMIT = Integer.getInteger("donner.segment", 16_000);
    private static final int CALL = 48, UNIT = 48;

    /** The code of an expression in its own method, without the parts that moved out.
     * It is whole if none did. Constant is null unless the value is known. */
    record Shape(long cost, boolean whole, boolean returns, Object constant) {}

    private final Map<Expr, Shape> shapes = new IdentityHashMap<>();
    private final Set<Expr> outlined = Collections.newSetFromMap(new IdentityHashMap<>());

    /** True if a parent decided to give this expression a method of its own. */
    boolean outlined(Expr e) { return outlined.contains(e); }

    Shape of(Expr e) {
        if (e instanceof Lit l) return new Shape(16, true, false, l.value());
        Shape shape = shapes.get(e);
        if (shape == null) shapes.put(e, shape = measure(e));
        return shape;
    }

    private Shape measure(Expr e) {
        Object constant = constant(e);
        if (constant != null) return new Shape(16, true, false, constant);
        List<Expr> single = operands(e);
        var units = units(e);
        long many = units.ends[units.size()];
        boolean whole = many <= LIMIT;
        long cost = 64 + (whole ? many : 2 * CALL);
        boolean returns = e instanceof Transfer t && t.kind().equals("return");
        for (Expr child : single) {
            Shape s = of(child);
            cost += s.cost;
            whole &= s.whole;
            returns |= s.returns;
        }
        for (var unit : units.parts) for (Expr child : unit) whole &= of(child).whole;
        returns |= units.returns(0, units.size());
        // Only a handful of small operands stay once the larger ones are cut.
        if (cost > LIMIT) for (Expr child : single) {
            long size = of(child).cost;
            if (size > LIMIT / 8 && size > CALL && outlined.add(child)) {
                cost += CALL - size;
                whole = false;
            }
        }
        return new Shape(cost, whole, returns, null);
    }

    /** The repeated parts of an expression, which can be divided at any index. */
    final class Units {
        private final List<List<Expr>> parts;
        private final long[] ends;

        private Units(List<List<Expr>> parts) {
            this.parts = parts;
            ends = new long[parts.size() + 1];
            for (int i = 0; i < parts.size(); i++) {
                long cost = UNIT;
                for (Expr part : parts.get(i)) cost += of(part).cost;
                ends[i + 1] = ends[i] + cost;
            }
        }

        int size() { return parts.size(); }

        boolean fits(int lo, int hi) { return hi - lo <= 1 || ends[hi] - ends[lo] <= LIMIT; }

        boolean returns(int lo, int hi) {
            for (var unit : parts.subList(lo, hi))
                for (Expr part : unit) if (of(part).returns) return true;
            return false;
        }
    }

    // A function literal is only a reference here. Its body has its own layout.
    private static List<Expr> operands(Expr e) {
        return switch (e) {
            case Unary u -> List.of(u.value());
            case Transfer t -> List.of(t.value());
            case Assign a -> List.of(a.value());
            case Let l -> Bytecode.function(l) == null ? List.of(l.value()) : List.of();
            case Binary b -> b.right() == null ? List.of(b.left()) : List.of(b.left(), b.right());
            case Backtick b -> List.of(b.left(), b.right());
            case Index i -> List.of(i.receiver(), i.key());
            case Call c -> List.of(c.callee());
            case If i -> i.no() == null ? List.of(i.condition(), i.yes()) : List.of(i.condition(), i.yes(), i.no());
            case Match m -> List.of(m.subject());
            default -> List.of();
        };
    }

    Units units(Expr e) {
        return switch (e) {
            case Block b -> statements(b.body().items());
            case Call c -> arguments(c.args());
            case Elements es -> arguments(es.items());
            case Dict d -> new Units(d.entries().stream().map(x -> List.of(x.key(), x.value())).toList());
            case Match m -> new Units(m.arms().stream().map(a -> a.guard() == null
                    ? List.<Expr>of(a.body()) : List.of(a.guard(), a.body())).toList());
            default -> new Units(List.of());
        };
    }

    Units arguments(List<Arg> args) {
        return new Units(args.stream().map(a -> List.of(a.value())).toList());
    }

    Units statements(List<Expr> items) { return new Units(items.stream().map(List::of).toList()); }

    // Leave anything that fails, such as an unhashable key, to run time.
    private Object constant(Expr e) {
        try {
            switch (e) {
                case Unary(_, String op, Lit(_, Object x)) when op.equals("-")
                        && (x instanceof BigInteger || x instanceof Double) -> { return Values.negate(x); }
                case Elements es -> {
                    var values = new ArrayList<Object>();
                    for (Arg item : es.items()) {
                        Object value = item.spread() ? null : of(item.value()).constant;
                        if (value == null) return null;
                        values.add(value);
                    }
                    if (!es.set()) return Values.Vec.from(values);
                    var bag = new Values.Bag();
                    for (Object value : values) bag = bag.add(value);
                    return bag;
                }
                case Dict d -> {
                    var dict = new Values.Dict();
                    for (Entry entry : d.entries()) {
                        Object key = of(entry.key()).constant, value = of(entry.value()).constant;
                        if (key == null || value == null) return null;
                        dict = dict.put(key, value);
                    }
                    return dict;
                }
                default -> { return null; }
            }
        } catch (Fault atRunTime) {
            return null;
        }
    }
}
