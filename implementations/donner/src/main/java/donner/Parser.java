package donner;

import static donner.Ast.*;

import java.math.BigInteger;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/** Santa 2.0 scanner, recursive descent parser and placeholder expansion. */
final class Parser {
    private static final Set<String> KEYWORDS = Set.of("let", "mut", "if", "else", "match",
            "return", "break", "true", "false", "nil", "import");
    private static final Set<String> TAGS = Set.of("Nil", "Boolean", "Integer", "Decimal",
            "String", "List", "Set", "Dictionary", "BoundedRange", "UnboundedRange",
            "LazySequence", "Function");
    private static final Set<String> LONG_TOKENS = Set.of("??", "..", "||", "#[", "#{", "|>",
            ">>", "&&", "==", "!=", "<=", ">=");

    private record Token(int pos, int end, boolean newline, String kind, String text) {}

    private static Fault syntax(int pos) {
        return new Fault("Syntax", pos);
    }

    // Keep the break before each token, including EOF. Only the parser knows
    // which physical breaks separate statements.
    private static final class Scanner {
        private final String source;
        private final int base;
        private int index;

        Scanner(String source, int base) {
            this.base = base;
            this.source = source;
        }

        private char peek(int ahead) {
            int offset = index + ahead;
            return offset < source.length() ? source.charAt(offset) : 0;
        }

        private static boolean letter(char c) {
            return c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z';
        }

        private static boolean digit(char c) {
            return c >= '0' && c <= '9';
        }

        private boolean namePart() {
            char c = peek(0);
            return letter(c) || digit(c) || c == '_' || c == '?' && peek(1) != '?';
        }

        private void digits() {
            do {
                index++;
                if (peek(0) == '_' && digit(peek(1))) index++;
            } while (digit(peek(0)));
        }

        private String string() {
            index++;
            var out = new StringBuilder();
            while (index < source.length()) {
                char c = source.charAt(index++);
                if (c == '"') return out.toString();
                if (c == '\\') {
                    if (index == source.length()) throw syntax(base + index - 1);
                    c = switch (source.charAt(index++)) {
                        case '"' -> '"';
                        case '\\' -> '\\';
                        case 'n' -> '\n';
                        case 'r' -> '\r';
                        case 't' -> '\t';
                        case 'b' -> '\b';
                        case 'f' -> '\f';
                        default -> throw syntax(base + index - 2);
                    };
                }
                out.append(c);
            }
            throw syntax(base + index);
        }

        List<Token> scan() {
            var tokens = new ArrayList<Token>();
            boolean newline = false;
            while (index < source.length()) {
                char c = peek(0);
                if (c == ' ' || c == '\t' || c == '\r' || c == '\n') {
                    newline |= c == '\r' || c == '\n';
                    index++;
                    continue;
                }
                if (c == '/' && peek(1) == '/') {
                    while (index < source.length() && peek(0) != '\r' && peek(0) != '\n') index++;
                    continue;
                }

                int start = index;
                String kind, text;
                if (letter(c)) {
                    do index++; while (namePart());
                    text = source.substring(start, index);
                    kind = KEYWORDS.contains(text) ? text : "name";
                } else if (digit(c)) {
                    digits();
                    kind = "integer";
                    if (peek(0) == '.' && digit(peek(1))) {
                        index++;
                        digits();
                        kind = "decimal";
                    }
                    if (namePart()) throw syntax(base + index);
                    text = source.substring(start, index).replace("_", "");
                } else if (c == '"') {
                    text = string();
                    kind = "string";
                } else {
                    if (source.startsWith("..=", index)) index += 3;
                    else if (index + 1 < source.length()
                            && LONG_TOKENS.contains(source.substring(index, index + 2))) index += 2;
                    else if (";@:{}=<>+-*/%`!()[]_|,".indexOf(c) >= 0) index++;
                    else throw syntax(base + start);
                    if (c == '_' && namePart()) throw syntax(base + start);
                    text = kind = source.substring(start, index);
                }
                tokens.add(new Token(base + start, base + index, newline, kind, text));
                newline = false;
            }
            tokens.add(new Token(base + index, base + index, newline, "eof", ""));
            return tokens;
        }
    }

    private final List<Token> tokens;
    private int cursor;
    private int overflow = -1;

    private final List<Import> imports = new ArrayList<>();
    private final Declared program = new Declared(-1, null, "", true, true, new ArrayList<>());
    private Declared owner = program;
    private boolean direct = true; // The current Body belongs to owner itself.

    private final String source;
    private final int base;

    private Parser(String source, int base) {
        this.source = source;
        this.base = base;
        tokens = new Scanner(source, base).scan();
    }

    /** A section as written. Only a direct item of its owner's Body can be legal. */
    record Declared(int pos, String attribute, String name, boolean block, boolean direct,
                    List<Declared> children) {}

    record Unit(Body body, List<Import> imports, List<Declared> sections) {}

    /** The token that starts at an offset, as written, or null. A source that
     * defeats the scanner has no tokens. */
    static String token(String source, int offset) {
        try {
            for (Token t : new Scanner(source, 0).scan())
                if (t.pos == offset) return source.substring(t.pos, t.end);
        } catch (Fault malformed) {
            // Nothing to show.
        }
        return null;
    }

    static String unexpected(String source, int offset) {
        String token = token(source, offset);
        if (token == null) token = source.substring(offset, source.offsetByCodePoints(offset, offset < source.length() ? 1 : 0));
        return token.isEmpty() ? Messages.ENDED : Messages.unexpected(token);
    }

    /** The names in a file in order, without section labels and attributes. A
     * colon follows a label too, but inside "#{" it follows a key. */
    static List<String> names(String source) {
        var found = new ArrayList<String>();
        var open = new java.util.ArrayDeque<String>();
        try {
            var tokens = new Scanner(source, 0).scan();
            for (int i = 0; i < tokens.size(); i++) {
                Token t = tokens.get(i);
                switch (t.kind) {
                    case "{", "#{", "(", "[", "#[" -> open.push(t.kind);
                    case "}", ")", "]" -> open.poll();
                    case "name" -> {
                        boolean attribute = i > 0 && tokens.get(i - 1).kind.equals("@");
                        boolean label = tokens.get(i + 1).kind.equals(":") && !"#{".equals(open.peek());
                        if (!attribute && !label) found.add(t.text);
                    }
                    default -> {}
                }
            }
        } catch (Fault malformed) {
            // Only a source without tokens has no names, and it cannot run.
        }
        return found;
    }

    static Unit parse(String source, int base) {
        Parser p = new Parser(source, base);
        Body program;
        try {
            program = p.body("eof");
        } catch (StackOverflowError deep) {
            throw new Fault("Resource", p.here().pos);
        }
        // Syntax and pattern validation take precedence over literal overflow.
        if (p.overflow >= 0) throw new Fault("Numeric", p.overflow);
        return new Unit(program, p.imports, p.program.children());
    }

    private Token here() { return tokens.get(cursor); }
    private Token next() { return tokens.get(cursor + 1); }
    private boolean at(String kind) { return here().kind.equals(kind); }
    private Token advance() { return tokens.get(cursor++); }

    private boolean take(String kind) {
        if (!at(kind)) return false;
        advance();
        return true;
    }

    private Token expect(String kind) {
        if (!at(kind)) throw syntax(here().pos);
        return advance();
    }

    private record Context(boolean lines, boolean beforeBlock, boolean stopPipe) {
        // A subject is still in the Body or delimiters around it, and an
        // unbraced trailing lambda also ends before a pipeline there.
        Context subject() { return new Context(lines, true, stopPipe); }

        boolean breaksAt(Token t) {
            return lines && t.newline && switch (t.kind) {
                case "|>", ">>", "??" -> false;
                default -> true;
            };
        }
    }
    private static final Context BODY = new Context(true, false, false);
    private static final Context DELIMITED = new Context(false, false, false);
    private static final Context GUARD = DELIMITED.subject(); // inside the match braces

    private Body body(String end) {
        var items = new ArrayList<Expr>();
        while (true) {
            boolean separator = here().newline;
            while (take(";")) separator = true;
            if (take(end)) return new Body(items);
            if (!items.isEmpty() && !separator) throw syntax(here().pos);
            items.add(item());
        }
    }

    private boolean section() {
        return at("@") || at("name") && !next().newline && next().kind.equals(":");
    }

    private Expr item() {
        Token t = here();
        if (section()) {
            String attr = null;
            if (take("@")) {
                attr = expect("name").text;
                while (take(";")) { }
            }
            String name = expect("name").text;
            expect(":");
            var declared = new Declared(t.pos, attr, name, at("{"), direct, new ArrayList<>());
            owner.children().add(declared);
            var outer = owner;
            boolean outerDirect = direct;
            owner = declared;
            direct = true;
            Expr suite = at("{") ? new Block(advance().pos, body("}")) : region(BODY);
            owner = outer;
            direct = outerDirect;
            return new Ast.Section(t.pos, attr, name, suite);
        }
        if (take("return") || take("break")) return new Transfer(t.pos, t.kind, region(BODY));
        return region(BODY);
    }

    // Sections inside an expression's own block are parsed but never legal.
    private Block block() {
        int pos = expect("{").pos;
        boolean outer = direct;
        direct = false;
        Body body = body("}");
        direct = outer;
        return new Block(pos, body);
    }

    private Expr suite(Context ctx) {
        return at("{") ? block() : region(ctx);
    }

    // A region takes a mark in the pending parameter list. Nested regions
    // consume only their own suffix. A token offset gives each free hole a
    // unique spelling that user code cannot express.
    private final ArrayList<Pat> holes = new ArrayList<>();

    private Expr wrap(int mark, int pos, Expr value) {
        if (mark == holes.size()) return value;
        List<Pat> suffix = holes.subList(mark, holes.size());
        var params = List.copyOf(suffix);
        suffix.clear();
        return new Lambda(pos, params, value);
    }

    private Expr region(Context ctx) {
        return wrap(holes.size(), here().pos, expr(ctx));
    }

    private Expr expr(Context ctx) {
        Token t = here();
        if (take("let")) {
            boolean mutable = take("mut");
            Pat pat = pattern(false, new HashSet<>());
            expect("=");
            return new Let(t.pos, mutable, pat, region(ctx));
        }
        if (at("name") && next().kind.equals("=") && !(ctx.lines && next().newline)) {
            advance();
            advance();
            return new Assign(t.pos, t.text, region(ctx));
        }
        return binary(ctx, 1);
    }

    private static int precedence(String kind) {
        return switch (kind) {
            case "??" -> 1;
            case "||" -> 2;
            case "&&" -> 3;
            case "==", "!=" -> 4;
            case "<", ">", "<=", ">=" -> 5;
            case "|>" -> 6;
            case ">>" -> 7;
            case "..", "..=" -> 8;
            case "+", "-" -> 9;
            case "*", "/", "%", "`" -> 10;
            default -> 0;
        };
    }

    private Expr binary(Context ctx, int min) {
        int start = here().pos;
        int mark = holes.size();
        Expr left = prefix(ctx);
        while (!ctx.breaksAt(here())) {
            Token op = here();
            int prec = precedence(op.kind);
            if (prec < min || ctx.stopPipe && at("|>")) break;
            advance();
            if (op.kind.equals("..") && !rangeEnd(ctx)) {
                left = new Binary(op.pos, op.kind, left, null);
                continue;
            }
            if (op.kind.equals("`")) {
                Token f = expect("name");
                expect("`");
                left = new Backtick(op.pos, left, new Name(f.pos, f.text), prefix(ctx));
                continue;
            }
            boolean compose = op.kind.equals(">>");
            if (compose) left = wrap(mark, start, left);
            int rightMark = holes.size();
            int rightStart = here().pos;
            Expr right = binary(ctx, op.kind.equals("??") ? prec : prec + 1);
            if (compose || op.kind.equals("|>")) right = wrap(rightMark, rightStart, right);
            left = new Binary(op.pos, op.kind, left, right);
        }
        return left;
    }

    private boolean operand(Context ctx) {
        if (ctx.breaksAt(here())) return false;
        return switch (here().kind) {
            case "import", "name", "string", "integer", "decimal", "true", "false", "nil", "_",
                    "(", "[", "#[", "#{", "if", "match", "|", "||", "!", "+", "-", "*", "/", "%",
                    "==", "!=", "<", "<=", ">", ">=" -> true;
            case "{" -> !ctx.beforeBlock;
            default -> false;
        };
    }

    private boolean rangeEnd(Context ctx) {
        return switch (here().kind) {
            case "==", "!=", "<", "<=", ">", ">=", "||" -> false;
            default -> operand(ctx);
        };
    }

    private Expr prefix(Context ctx) {
        Token t = here();
        if (take("!")) return new Unary(t.pos, t.kind, prefix(ctx));
        if (!take("-")) return postfix(ctx, t.pos, primary(ctx), false);

        Operator minus = new Operator(t.pos, t.kind);
        if (!operand(ctx)) return postfix(ctx, t.pos, minus, false);
        if (!at("(")) return new Unary(t.pos, "-", prefix(ctx));

        // -(x) is unary, but -() and -(x,y) call the operator. Parse
        // the first expression before committing to an argument boundary.
        if (next().kind.equals(")") || next().kind.equals(".."))
            return postfix(ctx, t.pos, minus, false);
        int open = advance().pos;
        int mark = holes.size();
        int start = here().pos;
        Expr first = expr(DELIMITED);
        if (take(",")) {
            var args = new ArrayList<Arg>();
            args.add(new Arg(start, false, finishArg(mark, start, first, true, false)));
            moreArgs(args, ")", true);
            return postfix(ctx, t.pos, new Call(t.pos, minus, args), true);
        }
        expect(")");
        return new Unary(t.pos, "-", postfix(ctx, open, first, false));
    }

    private Expr postfix(Context ctx, int start, Expr result, boolean justCalled) {
        while (!ctx.breaksAt(here())) {
            Token t = here();
            int site = result instanceof Operator op ? op.pos() : start;
            if (take("(")) {
                var args = new ArrayList<Arg>();
                moreArgs(args, ")", true);
                result = new Call(site, result, args);
                justCalled = true;
            } else if (take("[")) {
                Expr key = region(DELIMITED);
                expect("]");
                result = new Index(t.pos, result, key);
                justCalled = false;
            } else if (at("|")) {
                var tail = new Arg(t.pos, false, lambda(ctx, true));
                if (justCalled) {
                    Call call = (Call) result;
                    call.args().add(tail);
                } else {
                    result = new Call(site, result, List.of(tail));
                }
                justCalled = false;
            } else break;
        }
        return result;
    }

    private Expr primary(Context ctx) {
        Token t = here();
        switch (t.kind) {
            case "import":
                advance();
                Token path = expect("string");
                Import dependency = new Import(t.pos, path.text, source.substring(path.pos - base, path.end - base));
                imports.add(dependency);
                return dependency;
            case "name":
                advance();
                return new Name(t.pos, t.text);
            case "true", "false", "nil", "string", "integer", "decimal":
                advance();
                return new Lit(t.pos, literal(t));
            case "_":
                advance();
                String name = "$" + t.pos;
                holes.add(new Var(t.pos, name));
                return new Name(t.pos, name);
            case "+", "*", "/", "%", "==", "!=", "<", "<=", ">", ">=":
                advance();
                return new Operator(t.pos, t.kind);
            case "(":
                advance();
                Expr inner = expr(DELIMITED);
                expect(")");
                return inner;
            case "|", "||": return lambda(ctx, false);
            case "{": return block();
            case "[", "#[":
                advance();
                var items = new ArrayList<Arg>();
                moreArgs(items, "]", false);
                return new Elements(t.pos, t.kind.equals("#["), items);
            case "#{": return dictionary();
            case "if": return branch(ctx.subject());
            case "match": return match(ctx.subject());
            default: throw syntax(t.pos);
        }
    }

    private Object literal(Token t) {
        return switch (t.kind) {
            case "true" -> true;
            case "false" -> false;
            case "nil" -> Values.NIL;
            case "string" -> t.text;
            case "integer" -> new BigInteger(t.text);
            case "decimal" -> {
                double d = Double.parseDouble(t.text);
                if (!Double.isFinite(d) && overflow < 0) overflow = t.pos;
                yield d;
            }
            default -> throw syntax(t.pos);
        };
    }

    private void moreArgs(List<Arg> args, String end, boolean call) {
        while (!at(end)) {
            args.add(arg(call));
            if (!take(",")) break;
        }
        expect(end);
    }

    private Arg arg(boolean call) {
        int pos = here().pos;
        boolean spread = take("..");
        Expr value = finishArg(holes.size(), here().pos, expr(DELIMITED), call, spread);
        return new Arg(pos, spread, value);
    }

    private Expr finishArg(int mark, int start, Expr value, boolean call, boolean spread) {
        // Grouping disappears during parsing. Only a bare placeholder
        // leaves both a Name and an unconsumed parameter in this region.
        if (value instanceof Name n && holes.size() > mark) {
            if (spread) throw syntax(n.pos());
            if (call) {
                holes.removeLast();
                return new Hole(n.pos());
            }
        }
        return wrap(mark, start, value);
    }

    private Dict dictionary() {
        int pos = expect("#{").pos;
        var entries = new ArrayList<Entry>();
        while (!at("}")) {
            Token t = here();
            if (at("name") && (next().kind.equals(",") || next().kind.equals("}"))) {
                advance();
                entries.add(new Entry(t.pos, new Lit(t.pos, t.text), new Name(t.pos, t.text)));
            } else {
                Expr key = region(DELIMITED);
                expect(":");
                entries.add(new Entry(t.pos, key, region(DELIMITED)));
            }
            if (!take(",")) break;
        }
        expect("}");
        return new Dict(pos, entries);
    }

    private Lambda lambda(Context ctx, boolean trailing) {
        Token t = advance();
        List<Pat> params = t.kind.equals("||") ? List.of() : patterns(false, new HashSet<>(), true);
        Context inner = trailing ? new Context(ctx.lines, ctx.beforeBlock, true) : ctx;
        return new Lambda(t.pos, params, suite(inner));
    }

    private If branch(Context subject) {
        int pos = expect("if").pos;
        Pat pat = null;
        if (take("let")) {
            pat = pattern(false, new HashSet<>());
            expect("=");
        }
        Expr condition = region(subject);
        Block yes = block();
        Expr no = null;
        if (take("else")) no = at("if") ? branch(subject) : block();
        return new If(pos, pat, condition, yes, no);
    }

    private Match match(Context ctx) {
        int pos = expect("match").pos;
        Expr subject = region(ctx);
        expect("{");
        var arms = new ArrayList<Arm>();
        while (!at("}")) {
            Pat pat = pattern(true, new HashSet<>());
            Expr guard = take("if") ? region(GUARD) : null;
            arms.add(new Arm(pat, guard, block()));
            take(",");
        }
        advance();
        return new Match(pos, subject, arms);
    }

    // Binding and matching use the same recursive structure. Share one
    // name set through the entire pattern or parameter list.
    private String bind(Token t, Set<String> names) {
        if (!t.kind.equals("_") && !names.add(t.text)) throw syntax(t.pos);
        return t.text;
    }

    private Rest rest(Set<String> names) {
        int pos = expect("..").pos;
        Token name = at("_") ? advance() : expect("name");
        return new Rest(pos, bind(name, names));
    }

    private List<Pat> patterns(boolean matching, Set<String> names, boolean params) {
        String end = params ? "|" : "]";
        var items = new ArrayList<Pat>();
        boolean sawRest = false;
        while (!at(end)) {
            if (sawRest && (params || at(".."))) throw syntax(here().pos);
            if (at("..")) {
                items.add(rest(names));
                sawRest = true;
            } else {
                items.add(pattern(matching, names));
            }
            if (!take(",")) break;
        }
        expect(end);
        return items;
    }

    private Pat pattern(boolean matching, Set<String> names) {
        Token t = here();
        if (take("name") || take("_")) {
            if (t.kind.equals("name") && take("(")) {
                if (!TAGS.contains(t.text)) throw syntax(t.pos);
                Pat inner = pattern(matching, names);
                expect(")");
                return new Tag(t.pos, t.text, inner);
            }
            return new Var(t.pos, bind(t, names));
        }
        if (take("[")) return new SeqPat(t.pos, patterns(matching, names, false));
        if (take("#{")) return dictPattern(t.pos, matching, names);
        if (!matching) throw syntax(t.pos);
        if (at("integer") || at("decimal") || at("-")) return numericPattern();
        if (take("true") || take("false") || take("nil") || take("string"))
            return new LitPat(t.pos, literal(t));
        throw syntax(t.pos);
    }

    private DictPat dictPattern(int pos, boolean matching, Set<String> names) {
        var fields = new ArrayList<Field>();
        var keys = new HashSet<String>();
        Rest rest = null;
        while (!at("}")) {
            if (rest != null) throw syntax(here().pos);
            if (at("..")) {
                rest = rest(names);
            } else {
                Token key = at("name") ? advance() : expect("string");
                if (!keys.add(key.text)) throw syntax(key.pos);
                Pat value;
                if (key.kind.equals("name") && !at(":")) {
                    value = new Var(key.pos, bind(key, names));
                } else {
                    expect(":");
                    value = pattern(matching, names);
                }
                fields.add(new Field(key.text, value));
            }
            if (!take(",")) break;
        }
        expect("}");
        return new DictPat(pos, fields, rest);
    }

    private Pat numericPattern() {
        int pos = here().pos;
        boolean negative = take("-");
        if (at("decimal")) {
            double d = (Double) literal(advance());
            return new LitPat(pos, negative && d != 0 ? -d : d);
        }
        BigInteger start = new BigInteger(expect("integer").text);
        if (negative) start = start.negate();
        if (!at("..") && !at("..=")) return new LitPat(pos, start);
        boolean inclusive = advance().kind.equals("..=");
        BigInteger end = null;
        if (inclusive || at("-") || at("integer")) {
            negative = take("-");
            end = new BigInteger(expect("integer").text);
            if (negative) end = end.negate();
        }
        return new RangePat(pos, start, end, inclusive);
    }
}
