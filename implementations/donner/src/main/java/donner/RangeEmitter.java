package donner;

import java.lang.classfile.CodeBuilder;
import java.lang.classfile.TypeKind;
import java.lang.constant.ClassDesc;
import java.lang.constant.MethodTypeDesc;
import java.math.BigInteger;
import java.util.*;

import static donner.Ast.*;
import static java.lang.constant.ConstantDescs.*;

/**
 * Lower an effect-free each body to one JVM loop. Build a plan first so
 * unexpected syntax leaves no partial bytecode or local bindings. Every
 * reference to an outer variable is checked at the original call site.
 */
final class RangeEmitter {
    private static final ClassDesc LOOP = ClassDesc.of("donner.PackedLoop");
    private static final ClassDesc TABLE = ClassDesc.of("donner.PackedLoop$Table");
    private static final MethodTypeDesc ARITH = MethodTypeDesc.of(CD_long, CD_long, CD_long);
    private static final class Unsupported extends RuntimeException {}
    private static void require(boolean condition) {
        if (!condition) throw new Unsupported();
    }

    private static final class Slot {
        final boolean table;
        boolean writable;
        int index;
        Slot(boolean table, boolean writable) {
            this.table = table;
            this.writable = writable;
        }
    }

    @FunctionalInterface private interface Code { void emit(CodeBuilder b); }
    private final Map<String, Slot> captures = new LinkedHashMap<>();
    private final Set<String> functions = new LinkedHashSet<>();
    private Map<String, Slot> locals = new HashMap<>();
    private final Slot counter = new Slot(false, false);
    private Code body;
    private int size = 100; // the frame of the loop

    // The loop is one JVM method. Count the most bytes that each part can take.
    private void room(int bytes) {
        size += bytes;
        require(size < 65_536);
    }

    static RangeEmitter plan(Expr rhs) {
        if (!(rhs instanceof Call call && is(call, "each", 1)
                && call.args().getFirst().value() instanceof Lambda lam
                && lam.params().size() == 1 && lam.params().getFirst() instanceof Var index)) return null;
        var plan = new RangeEmitter();
        if (!index.name().equals("_")) plan.locals.put(index.name(), plan.counter);
        try {
            plan.body = plan.statement(lam.body());
            return plan.captures.values().stream().anyMatch(s -> s.writable) ? plan : null;
        } catch (Unsupported ignore) {
            return null;
        }
    }

    private static boolean is(Call call, String name, int arity) {
        return call.callee() instanceof Name n && n.name().equals(name)
                && call.args().size() == arity && call.args().stream().noneMatch(Arg::spread);
    }

    private Slot slot(String name, boolean table, boolean write) {
        Slot slot = locals.get(name);
        if (slot == null) {
            slot = captures.computeIfAbsent(name, _ -> {
                room(32);
                return new Slot(table, false);
            });
            slot.writable |= write;
        } else require(!write || slot.writable);
        require(slot.table == table);
        return slot;
    }

    private void library(String name) {
        require(!locals.containsKey(name));
        if (functions.add(name)) room(10);
    }

    private Code statement(Expr e) {
        if (e instanceof Block block) {
            var outer = locals;
            locals = new HashMap<>(outer);
            List<Code> steps = new ArrayList<>();
            for (var item : block.body().items()) {
                if (item instanceof Let l && l.pattern() instanceof Var var) {
                    Code init = scalar(l.value());
                    var local = new Slot(false, l.mutable());
                    require(!var.name().equals("_"));
                    locals.put(var.name(), local);
                    room(4);
                    steps.add(b -> {
                        local.index = b.allocateLocal(TypeKind.LONG);
                        init.emit(b);
                        b.lstore(local.index);
                    });
                } else steps.add(statement(item));
            }
            locals = outer;
            return b -> { for (Code step : steps) step.emit(b); };
        }
        if (e instanceof If i && i.pattern() == null) {
            return branch(predicate(i.condition()), statement(i.yes()),
                    i.no() == null ? b -> {} : statement(i.no()));
        }
        if (e instanceof Assign a) {
            if (a.value() instanceof Call c && is(c, "assoc", 3)
                    && c.args().get(2).value() instanceof Name target && target.name().equals(a.name())) {
                library("assoc");
                Slot table = slot(a.name(), true, true);
                Code index = scalar(c.args().get(0).value()), value = scalar(c.args().get(1).value());
                room(7);
                return b -> {
                    b.aload(table.index);
                    index.emit(b);
                    value.emit(b);
                    b.invokevirtual(TABLE, "set", MethodTypeDesc.of(CD_void, CD_long, CD_long));
                };
            }
            Slot local = slot(a.name(), false, true);
            Code value = scalar(a.value());
            room(4);
            return b -> { value.emit(b); b.lstore(local.index); };
        }
        throw new Unsupported();
    }

    private Code branch(Code condition, Code yes, Code no) {
        room(16); // A distant label takes a wide jump.
        return b -> {
            var otherwise = b.newLabel();
            var done = b.newLabel();
            condition.emit(b);
            b.ifeq(otherwise);
            yes.emit(b);
            b.goto_(done).labelBinding(otherwise);
            no.emit(b);
            b.labelBinding(done);
        };
    }

    private Code predicate(Expr expr) {
        if (!(expr instanceof Binary e)) throw new Unsupported();
        String op = e.op();
        if (op.equals("||") || op.equals("&&")) {
            Code x = predicate(e.left()), y = predicate(e.right());
            room(1);
            return op.equals("||") ? branch(x, b -> b.iconst_1(), y) : branch(x, y, b -> b.iconst_0());
        }
        require(Set.of("==", "!=", "<", "<=", ">", ">=").contains(op));
        Code x = scalar(e.left()), y = scalar(e.right());
        boolean ordered = !op.equals("==") && !op.equals("!=");
        room(15);
        return b -> {
            x.emit(b);
            if (ordered) b.invokestatic(LOOP, "integer", MethodTypeDesc.of(CD_long, CD_long));
            y.emit(b);
            if (ordered) b.invokestatic(LOOP, "integer", MethodTypeDesc.of(CD_long, CD_long));
            b.lcmp();
            var yes = b.newLabel();
            var end = b.newLabel();
            switch (op) {
                case "==" -> b.ifeq(yes);
                case "!=" -> b.ifne(yes);
                case "<" -> b.iflt(yes);
                case "<=" -> b.ifle(yes);
                case ">" -> b.ifgt(yes);
                case ">=" -> b.ifge(yes);
            }
            b.iconst_0().goto_(end).labelBinding(yes).iconst_1().labelBinding(end);
        };
    }

    private Code scalar(Expr expr) {
        if (expr instanceof Name n) {
            var s = slot(n.name(), false, false);
            room(4);
            return b -> b.lload(s.index);
        }
        if (expr instanceof Lit l && PackedLoop.fits(l.value())) {
            long value = PackedLoop.word(l.value());
            room(3);
            return b -> b.loadConstant(value);
        }
        if (expr instanceof Block block && block.body().items().size() == 1)
            return scalar(block.body().items().getFirst());
        if (expr instanceof If i && i.pattern() == null && i.no() != null)
            return branch(predicate(i.condition()), scalar(i.yes()), scalar(i.no()));
        if (expr instanceof Index i && i.receiver() instanceof Name n) {
            Slot table = slot(n.name(), true, false);
            Code index = scalar(i.key());
            room(7);
            return b -> {
                b.aload(table.index);
                index.emit(b);
                b.invokevirtual(TABLE, "get", MethodTypeDesc.of(CD_long, CD_long));
            };
        }
        if (expr instanceof Binary e) {
            if (e.op().equals("|>")) return follow(e);
            String method = switch (e.op()) {
                case "+" -> "add";
                case "-" -> "sub";
                case "*" -> "mul";
                case "%" -> "mod";
                case "/" -> "div";
                case "??" -> "orElse";
                default -> throw new Unsupported();
            };
            Code x = scalar(e.left()), y = scalar(e.right());
            room(3);
            // Both operands are pure. A failed speculative read on the
            // unused side of ?? takes the ordinary short-circuit path.
            return b -> { x.emit(b); y.emit(b); b.invokestatic(LOOP, method, ARITH); };
        }
        throw new Unsupported();
    }

    // iterate(|k| table[k], start) |> get(n) traverses n successor links.
    private Code follow(Binary e) {
        if (!(e.left() instanceof Call iter && is(iter, "iterate", 2)
                && iter.args().getFirst().value() instanceof Lambda f && f.params().size() == 1
                && f.params().getFirst() instanceof Var p && !p.name().equals("_")
                && f.body() instanceof Index i && i.key() instanceof Name k && p.name().equals(k.name())
                && i.receiver() instanceof Name n && !n.name().equals(p.name())
                && e.right() instanceof Call get && is(get, "get", 1)
                && get.args().getFirst().value() instanceof Lit l && l.value() instanceof BigInteger count
                && count.signum() >= 0 && count.bitLength() < 16)) throw new Unsupported();
        library("iterate");
        library("get");
        Slot table = slot(n.name(), true, false);
        Code seed = scalar(iter.args().get(1).value());
        room(10);
        return b -> {
            b.aload(table.index);
            seed.emit(b);
            b.loadConstant(count.intValue());
            b.invokevirtual(TABLE, "follow", MethodTypeDesc.of(CD_long, CD_long, CD_int));
        };
    }

    void emit(CodeBuilder b) {
        int loop = b.allocateLocal(TypeKind.REFERENCE);
        b.aload(1).iconst_0().aaload().checkcast(LOOP).astore(loop);
        for (String fn : functions)
            b.aload(loop).loadConstant(fn).invokevirtual(LOOP, "requireStandard", MethodTypeDesc.of(CD_void, CD_String));
        for (var capture : captures.entrySet()) {
            var s = capture.getValue();
            b.aload(loop).loadConstant(capture.getKey()).loadConstant(s.writable ? 1 : 0);
            s.index = b.allocateLocal(s.table ? TypeKind.REFERENCE : TypeKind.LONG);
            if (s.table)
                b.invokevirtual(LOOP, "table", MethodTypeDesc.of(TABLE, CD_String, CD_boolean)).astore(s.index);
            else b.invokevirtual(LOOP, "scalar", MethodTypeDesc.of(CD_long, CD_String, CD_boolean)).lstore(s.index);
        }
        counter.index = b.allocateLocal(TypeKind.LONG);
        int step = b.allocateLocal(TypeKind.LONG), count = b.allocateLocal(TypeKind.INT);
        b.aload(loop).invokevirtual(LOOP, "start", MethodTypeDesc.of(CD_long)).lstore(counter.index)
                .aload(loop).invokevirtual(LOOP, "step", MethodTypeDesc.of(CD_long)).lstore(step)
                .aload(loop).invokevirtual(LOOP, "count", MethodTypeDesc.of(CD_int)).istore(count);
        var top = b.newBoundLabel();
        body.emit(b);
        b.lload(counter.index).lload(step).ladd().lstore(counter.index)
                .iinc(count, -1).iload(count).ifne(top);
        for (var capture : captures.entrySet()) {
            var s = capture.getValue();
            if (!s.writable) continue;
            b.aload(loop).loadConstant(capture.getKey());
            if (s.table)
                b.aload(s.index).invokevirtual(LOOP, "publish", MethodTypeDesc.of(CD_void, CD_String, TABLE));
            else b.lload(s.index).invokevirtual(LOOP, "store", MethodTypeDesc.of(CD_void, CD_String, CD_long));
        }
        b.aconst_null().areturn();
    }
}
