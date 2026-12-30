package donner;

import static donner.Scope.*;
import static donner.Values.NIL;

import java.math.BigInteger;
import java.util.Arrays;

/** Calling convention and runtime intrinsics used by generated methods. */
final class Context {
    final Program program;
    Scope scope;
    private final Forward forward;
    private Reservations body;
    boolean installing;
    long pos;

    Context(Program program, Scope scope, Forward forward, long site) {
        this.program = program;
        this.scope = scope;
        this.forward = forward;
        this.pos = site;
    }

    void mark(int offset) {
        if (!program.library) pos = offset;
    }

    Object module(int id, int at) {
        mark(at);
        return Session.current().module(this, id);
    }

    Object constant(int id) { return program.constants[id]; }

    private record State(Scope scope, Reservations body) {}

    Object save() { return new State(scope, body); }
    void restore(Object token) {
        State s = (State) token;
        scope = s.scope;
        body = s.body;
    }

    void reserve(int id) {
        body = id < 0 ? null : new Reservations((Declaration[]) constant(id));
    }

    Cell resolve(String name) {
        Cell c = scope.lookup(name);
        if (c == null && forward != null) c = forward.lookup(name);
        if (c == null) throw new Fault("Name", Messages.unknown(name));
        if (c.initial == null) throw new Fault("Name", "`" + name + "` has no value yet.");
        return c;
    }

    Object read(String name, int at) {
        mark(at);
        return resolve(name).read();
    }

    Object writable(String name, int at) {
        mark(at);
        Cell c = resolve(name);
        if (!c.mutable) throw new Fault("Immutable",
                "Cannot change `" + name + "`. Declare it with `let mut` to allow that.");
        return c;
    }

    Object assign(Object cell, Object value) {
        Session.current().write((Cell) cell, value);
        return value;
    }

    private Object definition(String name, Object value) {
        if (installing && value instanceof Fn f) {
            return program.accelerators.getOrDefault(name, f).labelled(name);
        }
        return value;
    }

    void put(String name, Object value, boolean mutable) {
        value = definition(name, value);
        if (!name.equals("_")) scope = new Scope(scope, name, new Cell(mutable, value));
    }

    Object bind(Object value, int pattern, boolean mutable) {
        Patterns.bind(this, (Ast.Pat) constant(pattern), value, mutable);
        return value;
    }

    void parameter(Object[] args, int i, int pattern, boolean rest) {
        Object value = rest ? Values.Vec.of(Arrays.copyOfRange(args, i, args.length)) : args[i];
        bind(value, pattern, false);
    }

    Object probe(Object value) { return new Patterns.Probe(value); }

    boolean test(Object subject, int id, boolean match) {
        if (!match && subject == NIL) return false;
        var probe = match ? (Patterns.Probe) subject : new Patterns.Probe(subject);
        return Patterns.test(this, (Ast.Pat) constant(id), probe, match);
    }

    Object lambda(int id, int arity, boolean rest, int item, String name, int slot,
                  boolean mutable, int memoSite) {
        Forward chain = body == null ? forward : new Forward(body, item, forward);
        boolean memo = memoSite >= 0;
        boolean self = name != null && (!memo || resolve("memoize") == Services.MEMOIZE);
        Cell cell = self && slot >= 0 ? body.cells[slot] : new Cell(mutable, null);
        Scope captured = self ? new Scope(scope, name, cell) : scope;
        var closure = new Fn.Closure(program, id, captured, chain, self ? name : "<lambda>");
        Object value = Fn.function(closure, arity, rest);
        if (memo) {
            mark(memoSite);
            value = Fn.apply(resolve("memoize").read(), new Object[]{value}, pos);
        }
        if (name != null) {
            value = definition(name, value);
            cell.initial = value;
            scope = new Scope(scope, name, cell);
        }
        return value;
    }

    Object unary(Object x, String op, int at) {
        mark(at);
        if ("!".equals(op)) return !Values.truth(x);
        try {
            return Values.negate(x);
        } catch (Fault fault) {
            throw misused(fault, op, x, null);
        }
    }

    // Operators inside a library function are its private business.
    private Fault misused(Fault fault, String op, Object a, Object b) {
        return program.library ? fault : Values.misused(fault, op, a, b);
    }

    // Small, monomorphic targets keep the common BigInteger operations inlineable.
    // Mixed, decimal and collection overloads share the full operator implementation.
    Object plus(Object a, Object b, int at) {
        if (a instanceof BigInteger x && b instanceof BigInteger y) return x.add(y);
        return binary(a, b, "+", at);
    }

    Object minus(Object a, Object b, int at) {
        if (a instanceof BigInteger x && b instanceof BigInteger y) return x.subtract(y);
        return binary(a, b, "-", at);
    }

    Object times(Object a, Object b, int at) {
        if (a instanceof BigInteger x && b instanceof BigInteger y) return Values.multiply(x, y, at);
        return binary(a, b, "*", at);
    }

    Object equal(Object a, Object b, int at) { return a.equals(b); }
    Object different(Object a, Object b, int at) { return !a.equals(b); }

    private int compare(Object a, Object b, String op, int at) {
        mark(at);
        try {
            return Values.compare(a, b);
        } catch (Fault fault) {
            throw misused(fault, op, a, b);
        }
    }

    Object less(Object a, Object b, int at) { return compare(a, b, "<", at) < 0; }
    Object atMost(Object a, Object b, int at) { return compare(a, b, "<=", at) <= 0; }
    Object greater(Object a, Object b, int at) { return compare(a, b, ">", at) > 0; }
    Object atLeast(Object a, Object b, int at) { return compare(a, b, ">=", at) >= 0; }

    Object binary(Object a, Object b, String op, int at) {
        mark(at);
        try {
            if (">>".equals(op)) return Fn.compose(a, b);
            return Values.binary(op, a, b);
        } catch (Fault fault) {
            throw misused(fault, op, a, b);
        }
    }

    Object get(Object xs, Object key, int at) {
        mark(at);
        try {
            return Values.get(xs, key);
        } catch (Fault fault) {
            if (!program.library && fault.open() && fault.code().equals("Type"))
                fault.say("Cannot look up " + Messages.kind(key) + " in " + Messages.kind(xs) + ".");
            throw fault;
        }
    }

    /** Continue in a segment of the same body, with the partial result as its argument. */
    Object segment(Object state, int id) { return program.execute(id, this, new Object[]{state}); }

    // An explicit return leaves each enclosing segment before the function itself.
    private record Return(Object value) {}
    static Object leave(Object value) { return new Return(value); }
    static boolean returned(Object value) { return value instanceof Return; }
    static Object result(Object value) { return ((Return) value).value; }

    boolean runRange(Object source, int id) {
        if (!(source instanceof Values.Range r) || r.end() == null) return false;
        PackedLoop loop;
        try {
            loop = new PackedLoop(this, r);
            if (loop.count() < 64) return false;
            program.execute(id, this, new Object[]{loop});
        } catch (PackedLoop.Miss | ArithmeticException | Fault miss) {
            return false;
        }
        loop.commit();
        return true;
    }

    Object call(Object f, Object[] args, int at, boolean tail) {
        mark(at);
        return tail ? new Fn.Tail(f, args, pos) : Fn.apply(f, args, pos);
    }

    Object transfer(Object value, boolean isBreak, int at) {
        mark(at);
        if (isBreak) throw new Fn.Break(value, pos);
        throw new Fault("Control", "`return` has no function to leave.");
    }

    static boolean truth(Object x) { return Values.truth(x); }
    static Object bool(Object x) { return Values.truth(x); }
    static boolean present(Object x) { return x != NIL; }
    static Object empty(int kind) {
        return switch (kind) {
            case 1 -> new Values.Bag();
            case 2 -> new Values.Dict();
            default -> new Values.Vec.Builder();
        };
    }

    private static Object add(Object target, Object value) {
        if (target instanceof Values.Bag bag) return bag.add(value);
        ((Values.Vec.Builder) target).add(value);
        return target;
    }

    Object append(Object target, Object value, boolean spread, int at) {
        mark(at);
        if (!spread) return add(target, value);
        if (target instanceof Values.Vec.Builder list && value instanceof Values.Vec more) {
            list.addAll(more);
            return target;
        }
        try {
            for (Object item : Values.items(value)) target = add(target, item);
        } catch (Fault fault) {
            if (!program.library && fault.open() && fault.code().equals("Type"))
                fault.say("Cannot spread " + Messages.kind(value) + ".");
            throw fault;
        }
        return target;
    }

    // The generated array has no other owner after this instruction.
    static Object vector(Object[] values) { return Values.Vec.owned(values); }
    static Object list(Object buffer) { return ((Values.Vec.Builder) buffer).finish(); }
    static Object[] args(Object buffer) { return ((Values.Vec.Builder) buffer).finish().toArray(); }
    Object hash(Object key, int at) {
        mark(at);
        Values.checkHash(key);
        return key;
    }
    static Object putEntry(Object dict, Object key, Object value) {
        return ((Values.Dict) dict).put(key, value);
    }
}
