package donner;

import java.util.HashMap;
import java.util.Map;
import java.util.WeakHashMap;

/** One execution branch. Immutable values and lexical locations are shared
 * across forks, with independent writes and memo entries in each branch. */
public final class Session {
    private static final ThreadLocal<Session> CURRENT = new ThreadLocal<>();
    private final Program program;
    private Scope scope;
    private record Module(Program program, int id) {}
    private final Map<Module, Object> modules = new HashMap<>();
    private final Map<Scope.Cell, Object> writes = new WeakHashMap<>();
    private final Map<Fn, Map<Values.Vec, Object>> tables = new WeakHashMap<>();

    // Pure text metadata is local to this runner branch. One-off accesses
    // do not pay for an index or evict a frequently used input. Several slots
    // let a loop compare or merge texts.
    static final int TEXTS = 4;
    private final String[] candidates = new String[TEXTS];
    private final Values.TextIndex[] indexed = new Values.TextIndex[TEXTS];
    private int nextCandidate, nextIndex;

    Values.TextIndex index(String text) {
        if (text.length() < 32 || text.length() > (1 << 20)) return null;
        for (var index : indexed) if (index != null && index.text == text) return index;
        for (int i = 0; i < TEXTS; i++) {
            if (candidates[i] != text) continue;
            candidates[i] = null;
            var index = new Values.TextIndex(text);
            indexed[nextIndex++ % TEXTS] = index;
            return index;
        }
        candidates[nextCandidate++ % TEXTS] = text;
        return null;
    }

    Session(Program program, Scope scope) {
        this.program = program;
        this.scope = scope;
    }

    static Session current() { return CURRENT.get(); }
    Object read(Scope.Cell cell) { return writes.getOrDefault(cell, cell.initial); }
    void write(Scope.Cell cell, Object value) { writes.put(cell, value); }
    Map<Values.Vec, Object> cache(Fn fn) {
        return tables.computeIfAbsent(fn, _ -> new HashMap<>());
    }

    Object module(Program owner, int id) {
        var key = new Module(owner, id);
        Object value = modules.get(key);
        if (value != null) return value;
        // Initializers can demand other modules and mutate this same map.
        value = owner.initialize(id);
        modules.put(key, value);
        return value;
    }

    public Session fork() { return fork(this); }

    /** Fork this store, exposing only the bindings of the supplied environment. */
    public Session fork(Session environment) {
        Session branch = new Session(program, environment.scope);
        branch.writes.putAll(writes);
        branch.modules.putAll(modules);
        tables.forEach((fn, cache) -> branch.tables.put(fn, new HashMap<>(cache)));
        return branch;
    }

    public void bind(String name, Object value) {
        scope = new Scope(scope, name, new Scope.Cell(false, value));
    }

    public Object run() { return execute(0, true); }
    public Object enter(Section section) { return execute(section.id(), true); }
    public Object eval(Section section) { return execute(section.id(), false); }

    Scope definitions() { return new Scope(scope); }

    private Object execute(int id, boolean keepBindings) {
        Session previous = CURRENT.get();
        CURRENT.set(this);
        Context context = new Context(program, scope, null, 0);
        context.installing = program.library;
        try {
            Object result = program.execute(id, context, null);
            if (keepBindings) scope = context.scope;
            return result;
        } catch (Fault error) {
            error.sources = program.sources;
            throw error.frame("<top-level>", context.pos);
        } catch (StackOverflowError | OutOfMemoryError exhausted) {
            var error = new Fault("Resource", context.pos);
            error.sources = program.sources;
            throw error.frame("<top-level>", context.pos);
        } finally {
            if (previous == null) CURRENT.remove();
            else CURRENT.set(previous);
        }
    }
}
