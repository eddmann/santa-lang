package donner;

import static donner.Ast.*;
import static java.lang.constant.ConstantDescs.CD_Object;

import java.lang.classfile.ClassBuilder;
import java.lang.classfile.ClassFile;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.Label;
import java.lang.classfile.TypeKind;
import java.lang.constant.ClassDesc;
import java.lang.constant.MethodTypeDesc;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;

/** Lower an expanded program to JVM methods. Branches and early returns use
 * JVM control flow. Each expression leaves exactly one reference on the stack. */
final class Bytecode {
    private static final ClassDesc CONTEXT = Context.class.describeConstable().orElseThrow();
    private static final MethodTypeDesc ENTRY = MethodTypeDesc.of(CD_Object, CONTEXT, CD_Object.arrayType());
    private record Intrinsic(MethodTypeDesc type, boolean isStatic) {}
    private static final Map<String, Intrinsic> INTRINSICS = new HashMap<>();
    static {
        for (Method m : Context.class.getDeclaredMethods()) {
            var type = MethodTypeDesc.ofDescriptor(descriptor(m));
            INTRINSICS.put(m.getName(), new Intrinsic(type, Modifier.isStatic(m.getModifiers())));
        }
    }

    private static final ClassDesc COMPILED = ClassDesc.of("donner.Compiled");
    // A class has 65,535 constant pool entries. No method can use the other half.
    private static final int POOL = 32_768;

    private record Generated(int pos, Consumer<CodeBuilder> code) {}

    private final List<Object> constants = new ArrayList<>();
    private final List<Generated> methods = new ArrayList<>();
    private final Layout layout = new Layout();
    private int current;

    private final Modules modules;
    private final Map<Body, Integer> moduleMethods = new IdentityHashMap<>();

    Bytecode(boolean core) { modules = new Modules(core); }

    Program compile(String source, Path path, boolean library) {
        List<Section> sections = new ArrayList<>();
        try {
            suite(modules.parse(source, path), 0, sections);
            // Emitting a method can add the methods it refers to.
            var classes = new ArrayList<Program.Unit>();
            while (current < methods.size()) {
                int first = current;
                byte[] bytes = build(first);
                classes.add(new Program.Unit(bytes, current - first));
            }
            return new Program(classes, constants.toArray(), List.copyOf(sections), library,
                    List.copyOf(modules.sources));
        } catch (StackOverflowError | OutOfMemoryError exhausted) {
            throw limit(current < methods.size() ? methods.get(current).pos : 0);
        }
    }

    private byte[] build(int first) {
        try {
            return ClassFile.of().build(COMPILED, builder -> {
                do add(builder, current++);
                while (current < methods.size() && builder.constantPool().size() < POOL);
            });
        } catch (IllegalArgumentException tooLarge) {
            // The JDK reports a violated class file limit after the last method
            // of the class. Build each one alone to find the source at fault.
            for (int i = first; i < current; i++) {
                int id = i;
                try {
                    ClassFile.of().build(COMPILED, builder -> add(builder, id));
                } catch (IllegalArgumentException found) {
                    throw limit(methods.get(i).pos);
                }
            }
            throw limit(methods.get(first).pos);
        }
    }

    private void add(ClassBuilder builder, int id) {
        builder.withMethodBody("body" + id, ENTRY, ClassFile.ACC_STATIC, methods.get(id).code);
    }

    private Fault limit(int pos) {
        var fault = new Fault("Resource", pos);
        fault.sources = modules.sources;
        return fault;
    }

    private int constant(Object value) {
        int id = constants.size();
        constants.add(value);
        return id;
    }

    private int suite(Body items, int pos, List<Section> children) {
        int id = methods.size();
        methods.add(new Generated(pos, b -> {
            new MethodEmitter(b, false, false).body(items, false);
            b.areturn();
        }));
        for (Expr e : items.items()) {
            if (e instanceof Ast.Section s) register(s, children);
        }
        return id;
    }

    private void register(Ast.Section s, List<Section> out) {
        List<Section> children = new ArrayList<>();
        boolean block = s.suite() instanceof Block;
        int id = suite(block ? ((Block) s.suite()).body() : new Body(List.of(s.suite())), s.pos(), children);
        out.add(new Section(s.name(), s.attribute(), s.pos(), block, List.copyOf(children), id));
    }

    static Lambda function(Let l) {
        if (!(l.pattern() instanceof Var v) || v.name().equals("_")) return null;
        if (l.value() instanceof Lambda lam) return lam;
        if (l.value() instanceof Call call && call.callee() instanceof Name n && n.name().equals("memoize")
                && call.args().size() == 1 && !call.args().getFirst().spread()
                && call.args().getFirst().value() instanceof Lambda lam) return lam;
        return null;
    }

    private static void names(Pat p, Consumer<String> add) {
        switch (p) {
            case Var v -> add.accept(v.name());
            case Rest r -> add.accept(r.name());
            case Tag t -> names(t.inner(), add);
            case SeqPat s -> s.items().forEach(child -> names(child, add));
            case DictPat d -> {
                d.fields().forEach(f -> names(f.pattern(), add));
                if (d.rest() != null) names(d.rest(), add);
            }
            default -> {}
        }
    }

    // Blocks can use JVM locals if no closures, assignments or pattern
    // environments need to observe those locations. Only direct statements
    // introduce a local, and the initializer sees the previous binding.
    private static boolean simpleStatement(Expr e) {
        return e instanceof Let l
                ? !l.mutable() && l.pattern() instanceof Var && simple(l.value())
                : simple(e);
    }

    private static boolean simple(Expr e) {
        return switch (e) {
            case null -> true;
            case Lit _, Name _, Operator _, Hole _, Import _ -> true;
            case Unary u -> simple(u.value());
            case Binary b -> simple(b.left()) && simple(b.right());
            case Index i -> simple(i.receiver()) && simple(i.key());
            case Transfer t -> simple(t.value());
            case Block b -> b.body().items().stream().allMatch(Bytecode::simpleStatement);
            case If i -> i.pattern() == null && simple(i.condition()) && simple(i.yes()) && simple(i.no());
            case Backtick t -> simple(t.left()) && simple(t.right());
            case Call c -> simple(c.callee()) && c.args().stream().allMatch(a -> simple(a.value()));
            case Elements a -> a.items().stream().allMatch(x -> simple(x.value()));
            case Ast.Dict d -> d.entries().stream().allMatch(x -> simple(x.key()) && simple(x.value()));
            default -> false;
        };
    }

    private final class MethodEmitter {
        private final CodeBuilder b;
        private final boolean userFunction;
        private final boolean segment; // continues the method that called it
        private int item = -1;
        private Map<String, Integer> parameters;
        private String self;
        private Label entry;
        private int[] arguments;
        private Map<String, Integer> locals = Map.of();

        MethodEmitter(CodeBuilder b, boolean userFunction, boolean segment) {
            this.b = b;
            this.userFunction = userFunction;
            this.segment = segment;
        }

        private void op(String intrinsic) {
            Intrinsic target = INTRINSICS.get(intrinsic);
            if (target.isStatic) b.invokestatic(CONTEXT, intrinsic, target.type);
            else b.invokevirtual(CONTEXT, intrinsic, target.type);
        }

        private int local() { return b.allocateLocal(TypeKind.REFERENCE); }

        private int save() {
            int slot = local();
            b.aload(0);
            op("save");
            b.astore(slot);
            return slot;
        }

        private void restore(int slot) {
            b.aload(0).aload(slot);
            op("restore");
        }

        private void literal(Object value) {
            b.aload(0).loadConstant(constant(value));
            op("constant");
        }

        // Continue in a method that shares this Context. It replaces the object
        // on top of the stack by its result. The caller must act on a return.
        private void segment(int pos, boolean returns, Consumer<MethodEmitter> code) {
            int id = methods.size(), at = item;
            methods.add(new Generated(pos, builder -> {
                var m = new MethodEmitter(builder, userFunction, true);
                m.item = at;
                code.accept(m);
                builder.areturn();
            }));
            b.aload(0).swap().loadConstant(id);
            op("segment");
            if (!returns || !userFunction) return;
            var resume = b.newLabel();
            b.dup();
            op("returned");
            b.ifeq(resume);
            if (!segment) op("result");
            b.areturn().labelBinding(resume);
        }

        private void state() { b.aload(1).iconst_0().aaload(); }

        private void body(Body body, boolean tail) {
            int saved = item;
            var declarations = new ArrayList<Scope.Declaration>();
            var items = body.items().stream().filter(e -> !(e instanceof Ast.Section)).toList();
            int[] slots = new int[items.size()];
            for (int i = 0; i < items.size(); i++) {
                Expr e = items.get(i);
                if (parameters == null && e instanceof Let l) {
                    int index = i;
                    slots[i] = declarations.size();
                    boolean function = function(l) != null;
                    names(l.pattern(), name -> declarations.add(
                            new Scope.Declaration(name, index, function, l.mutable())));
                }
            }
            int plan = declarations.isEmpty() ? -1 : constant(declarations.toArray(Scope.Declaration[]::new));
            if (parameters == null) {
                b.aload(0).loadConstant(plan);
                op("reserve");
            }
            if (items.isEmpty()) literal(Values.NIL);
            else statements(items, slots, layout.statements(items), 0, items.size(), tail);
            item = saved;
        }

        private void statements(List<Expr> items, int[] slots, Layout.Units units, int lo, int hi, boolean tail) {
            if (units.fits(lo, hi)) {
                for (int i = lo; i < hi; i++) {
                    if (i > lo) b.pop();
                    item = i;
                    Expr e = items.get(i);
                    if (e instanceof Let l) declaration(l, slots[i]);
                    else expr(e, tail && i == items.size() - 1);
                }
                return;
            }
            halves(lo, hi, (from, to) -> {
                if (from > lo) b.pop();
                b.aconst_null();
                segment(items.get(from).pos(), units.returns(from, to),
                        m -> m.statements(items, slots, units, from, to, tail));
            });
        }

        private void declaration(Let l, int slot) {
            if (parameters != null && l.pattern() instanceof Var v) {
                expr(l.value(), false);
                if (!v.name().equals("_")) {
                    int index = local();
                    b.dup().astore(index);
                    locals.put(v.name(), index);
                }
                return;
            }
            Lambda lam = function(l);
            if (lam != null) {
                lambda(lam, ((Var) l.pattern()).name(), slot, l.mutable(),
                        l.value() instanceof Call call ? call.pos() : -1);
            } else {
                b.aload(0);
                expr(l.value(), false);
                b.loadConstant(constant(l.pattern())).loadConstant(l.mutable() ? 1 : 0);
                op("bind");
            }
        }

        private void lambda(Lambda lam, String name, int slot, boolean mutable, int memo) {
            int id = methods.size();
            List<Pat> params = lam.params();
            boolean rest = !params.isEmpty() && params.getLast() instanceof Rest;
            methods.add(new Generated(lam.pos(), code -> {
                MethodEmitter m = new MethodEmitter(code, true, false);
                if (params.stream().allMatch(Var.class::isInstance) && simple(lam.body())
                        && layout.of(lam.body()).whole()) {
                    m.parameters = new HashMap<>();
                }
                for (int i = 0; i < params.size(); i++) {
                    Pat p = params.get(i);
                    if (m.parameters != null) {
                        m.parameters.put(((Var) p).name(), i);
                        continue;
                    }
                    code.aload(0).aload(1).loadConstant(i).loadConstant(constant(p))
                            .loadConstant(p instanceof Rest ? 1 : 0);
                    m.op("parameter");
                }
                if (m.parameters != null && name != null && !mutable && memo < 0
                        && !m.parameters.containsKey(name)) {
                    m.self = name;
                    m.arguments = new int[params.size()];
                    for (int i = 0; i < params.size(); i++) {
                        int arg = m.local();
                        m.arguments[i] = arg;
                        code.aload(1).loadConstant(i).aaload().astore(arg);
                    }
                    m.entry = code.newBoundLabel();
                }
                m.expr(lam.body(), true);
                code.areturn();
            }));
            b.aload(0).loadConstant(id).loadConstant(params.size() - (rest ? 1 : 0))
                    .loadConstant(rest ? 1 : 0).loadConstant(item);
            if (name == null) b.aconst_null();
            else b.loadConstant(name);
            b.loadConstant(slot).loadConstant(mutable ? 1 : 0).loadConstant(memo);
            op("lambda");
        }

        private void expr(Expr e, boolean tail) {
            var shape = layout.of(e);
            if (shape.constant() != null) {
                literal(shape.constant());
            } else if (layout.outlined(e)) {
                b.aconst_null();
                segment(e.pos(), shape.returns(), m -> m.inline(e, tail));
            } else inline(e, tail);
        }

        private void inline(Expr e, boolean tail) {
            switch (e) {
                case Lit l -> literal(l.value());
                case Import site -> {
                    Body target = modules.targets.get(site);
                    int id = moduleMethods.computeIfAbsent(target, body -> suite(body, site.pos(), new ArrayList<>()));
                    b.aload(0).loadConstant(id).loadConstant(site.pos());
                    op("module");
                }
                case Hole ignored -> b.aconst_null();
                case Operator o -> read(o.op(), o.pos());
                case Name n -> read(n.name(), n.pos());
                case Ast.Section s -> throw new Fault("Section", s.pos()).say(Messages.misplaced(s.name()));
                case Transfer t -> {
                    boolean isBreak = t.kind().equals("break");
                    if (!isBreak && userFunction) {
                        // An explicit return can occur inside a larger expression
                        // whose operands are still on the stack. Use ordinary dispatch.
                        String saved = self;
                        self = null;
                        expr(t.value(), true);
                        self = saved;
                        if (segment) op("leave");
                        b.areturn();
                    } else {
                        b.aload(0);
                        expr(t.value(), false);
                        b.loadConstant(isBreak ? 1 : 0).loadConstant(t.pos());
                        op("transfer");
                    }
                }
                case Let l -> declaration(l, -1);
                case Assign a -> {
                    b.aload(0).aload(0).loadConstant(a.name()).loadConstant(a.pos());
                    op("writable");
                    expr(a.value(), false);
                    op("assign");
                }
                case Block block -> {
                    int token = parameters == null ? save() : -1;
                    var outer = locals;
                    if (parameters != null) locals = new HashMap<>(outer);
                    body(block.body(), tail);
                    locals = outer;
                    if (token >= 0) restore(token);
                }
                case Unary u -> {
                    b.aload(0);
                    expr(u.value(), false);
                    b.loadConstant(u.op()).loadConstant(u.pos());
                    op("unary");
                }
                case Binary binary -> binary(binary, tail);
                case Backtick t -> {
                    int x = local();
                    expr(t.left(), false);
                    b.astore(x).aload(0);
                    expr(t.function(), false);
                    b.iconst_2().anewarray(CD_Object).dup().iconst_0().aload(x).aastore().dup().iconst_1();
                    expr(t.right(), false);
                    b.aastore();
                    call(t.pos(), tail);
                }
                case Index i -> {
                    b.aload(0);
                    expr(i.receiver(), false);
                    expr(i.key(), false);
                    b.loadConstant(i.pos());
                    op("get");
                }
                case Call c -> {
                    // Unshadowed, immutable self-call with exact arguments. No
                    // environment escapes this body. Evaluate every argument
                    // against the old locals before replacing any of them.
                    if (tail && self != null && c.callee() instanceof Name n && self.equals(n.name())
                            && !locals.containsKey(self) && c.args().size() == arguments.length
                            && c.args().stream().noneMatch(a -> a.spread() || a.value() instanceof Hole)) {
                        for (Arg arg : c.args()) expr(arg.value(), false);
                        for (int i = arguments.length - 1; i >= 0; i--) b.astore(arguments[i]);
                        b.aload(0).loadConstant(c.pos());
                        op("mark");
                        b.goto_(entry);
                        return;
                    }
                    b.aload(0);
                    expr(c.callee(), false);
                    if (c.args().stream().anyMatch(Arg::spread)) {
                        elements(c.args(), false);
                        op("args");
                    } else array(c.args());
                    call(c.pos(), tail);
                }
                case Elements es -> {
                    if (!es.set() && es.items().stream().noneMatch(Arg::spread)) {
                        array(es.items());
                        op("vector");
                    } else {
                        elements(es.items(), es.set());
                        if (!es.set()) op("list");
                    }
                }
                case Ast.Dict d -> {
                    b.iconst_2();
                    op("empty");
                    entries(d.entries(), layout.units(d), 0, d.entries().size());
                }
                case Lambda l -> lambda(l, null, -1, false, -1);
                case If branch -> branch(branch, tail);
                case Match m -> match(m, tail);
            }
        }

        private void array(List<Arg> args) {
            b.loadConstant(args.size()).anewarray(CD_Object);
            fill(args, layout.arguments(args), 0, args.size());
        }

        private void fill(List<Arg> args, Layout.Units units, int lo, int hi) {
            if (units.fits(lo, hi)) {
                for (int i = lo; i < hi; i++) {
                    b.dup().loadConstant(i);
                    expr(args.get(i).value(), false);
                    b.aastore();
                }
                return;
            }
            halves(lo, hi, (from, to) -> {
                segment(args.get(from).pos(), units.returns(from, to), m -> {
                    m.state();
                    m.b.checkcast(CD_Object.arrayType());
                    m.fill(args, units, from, to);
                });
                b.checkcast(CD_Object.arrayType());
            });
        }

        @FunctionalInterface private interface Span { void emit(int from, int to); }

        private static void halves(int lo, int hi, Span code) {
            int mid = (lo + hi) >>> 1;
            code.emit(lo, mid);
            code.emit(mid, hi);
        }

        private void entries(List<Entry> entries, Layout.Units units, int lo, int hi) {
            if (units.fits(lo, hi)) {
                for (Entry entry : entries.subList(lo, hi)) {
                    b.aload(0);
                    expr(entry.key(), false);
                    b.loadConstant(entry.pos());
                    op("hash");
                    expr(entry.value(), false);
                    op("putEntry");
                }
                return;
            }
            halves(lo, hi, (from, to) -> segment(entries.get(from).pos(), units.returns(from, to), m -> {
                m.state();
                m.entries(entries, units, from, to);
            }));
        }

        private void read(String name, int pos) {
            Integer slot = locals.get(name);
            if (slot != null) {
                b.aload(slot);
                return;
            }
            Integer index = parameters == null ? null : parameters.get(name);
            if (index != null && arguments != null) b.aload(arguments[index]);
            else if (index != null) b.aload(1).loadConstant(index).aaload();
            else {
                b.aload(0).loadConstant(name).loadConstant(pos);
                op("read");
            }
        }

        private void call(int pos, boolean tail) {
            b.loadConstant(pos).loadConstant(tail ? 1 : 0);
            op("call");
        }

        private void elements(List<Arg> args, boolean set) {
            b.loadConstant(set ? 1 : 0);
            op("empty");
            append(args, layout.arguments(args), 0, args.size());
        }

        private void append(List<Arg> args, Layout.Units units, int lo, int hi) {
            if (units.fits(lo, hi)) {
                for (Arg a : args.subList(lo, hi)) {
                    b.aload(0).swap();
                    expr(a.value(), false);
                    b.loadConstant(a.spread() ? 1 : 0).loadConstant(a.pos());
                    op("append");
                }
                return;
            }
            halves(lo, hi, (from, to) -> segment(args.get(from).pos(), units.returns(from, to), m -> {
                m.state();
                m.append(args, units, from, to);
            }));
        }

        private void binary(Binary e, boolean tail) {
            switch (e.op()) {
                case "|>" -> {
                    int x = local();
                    expr(e.left(), false);
                    b.astore(x);
                    var plan = e.right() instanceof Call c && c.callee() instanceof Name n && n.name().equals("each")
                            && layout.of(c).whole() ? RangeEmitter.plan(c) : null;
                    Label done = null;
                    if (plan != null) {
                        var slow = b.newLabel();
                        done = b.newLabel();
                        b.aload(0).aload(x).loadConstant(methods.size());
                        methods.add(new Generated(e.pos(), plan::emit));
                        op("runRange");
                        b.ifeq(slow);
                        literal(Values.NIL);
                        b.goto_(done).labelBinding(slow);
                    }
                    b.aload(0);
                    expr(e.right(), false);
                    b.iconst_1().anewarray(CD_Object).dup().iconst_0().aload(x).aastore();
                    call(e.pos(), tail);
                    if (done != null) b.labelBinding(done);
                }
                case "??", "&&", "||" -> {
                    boolean fallback = e.op().equals("??");
                    var done = b.newLabel();
                    expr(e.left(), false);
                    if (!fallback) op("bool");
                    b.dup();
                    op(fallback ? "present" : "truth");
                    if (e.op().equals("&&")) b.ifeq(done);
                    else b.ifne(done);
                    b.pop();
                    expr(e.right(), fallback && tail);
                    if (!fallback) op("bool");
                    b.labelBinding(done);
                }
                default -> {
                    b.aload(0);
                    expr(e.left(), false);
                    if (e.right() != null) expr(e.right(), false);
                    else b.aconst_null();
                    String intrinsic = switch (e.op()) {
                        case "+" -> "plus";
                        case "-" -> "minus";
                        case "*" -> "times";
                        case "==" -> "equal";
                        case "!=" -> "different";
                        case "<" -> "less";
                        case "<=" -> "atMost";
                        case ">" -> "greater";
                        case ">=" -> "atLeast";
                        default -> "binary";
                    };
                    if (intrinsic.equals("binary")) b.loadConstant(e.op());
                    b.loadConstant(e.pos());
                    op(intrinsic);
                }
            }
        }

        private void branch(If branch, boolean tail) {
            var no = b.newLabel();
            var done = b.newLabel();
            expr(branch.condition(), false);
            int token = -1;
            if (branch.pattern() == null) op("truth");
            else {
                token = save();
                b.aload(0).swap().loadConstant(constant(branch.pattern())).iconst_0();
                op("test");
            }
            b.ifeq(no);
            expr(branch.yes(), tail);
            if (token >= 0) restore(token);
            b.goto_(done).labelBinding(no);
            if (token >= 0) restore(token);
            if (branch.no() != null) expr(branch.no(), tail);
            else literal(Values.NIL);
            b.labelBinding(done);
        }

        private void match(Match m, boolean tail) {
            var done = b.newLabel();
            int probe = local();
            b.aload(0);
            expr(m.subject(), false);
            op("probe");
            b.astore(probe);
            int token = save();
            arms(m.arms(), layout.units(m), 0, m.arms().size(), probe, token, done, tail);
            literal(Values.NIL);
            b.labelBinding(done);
            restore(token);
        }

        // Leave the result of a matching arm on the stack and go to done.
        private void arms(List<Arm> arms, Layout.Units units, int lo, int hi, int probe, int token,
                          Label done, boolean tail) {
            if (units.fits(lo, hi)) {
                for (Arm arm : arms.subList(lo, hi)) {
                    var next = b.newLabel();
                    b.aload(0).aload(probe).loadConstant(constant(arm.pattern())).iconst_1();
                    op("test");
                    b.ifeq(next);
                    if (arm.guard() != null) {
                        expr(arm.guard(), false);
                        op("truth");
                        b.ifeq(next);
                    }
                    expr(arm.body(), tail);
                    b.goto_(done).labelBinding(next);
                    restore(token);
                }
                return;
            }
            halves(lo, hi, (from, to) -> {
                b.aload(probe);
                segment(arms.get(from).pattern().pos(), units.returns(from, to), m -> {
                    int subject = m.local();
                    m.state();
                    m.b.astore(subject);
                    int entry = m.save();
                    var matched = m.b.newLabel();
                    m.arms(arms, units, from, to, subject, entry, matched, tail);
                    m.b.aconst_null().labelBinding(matched);
                    m.restore(entry);
                });
                b.dup().ifnonnull(done).pop();
            });
        }
    }

    private static String descriptor(Method m) {
        return java.lang.invoke.MethodType.methodType(m.getReturnType(), m.getParameterTypes())
                .descriptorString();
    }
}
