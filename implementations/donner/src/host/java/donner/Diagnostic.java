package donner;

import java.util.List;
import java.util.Map;

import static donner.Json.object;

/** The parts of a diagnostic that need the source text (§11.5). */
final class Diagnostic {
    private static final int WIDTH = 100; // Scalars shown of a long line.

    private Diagnostic() {}

    /** A position in the entry or in an imported file, whose name is then not null. */
    record Place(String file, String text, int start, int offset, int line) {
        int column() { return 1 + text.codePointCount(start, offset); }

        Map<String,Object> fields() {
            var fields = object("line",line,"column",column());
            if (file != null) fields.put("file",file);
            return fields;
        }

        @Override public String toString() {
            return (file == null ? "" : file + ", ") + "line " + line + ", column " + column();
        }

        /** The source line with a mark below the token at this position. */
        String excerpt() {
            int end = start;
            while (end < text.length() && "\r\n".indexOf(text.charAt(end)) < 0) end++;
            int[] scalars = text.substring(start, end).replace('\t', ' ').codePoints().toArray();
            int at = column() - 1;
            int from = Math.max(0, Math.min(at - WIDTH / 2, scalars.length - WIDTH));
            int shown = Math.min(WIDTH, scalars.length - from);
            String token = Parser.token(text, offset);
            int width = token == null ? 1 : token.codePointCount(0, token.lines().findFirst().orElse("").length());
            width = Math.max(1, Math.min(width, from + shown - at));
            String gutter = "  " + line + " | " + (from > 0 ? "..." : "");
            return gutter + new String(scalars, from, shown) + (from + shown < scalars.length ? "..." : "") + "\n"
                + " ".repeat(gutter.length() + at - from) + "^".repeat(width) + "\n";
        }
    }

    static Place place(String text, List<Modules.Source> sources, int offset) {
        String file = null;
        for (var dependency : sources) {
            if (offset <= text.length()) break;
            offset -= text.length() + 1;
            text = dependency.text();
            file = dependency.file();
        }
        offset = Math.min(offset, text.length());
        int line = 1, start = 0;
        for (int i = 0; i < offset;) {
            char c = text.charAt(i++);
            if (c != '\r' && c != '\n') continue;
            if (c == '\r' && i < text.length() && text.charAt(i) == '\n') i++;
            line++;
            start = i;
        }
        return new Place(file, text, start, Math.max(start, offset), line);
    }

    static String message(Fault fault, Place place) {
        String message = fault.getMessage();
        String name = fault.code().equals("Name") ? Parser.token(place.text(), place.offset()) : null;
        return name != null && message.equals(Messages.unknown(name)) ? message + suggestion(place.text(), name) : message;
    }

    private static String suggestion(String source, String name) {
        int allowed = name.length() < 3 ? 0 : name.length() < 5 ? 1 : 2;
        String best = null;
        int least = allowed + 1;
        var names = Parser.names(source);
        names.addAll(Messages.signatures().keySet());
        for (String other : names) {
            int changes = Math.abs(other.length() - name.length()) >= least ? least : distance(name, other);
            if (changes == 0 || changes >= least) continue;
            least = changes;
            best = other;
        }
        return best == null ? "" : " Did you mean `" + best + "`?";
    }

    /** Single insertions, deletions and replacements between two names. */
    private static int distance(String a, String b) {
        int[] row = new int[b.length() + 1];
        for (int j = 0; j < row.length; j++) row[j] = j;
        for (int i = 0; i < a.length(); i++) {
            int corner = row[0];
            row[0] = i + 1;
            for (int j = 0; j < b.length(); j++) {
                int change = corner + (a.charAt(i) == b.charAt(j) ? 0 : 1);
                corner = row[j + 1];
                row[j + 1] = Math.min(change, 1 + Math.min(row[j], row[j + 1]));
            }
        }
        return row[b.length()];
    }
}
