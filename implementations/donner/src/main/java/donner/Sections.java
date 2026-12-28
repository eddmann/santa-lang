package donner;

import donner.Parser.Declared;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/** Placement rules for puzzle sections (§10.1). A source has one Section error, its earliest. */
final class Sections {
    private static final Set<String> PARTS = Set.of("part_one", "part_two");
    private int earliest = Integer.MAX_VALUE;

    static void validate(List<Declared> program) {
        var check = new Sections();
        check.program(program);
        if (check.earliest != Integer.MAX_VALUE) throw new Fault("Section", check.earliest);
    }

    private void reject(Declared section) { earliest = Math.min(earliest, section.pos()); }

    private void program(List<Declared> sections) {
        var solutions = new HashSet<String>();
        for (Declared s : sections) if (!s.name().equals("test")) value(s, solutions);
        for (Declared test : sections) {
            if (!test.name().equals("test")) continue;
            boolean slow = "slow".equals(test.attribute());
            if (!test.direct() || !test.block() || test.attribute() != null && !slow) reject(test);
            var fields = new HashSet<String>();
            for (Declared field : test.children()) {
                value(field, fields);
                if (PARTS.contains(field.name()) && !solutions.contains(field.name())) reject(field);
            }
            if (fields.stream().noneMatch(PARTS::contains)) reject(test);
        }
    }

    private void value(Declared s, Set<String> names) {
        boolean known = PARTS.contains(s.name()) || s.name().equals("input");
        boolean first = names.add(s.name());
        if (!s.direct() || !known || !first || s.attribute() != null) reject(s);
        s.children().forEach(this::reject);
    }
}
