package donner;

import donner.Values.Vec;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.function.Function;

/** A function has identity and a remaining shape. Null in an argument vector is a hole. */
public final class Fn {
    @FunctionalInterface interface Native {
        Object invoke(long site, Object[] args);
    }

    record Closure(Program program, int id, Scope scope, Scope.Forward forward, String name) {}
    record Tail(Object callee, Object[] args, long site) {}
    private record MemoWrite(Fn memo, Vec key, MemoWrite next) {}

    static final class Break extends Fault {
        final Object value;
        Break(Object value, long site) { super("Control", site); this.value = value; }
    }

    private final int min, max;
    private final Native nativeBody;
    private final Closure closure;
    private final Object[] stored;
    private final Fn target;
    private int label, preset; // preset counts arguments that a library definition stored
    private static final Object[] EMPTY = {};
    static final Fn BREAKABLE = new Fn(1, 1, null, null, null, null);

    // A call from the program into the library adds the public name of the
    // callee to its site. The site then passes through callbacks and streams,
    // so a failure in any of them can name the function that the program used.
    // Operators have negative labels. They describe their own failures.
    private static final Map<String, Integer> LABELS = new HashMap<>();
    private static final List<String> NAMES = new ArrayList<>(List.of("?"));

    private static synchronized int intern(String name) {
        return LABELS.computeIfAbsent(name, key -> {
            NAMES.add(key);
            return NAMES.size() - 1;
        });
    }

    static synchronized String name(int label) { return NAMES.get(Math.abs(label)); }
    static int label(long site) { return (int) (site >>> 32); }

    /** Give a definition of the library or the host its public name. */
    Fn labelled(String name) {
        label = intern(name);
        if (stored != null) preset = (int) Arrays.stream(stored).filter(Objects::nonNull).count();
        return this;
    }

    Fn operator(String name) {
        label = -intern(name);
        return this;
    }

    private String name() {
        if (label != 0) return name(label);
        if (stored != null || nativeBody == null && closure == null && target != null) return target.name();
        return closure == null || closure.name.equals("<lambda>") ? null : closure.name;
    }

    private Fn(int min, int max, Native nativeBody, Closure closure, Object[] stored, Fn target) {
        this.min = min;
        this.max = max;
        this.nativeBody = nativeBody;
        this.closure = closure;
        this.stored = stored;
        this.target = target;
    }

    public static Fn of(int min, int max, Function<Object[], Object> body) {
        return service(min, max, (_, args) -> body.apply(args));
    }

    static Fn service(int min, int max, Native body) {
        return new Fn(min, max, body, null, null, null);
    }

    static Fn function(Closure closure, int arity, boolean rest) {
        return new Fn(arity, rest ? Integer.MAX_VALUE : arity, null, closure, null, null);
    }

    static Fn require(Object x) {
        if (x instanceof Fn fn) return fn;
        throw new Fault("Type");
    }

    private static Fn callable(Object x, long site) {
        if (x instanceof Fn fn) return fn;
        throw label(site) == 0 ? new Fault("Type", "Cannot call " + Messages.kind(x) + ".") : new Fault("Type");
    }

    static Fn compose(Object left, Object right) {
        Fn f = require(left), g = require(right);
        return service(f.min, f.max, (site, args) ->
                new Tail(g, new Object[]{apply(f, args, site)}, site));
    }

    static Fn memoize(Object value) {
        var f = require(value);
        return new Fn(f.min, f.max, null, null, null, f);
    }

    private Object[] fill(Object[] actual) {
        int extra = Math.max(0, actual.length - min);
        Object[] args = Arrays.copyOf(stored, stored.length + extra);
        int j = 0;
        for (int i = 0; i < args.length && j < actual.length; i++) {
            if (args[i] == null) args[i] = actual[j++];
        }
        return args;
    }

    // Only non-tail calls start a new dispatch loop. A memo write is pending work
    // but requires no Java stack frame. Break discards writes inside its handler.
    static Object apply(Object callee, Object[] args, long site) {
        return dispatch(callee, args, site, null);
    }

    private static Object dispatch(Object callee, Object[] args, long site, String name) {
        Context current = null;
        MemoWrite pending = null, handler = null;
        boolean catchesBreak = false;
        long entered = 0;
        Object[] given = EMPTY;
        Object result;
        try {
            while (true) {
                current = null;
                Fn f = callable(callee, site);
                if (args.length > f.max) throw new Fault("Arity", Messages.excess(f.name(), f.max, args.length));
                int label = f.label, preset = f.preset;
                if (f.stored != null) {
                    args = f.fill(args);
                    f = f.target;
                }
                int holes = Math.max(0, f.min - args.length);
                for (Object a : args) if (a == null) holes++;
                if (holes != 0) {
                    if (args.length < f.min) args = Arrays.copyOf(args, f.min);
                    int remaining = f.max == Integer.MAX_VALUE ? f.max : holes + f.max - args.length;
                    Fn partial = new Fn(holes, remaining, null, null, args, f);
                    partial.label = label;
                    partial.preset = preset;
                    result = partial;
                    break;
                }
                if (label > 0 && label(site) == 0 && (f != BREAKABLE || !(args[0] instanceof Fn))) {
                    given = preset == 0 ? args : Arrays.copyOfRange(args, preset, args.length);
                    site = entered = (long) label << 32 | site;
                }
                if (f.closure != null) {
                    Closure cl = f.closure;
                    if (!cl.program.library) name = cl.name;
                    current = new Context(cl.program, cl.scope, cl.forward, cl.program.library ? site : (int) site);
                    result = cl.program.execute(cl.id, current, args);
                } else if (f.nativeBody != null) {
                    result = f.nativeBody.invoke(site, args);
                } else if (f == BREAKABLE) {
                    require(args[0]);
                    catchesBreak = true;
                    handler = pending;
                    callee = args[0];
                    args = EMPTY;
                    continue;
                } else {
                    Vec key = Vec.of(args);
                    Values.checkHash(key);
                    result = Session.current().cache(f).get(key);
                    if (result != null) break;
                    pending = new MemoWrite(f, key, pending);
                    callee = f.target;
                    continue;
                }
                if (!(result instanceof Tail t)) break;
                callee = t.callee;
                args = t.args;
                site = t.site;
            }
        } catch (Fault | StackOverflowError | OutOfMemoryError | ArithmeticException error) {
            // BigInteger reports an unrepresentable magnitude as an arithmetic error.
            if (error instanceof Break b && catchesBreak) {
                result = b.value;
                pending = handler;
            } else {
                long pos = current == null ? site : current.pos;
                throw Fault.of(error).at(pos).given(entered, given).frame(name, pos);
            }
        }
        for (; pending != null; pending = pending.next) {
            Session.current().cache(pending.memo).put(pending.key, result);
        }
        return result;
    }

    /** Reuse only a nonescaping call frame and the exact-arity argument
     * vector of a compiled closure. The lexical slots and forward declarations
     * are restored or rebuilt on each call, including for escaping closures.
     * Partial, memoized, variadic and host callbacks keep the normal path. */
    static final class Callback {
        private final Fn fn;
        private final long site;
        private final Object[] args;
        private final Context context;
        private final Object initial;

        Callback(Fn fn, int arity, long site) {
            this.fn = fn;
            this.site = site;
            Closure cl = fn.closure;
            if (cl == null || fn.min != arity || fn.max != arity) {
                context = null;
                args = null;
                initial = null;
            } else {
                context = new Context(cl.program, cl.scope, cl.forward, site);
                initial = context.save();
                args = new Object[arity];
            }
        }

        Object invoke(Object x) {
            if (context == null) return apply(fn, new Object[]{x}, site);
            args[0] = x;
            return run();
        }

        Object invoke(Object x, Object y) {
            if (context == null) return apply(fn, new Object[]{x, y}, site);
            args[0] = x;
            args[1] = y;
            return run();
        }

        private Object run() {
            Closure cl = fn.closure;
            String name = cl.program.library ? null : cl.name;
            context.restore(initial);
            context.pos = cl.program.library ? site : (int) site;
            Object result;
            try {
                result = cl.program.execute(cl.id, context, args);
            } catch (Fault | StackOverflowError | OutOfMemoryError | ArithmeticException error) {
                throw Fault.of(error).at(context.pos).frame(name, context.pos);
            }
            return result instanceof Tail t ? dispatch(t.callee, t.args, t.site, name) : result;
        }
    }
}
