package donner;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** The wire protocol only carries strings, integral counters, flags and containers. */
final class Json {
    static Map<String,Object> object(Object... entries) {
        var fields = new LinkedHashMap<String,Object>();
        for (int i = 0; i < entries.length; i += 2)
            fields.put((String) entries[i], entries[i+1]);
        return fields;
    }

    static String encode(Object value) {
        var out = new StringBuilder();
        write(out, value);
        return out.toString();
    }

    private static void write(StringBuilder out, Object value) {
        switch (value) {
            case null -> out.append("null");
            case Integer i -> out.append(i);
            case Long l -> out.append(l);
            case Boolean b -> out.append(b);
            case String s -> {
                out.append('"');
                for (int i = 0; i < s.length(); i++) {
                    char c = s.charAt(i);
                    if (c == 34 || c == 92) out.append((char)92).append(c);
                    else if (c < 32) out.append((char)92).append("u00")
                        .append(Character.forDigit(c >> 4,16)).append(Character.forDigit(c & 15,16));
                    else out.append(c);
                }
                out.append('"');
            }
            case Map<?,?> map -> {
                out.append('{');
                int n = 0;
                for (var entry : map.entrySet()) {
                    if (n++ > 0) out.append(',');
                    write(out, entry.getKey());
                    out.append(':');
                    write(out, entry.getValue());
                }
                out.append('}');
            }
            case List<?> list -> {
                out.append('[');
                int n = 0;
                for (Object item : list) {
                    if (n++ > 0) out.append(',');
                    write(out, item);
                }
                out.append(']');
            }
            default -> throw new IllegalArgumentException(value.getClass().getName());
        }
    }
}
