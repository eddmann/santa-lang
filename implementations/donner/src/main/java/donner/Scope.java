package donner;

import java.util.HashMap;
import java.util.Map;

/** Immutable lexical chain. Locations, unlike the mapping, survive a rebinding. */
final class Scope {
    static final class Cell {
        final boolean mutable;
        Object initial; // null until a reserved function is initialized
        Cell(boolean mutable, Object initial) {
            this.mutable = mutable;
            this.initial = initial;
        }
        Object read() {
            if (initial == null) throw new Fault("Name");
            return mutable ? Session.current().read(this) : initial;
        }
    }

    private final Scope outer;
    private final String name;
    private final Cell cell;
    private final Map<String, Cell> globals;

    Scope(Scope outer, String name, Cell cell) {
        this.outer = outer;
        this.name = name;
        this.cell = cell;
        globals = null;
    }

    Scope(Scope definitions) {
        globals = new HashMap<>();
        for (Scope s = definitions; s != null; s = s.outer) {
            if (s.globals == null) globals.putIfAbsent(s.name, s.cell);
            else s.globals.forEach(globals::putIfAbsent);
        }
        name = null;
        cell = null;
        outer = null;
    }

    Cell lookup(String key) {
        for (Scope s = this; s != null; s = s.outer) {
            if (s.globals != null) return s.globals.get(key);
            if (s.name.equals(key)) return s.cell;
        }
        return null;
    }

    record Declaration(String name, int item, boolean function, boolean mutable) {}

    static final class Reservations {
        final Declaration[] declarations;
        final Cell[] cells;
        Reservations(Declaration[] declarations) {
            this.declarations = declarations;
            cells = new Cell[declarations.length];
            for (int i = 0; i < declarations.length; i++) {
                Declaration d = declarations[i];
                if (d.function) cells[i] = new Cell(d.mutable, null);
            }
        }
    }

    // A reservation captured for one occurrence never becomes visible to an
    // inner lambda. Resolve the closest creation site first, including blockers.
    record Forward(Reservations body, int item, Forward outer) {
        Cell lookup(String key) {
            for (Forward f = this; f != null; f = f.outer) {
                Declaration[] ds = f.body.declarations;
                for (int i = 0; i < ds.length; i++) {
                    Declaration d = ds[i];
                    if (d.item > f.item && d.name.equals(key)) return f.body.cells[i];
                }
            }
            return null;
        }
    }
}
