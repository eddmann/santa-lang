package donner;

import com.ibm.icu.lang.UCharacter;
import java.math.BigDecimal;
import java.math.BigInteger;
import java.math.RoundingMode;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.Locale;
import java.util.Set;
import java.util.function.Function;

import static donner.Values.*;

final class Services {
    private static final Set<String> CODES = Set.of("Type", "Arity", "Pattern", "Domain",
            "Empty", "Hash", "Numeric", "ZeroDivision", "Regex");
    static final Scope.Cell MEMOIZE = new Scope.Cell(false,
            Fn.of(1, 1, a -> Fn.memoize(a[0])).labelled("memoize"));

    static Scope scope() {
        Services s = new Services();
        s.definitions = new Scope(null, "memoize", MEMOIZE);
        for (String op : new String[]{"+", "-", "*", "/", "%", "==", "!=", "<", "<=", ">", ">="}) {
            s.install(op, Fn.of(2, 2, a -> operator(op, a[0], a[1])).operator(op));
        }
        s.install("int", 1, a -> integerValue(a[0]));
        s.install("unfold", Fn.service(2, 2, (site, a) -> unfold(a[0], Fn.require(a[1]), site)).labelled("unfold"));
        s.install("breakable", Fn.BREAKABLE.labelled("breakable"));
        s.install("require", Fn.service(2, 2, (site, a) -> {
            if (!(a[0] instanceof Boolean ok) || !(a[1] instanceof String code)) throw new Fault("Type");
            if (!CODES.contains(code)) throw new Fault("Domain");
            if (!ok) throw Fn.name(Fn.label(site)).equals("require")
                    ? new Fault(code, "A `require` check failed.") : new Fault(code);
            return NIL;
        }).labelled("require"));
        s.install("split", 2, a -> split(string(a[0]), string(a[1])));
        s.install("lower", 1, a -> UCharacter.toLowerCase(Locale.ROOT, string(a[0])));
        s.install("upper", 1, a -> UCharacter.toUpperCase(Locale.ROOT, string(a[0])));
        s.install("md5", 1, a -> md5(string(a[0])));
        s.install("regex_match", 2, a -> Regex.search(string(a[0]), string(a[1]), false));
        s.install("regex_match_all", 2, a -> Regex.search(string(a[0]), string(a[1]), true));
        return new Scope(s.definitions);
    }

    private Scope definitions;

    private void install(String name, Fn function) {
        definitions = new Scope(definitions, name, new Scope.Cell(false, function));
    }

    private void install(String name, int arity, Function<Object[], Object> body) {
        install(name, Fn.of(arity, arity, body).labelled(name));
    }

    // An operator used as a value names itself, also inside a library function.
    private static Object operator(String op, Object a, Object b) {
        try {
            return binary(op, a, b);
        } catch (Fault fault) {
            throw misused(fault, op, a, b);
        }
    }

    private static Lazy unfold(Object seed, Fn f, long site) {
        return () -> {
            Object result = Fn.apply(f, new Object[]{seed}, site);
            if (result == NIL) return NIL;
            if (!(result instanceof Vec v) || v.size() != 2) throw new Fault("Pattern", site);
            return Vec.of(v.get(0), unfold(v.get(1), f, site));
        };
    }

    private static String string(Object value) {
        if (value instanceof String s) return s;
        throw new Fault("Type");
    }

    private static Object integerValue(Object value) {
        return switch (value) {
            case BigInteger n -> n;
            case Boolean b -> b ? BigInteger.ONE : BigInteger.ZERO;
            case Double d -> new BigDecimal(d).setScale(0, RoundingMode.HALF_UP).toBigInteger();
            case String s -> {
                int i = 0, j = s.length();
                while (i < j && UCharacter.isUWhiteSpace(s.charAt(i))) i++;
                while (j > i && UCharacter.isUWhiteSpace(s.charAt(j - 1))) j--;
                int k = i;
                if (k < j && (s.charAt(k) == '-' || s.charAt(k) == '+')) k++;
                if (k == j) yield NIL;
                for (; k < j; k++) if (s.charAt(k) < '0' || s.charAt(k) > '9') yield NIL;
                yield new BigInteger(s.substring(i, j));
            }
            default -> throw new Fault("Type");
        };
    }

    private static Vec split(String separator, String text) {
        if (separator.isEmpty()) return units(text);
        var fields = new ArrayList<String>();
        int start = 0, end;
        while ((end = text.indexOf(separator, start)) >= 0) {
            fields.add(text.substring(start, end));
            start = end + separator.length();
        }
        fields.add(text.substring(start));
        return Vec.from(fields);
    }

    private static String md5(String text) {
        try {
            byte[] data = text.getBytes(StandardCharsets.UTF_8);
            return HexFormat.of().formatHex(MessageDigest.getInstance("MD5").digest(data));
        } catch (NoSuchAlgorithmException impossible) {
            throw new AssertionError(impossible);
        }
    }
}
