package donner;

import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** The words of a diagnostic (§11.5). Nothing here runs before an error. */
final class Messages {
    private Messages() {}

    static final String ENDED = "The program ends too early.";
    static final String ENCODING = "The program is not valid UTF-8.";
    static final String MARK = "Only `test` can be marked, and only as `@slow`.";

    static String unexpected(String token) { return "Did not expect `" + token.lines().findFirst().orElse("") + "` here."; }
    static String misplaced(String section) { return "`" + section + "` cannot go here."; }
    static String unknown(String name) { return "Unknown name `" + name + "`."; }

    static String describe(String code, int label, Object[] given) {
        String name = "`" + Fn.name(label) + "`";
        return switch (code) {
            case "Numeric" -> "This number is out of range.";
            case "ZeroDivision" -> "Cannot divide by zero.";
            case "Control" -> "`break` has nothing to stop.";
            case "Resource" -> "The program needs too much memory or too many nested calls.";
            case "Type" -> {
                String misfit = misfit(Fn.name(label), given);
                yield misfit == null ? name + " got a value of the wrong type." : misfit;
            }
            case "Pattern" -> name + " got a value of the wrong shape.";
            case "Domain" -> name + " got a value out of range.";
            case "Empty" -> name + " needs at least one item.";
            case "Regex" -> name + " got an invalid pattern.";
            default -> code + " error";
        };
    }

    static String kind(Object value) { return phrase(Values.type(value)); }

    private static String phrase(String tag) {
        return switch (tag) {
            case "Nil" -> "nil";
            case "Integer" -> "an Integer";
            case "Range", "BoundedRange", "UnboundedRange" -> "a range";
            case "Lazy", "LazySequence" -> "a lazy sequence";
            case "Function" -> "a function";
            case "Number" -> "a number";
            case "Iterable" -> "a collection or sequence";
            case "Sequence" -> "a sequence";
            default -> "a " + tag;
        };
    }

    static String operands(String op, Object a, Object b) {
        return "Cannot use `" + op + "` on " + kind(a) + (b == null ? "" : " and " + kind(b)) + ".";
    }

    static String mismatch(Ast.Pat pattern, Object value) {
        String wanted = switch (pattern) {
            case Ast.Tag t -> t.tag();
            case Ast.DictPat _ -> "Dictionary";
            default -> "List";
        };
        // Both kinds of range read "a range", which explains nothing here.
        String got = Values.type(value);
        if (wanted.endsWith("Range") && got.endsWith("Range"))
            return "Expected " + bound(wanted) + ", but got " + bound(got) + ".";
        return "Expected " + phrase(wanted) + ", but got " + phrase(got) + ".";
    }

    private static String bound(String tag) { return tag.equals("BoundedRange") ? "a bounded range" : "an open range"; }

    static String excess(String name, int accepted, int got) {
        return (name == null ? "This function" : "`" + name + "`") + " takes "
                + (accepted == 0 ? "no arguments" : accepted == 1 ? "1 argument" : accepted + " arguments")
                + ", but got " + got + ".";
    }

    /** The library functions in order, with the types that their arguments accept.
     * The CLI supplies puts and read, so the library does not list them. */
    static Map<String, List<String>> signatures() {
        try (InputStream in = Messages.class.getResourceAsStream("/arguments.txt")) {
            var table = new LinkedHashMap<String, List<String>>();
            String text = new String(in.readAllBytes(), StandardCharsets.UTF_8) + "\nputs ..Value\nread String";
            text.lines().filter(line -> !line.isBlank()).forEach(line -> {
                var fields = List.of(line.split(" "));
                table.put(fields.getFirst(), fields.subList(1, fields.size()));
            });
            return table;
        } catch (IOException error) {
            throw new UncheckedIOException(error);
        }
    }

    /** The first argument that the signature does not accept. */
    private static String misfit(String name, Object[] given) {
        var fields = given.length == 0 ? null : signatures().get(name);
        if (fields == null || fields.isEmpty()) return null;
        for (int i = 0; i < given.length; i++) {
            Object value = given[i];
            String field = fields.get(Math.min(i, fields.size() - 1));
            var accepted = List.of((field.startsWith("..") ? field.substring(2) : field).split("\\|"));
            if (accepted.stream().noneMatch(type -> accepts(type, value)))
                return "`" + name + "` needs " + alternatives(accepted) + ", but got " + kind(value) + ".";
        }
        return null;
    }

    private static boolean accepts(String type, Object value) {
        String tag = Values.type(value);
        return switch (type) {
            case "Value" -> true;
            case "Number" -> value instanceof Number;
            case "Iterable", "Sequence" -> switch (tag) {
                case "Nil", "Boolean", "Integer", "Decimal", "Function" -> false;
                case "Dictionary" -> type.equals("Iterable");
                default -> true;
            };
            default -> phrase(type).equals(phrase(tag));
        };
    }

    private static String alternatives(List<String> types) {
        var out = new StringBuilder(phrase(types.getFirst()));
        for (int i = 1; i < types.size(); i++) {
            String bare = phrase(types.get(i));
            out.append(i == types.size() - 1 ? " or " : ", ").append(bare.substring(bare.indexOf(' ') + 1));
        }
        return out.toString();
    }
}
