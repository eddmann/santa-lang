package donner;

import static donner.Values.NIL;
import donner.Values.Vec;

import com.ibm.icu.lang.UCharacter;
import com.ibm.icu.lang.UCharacterCategory;
import com.ibm.icu.lang.UProperty;

import java.math.BigInteger;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.function.IntPredicate;

/** Scalar regular expressions (§9.10). The choice stack holds immutable
 * continuations and snapshots of the input and capture positions. */
final class Regex {
    private sealed interface Atom {}
    private enum Assertion implements Atom { START, END, BOUNDARY, NON_BOUNDARY }
    private record CharTest(int literal, IntPredicate accepts) implements Atom {
        CharTest(int value) { this(value, cp -> cp == value); }
        CharTest(IntPredicate test) { this(-1, test); }
    }
    private record Group(int id, List<List<Piece>> branches) implements Atom {}
    private record Piece(Atom atom, int first, int limit, long min, long max, boolean reluctant) {}

    private static boolean digit(int cp) {
        return UCharacter.getType(cp) == UCharacterCategory.DECIMAL_DIGIT_NUMBER;
    }

    private static boolean word(int cp) {
        return UCharacter.hasBinaryProperty(cp, UProperty.ALPHABETIC)
                || UCharacter.hasBinaryProperty(cp, UProperty.JOIN_CONTROL)
                || switch (UCharacter.getType(cp)) {
                    case UCharacterCategory.COMBINING_SPACING_MARK,
                         UCharacterCategory.ENCLOSING_MARK,
                         UCharacterCategory.NON_SPACING_MARK,
                         UCharacterCategory.DECIMAL_DIGIT_NUMBER,
                         UCharacterCategory.CONNECTOR_PUNCTUATION -> true;
                    default -> false;
                };
    }

    private static final class Reader {
        private static final String META = "\\.^$|?*+()[]{}";
        private final int[] pattern;
        private final BigInteger bound;
        private int pos;
        private int groups;

        Reader(String source, int inputLength) {
            pattern = source.codePoints().toArray();
            // After inputLength + 1 mandatory iterations at least one was
            // empty. Additional mandatory empty iterations at the same
            // position are indistinguishable: each resets its own captures,
            // and there are no backreferences. Keep optional capacity separate.
            bound = BigInteger.valueOf(inputLength + 1L);
        }

        private int peek() { return pos < pattern.length ? pattern[pos] : -1; }

        private int advance() {
            if (pos == pattern.length) throw new Fault("Regex");
            return pattern[pos++];
        }

        private boolean take(int cp) {
            if (peek() != cp) return false;
            pos++;
            return true;
        }

        private void require(int cp) {
            if (!take(cp)) throw new Fault("Regex");
        }

        Group read() {
            Group root = group(-1);
            if (peek() != -1) throw new Fault("Regex");
            return root;
        }

        private Group group(int id) {
            var alternatives = new ArrayList<List<Piece>>();
            do {
                var terms = new ArrayList<Piece>();
                while (peek() != -1 && peek() != ')' && peek() != '|') terms.add(piece());
                alternatives.add(terms);
            } while (take('|'));
            return new Group(id, alternatives);
        }

        private BigInteger count() {
            int start = pos;
            while (peek() >= '0' && peek() <= '9') pos++;
            if (pos == start) throw new Fault("Regex");
            return new BigInteger(new String(pattern, start, pos - start));
        }

        private Piece piece() {
            int first = groups;
            Atom atom = atom();
            long min = 1, max = 1;
            if (take('?')) min = 0;
            else if (take('*')) { min = 0; max = Long.MAX_VALUE; }
            else if (take('+')) max = Long.MAX_VALUE;
            else if (take('{')) {
                BigInteger low = count();
                min = max = low.min(bound).longValue();
                if (take(',')) {
                    if (peek() == '}') max = Long.MAX_VALUE;
                    else {
                        BigInteger high = count();
                        if (high.compareTo(low) < 0) throw new Fault("Regex");
                        max += high.subtract(low).min(bound).longValue();
                    }
                }
                require('}');
            } else return new Piece(atom, first, groups, 1, 1, false);
            if (atom instanceof Assertion) throw new Fault("Regex");
            return new Piece(atom, first, groups, min, max, take('?'));
        }

        private Atom atom() {
            int cp = advance();
            return switch (cp) {
                case '^' -> Assertion.START;
                case '$' -> Assertion.END;
                case '.' -> new CharTest(c -> c != '\n');
                case '\\' -> {
                    if (take('b')) yield Assertion.BOUNDARY;
                    if (take('B')) yield Assertion.NON_BOUNDARY;
                    yield escape();
                }
                case '[' -> characterClass();
                case '(' -> {
                    int id = -1;
                    if (take('?')) require(':');
                    else id = groups++;
                    Group body = group(id);
                    require(')');
                    yield body;
                }
                default -> {
                    if (META.indexOf(cp) >= 0) throw new Fault("Regex");
                    yield new CharTest(cp);
                }
            };
        }

        private CharTest escape() {
            int cp = advance();
            return switch (cp) {
                case 'n' -> new CharTest('\n');
                case 'r' -> new CharTest('\r');
                case 't' -> new CharTest('\t');
                case 'f' -> new CharTest('\f');
                case 'd', 'D' -> new CharTest(c -> digit(c) == (cp == 'd'));
                case 's', 'S' -> new CharTest(c ->
                        UCharacter.hasBinaryProperty(c, UProperty.WHITE_SPACE) == (cp == 's'));
                case 'w', 'W' -> new CharTest(c -> word(c) == (cp == 'w'));
                default -> {
                    if (META.indexOf(cp) < 0 && cp != '-' && cp != '/') throw new Fault("Regex");
                    yield new CharTest(cp);
                }
            };
        }

        private CharTest classItem() {
            return take('\\') ? escape() : new CharTest(advance());
        }

        private boolean rangeHyphen() {
            return peek() == '-' && pos + 1 < pattern.length && pattern[pos + 1] != ']';
        }

        private CharTest characterClass() {
            boolean negate = take('^');
            var members = new ArrayList<CharTest>();
            while (!take(']')) {
                if (!members.isEmpty() && rangeHyphen()) throw new Fault("Regex");
                CharTest left = classItem();
                if (rangeHyphen()) {
                    advance();
                    int lo = left.literal, hi = classItem().literal;
                    if (lo < 0 || hi < lo) throw new Fault("Regex");
                    members.add(new CharTest(c -> c >= lo && c <= hi));
                } else members.add(left);
            }
            if (members.isEmpty()) throw new Fault("Regex");
            return new CharTest(c -> {
                for (CharTest item : members) if (item.accepts.test(c)) return !negate;
                return negate;
            });
        }
    }

    private sealed interface Step {}
    private record Sequence(List<Piece> terms, int index, Step next) implements Step {}
    private record Repeat(Piece piece, long done, Step next) implements Step {}
    private record Enter(Piece piece, long done, Step next) implements Step {}
    private record Exit(Piece piece, long done, Step next, int begin) implements Step {}
    private record State(Step step, int pos, int[] captures) {}

    private final String text;
    private final Group root;
    private final int[] absent;
    private final ArrayDeque<State> choices = new ArrayDeque<>();

    private Regex(String pattern, String text, boolean all) {
        this.text = text;
        var reader = new Reader(pattern, text.length());
        root = reader.read();
        absent = new int[all ? 0 : reader.groups * 2];
        Arrays.fill(absent, -1);
    }

    private boolean assertion(Assertion kind, int pos) {
        return switch (kind) {
            case START -> pos == 0;
            case END -> pos == text.length();
            case BOUNDARY, NON_BOUNDARY -> {
                boolean before = pos > 0 && word(text.codePointBefore(pos));
                boolean after = pos < text.length() && word(text.codePointAt(pos));
                yield (before != after) == (kind == Assertion.BOUNDARY);
            }
        };
    }

    private void alternatives(Group group, Step next, int pos, int[] captures) {
        for (List<Piece> branch : group.branches.reversed())
            choices.push(new State(new Sequence(branch, 0, next), pos, captures));
    }

    private State attempt(int start) {
        choices.clear();
        alternatives(root, null, start, absent);
        backtrack:
        while (!choices.isEmpty()) {
            State path = choices.pop();
            Step step = path.step;
            int pos = path.pos;
            int[] caps = path.captures;
            while (step != null) {
                switch (step) {
                    case Sequence s -> {
                        if (s.index == s.terms.size()) step = s.next;
                        else {
                            Piece p = s.terms.get(s.index);
                            Step next = new Sequence(s.terms, s.index + 1, s.next);
                            step = new Repeat(p, 0, next);
                        }
                    }
                    case Repeat r -> {
                        Piece p = r.piece;
                        if (r.done == p.max) step = r.next;
                        else {
                            Step enter = new Enter(p, r.done, r.next);
                            if (r.done < p.min) step = enter;
                            else {
                                Step later = p.reluctant ? enter : r.next;
                                choices.push(new State(later, pos, caps));
                                step = p.reluctant ? r.next : enter;
                            }
                        }
                    }
                    case Enter e -> {
                        Piece p = e.piece;
                        Step exit = new Exit(p, e.done + 1, e.next, pos);
                        switch (p.atom) {
                            case CharTest test -> {
                                if (pos == text.length()) continue backtrack;
                                int scalar = text.codePointAt(pos);
                                if (!test.accepts.test(scalar)) continue backtrack;
                                pos += Character.charCount(scalar);
                                step = exit;
                            }
                            case Assertion a -> {
                                if (!assertion(a, pos)) continue backtrack;
                                step = exit;
                            }
                            case Group g -> {
                                if (caps.length != 0 && p.first != p.limit) {
                                    caps = caps.clone();
                                    Arrays.fill(caps, p.first * 2, p.limit * 2, -1);
                                }
                                alternatives(g, exit, pos, caps);
                                continue backtrack;
                            }
                        }
                    }
                    case Exit e -> {
                        Piece p = e.piece;
                        if (caps.length != 0 && p.atom instanceof Group g && g.id >= 0) {
                            caps = caps.clone();
                            caps[g.id * 2] = e.begin;
                            caps[g.id * 2 + 1] = pos;
                        }
                        step = pos == e.begin && e.done >= p.min ? e.next
                                : new Repeat(p, e.done, e.next);
                    }
                }
            }
            return new State(null, pos, caps);
        }
        return null;
    }

    static Object search(String pattern, String text, boolean all) {
        Regex regex = new Regex(pattern, text, all);
        Vec result = new Vec();
        for (int start = 0; start <= text.length();) {
            State match = regex.attempt(start);
            if (match != null) {
                if (!all) {
                    int[] caps = match.captures;
                    if (caps.length == 0) return Vec.of(text.substring(start, match.pos));
                    for (int i = 0; i < caps.length; i += 2) {
                        result = result.add(caps[i] < 0 ? NIL : text.substring(caps[i], caps[i + 1]));
                    }
                    return result;
                }
                result = result.add(text.substring(start, match.pos));
                if (match.pos > start) {
                    start = match.pos;
                    continue;
                }
            }
            if (start == text.length()) break;
            start += Character.charCount(text.codePointAt(start));
        }
        return result;
    }
}
