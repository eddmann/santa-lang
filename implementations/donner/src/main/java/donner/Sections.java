package donner;

import donner.Parser.Declared;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/** Placement rules for puzzle sections (§10.1). A source has one Section error, its earliest. */
final class Sections {
    private static final Set<String> PARTS = Set.of("part_one", "part_two");
    private int earliest = Integer.MAX_VALUE;
    private String message;

    static void validate(List<Declared> program) {
        var check = new Sections();
        check.program(program);
        if (check.earliest != Integer.MAX_VALUE) throw new Fault("Section", check.earliest).say(check.message);
    }

    // The first rule that a section breaks describes it.
    private void reject(Declared section, String reason) {
        if (section.pos() >= earliest) return;
        earliest = section.pos();
        message = reason;
    }

    private void misplaced(Declared section) { reject(section, Messages.misplaced(section.name())); }

    private void program(List<Declared> sections) {
        var solutions = new HashSet<String>();
        for (Declared s : sections) if (!s.name().equals("test")) value(s, solutions);
        for (Declared test : sections) {
            if (!test.name().equals("test")) continue;
            if (!test.direct()) misplaced(test);
            if (test.attribute() != null && !test.attribute().equals("slow")) reject(test, Messages.MARK);
            if (!test.block()) reject(test, "`test` needs a block in braces.");
            var fields = new HashSet<String>();
            for (Declared field : test.children()) {
                value(field, fields);
                if (PARTS.contains(field.name()) && !solutions.contains(field.name()))
                    reject(field, "There is no `" + field.name() + "` to test.");
            }
            if (test.children().stream().noneMatch(field -> field.direct() && PARTS.contains(field.name())))
                reject(test, "This test has nothing to check.");
        }
    }

    private void value(Declared s, Set<String> names) {
        boolean known = PARTS.contains(s.name()) || s.name().equals("input");
        boolean first = names.add(s.name());
        if (!s.direct() || !known) misplaced(s);
        if (s.attribute() != null) reject(s, Messages.MARK);
        if (!first) reject(s, "`" + s.name() + "` appears twice.");
        s.children().forEach(this::misplaced);
    }
}
