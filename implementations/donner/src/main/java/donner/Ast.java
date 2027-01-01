package donner;

import java.math.BigInteger;
import java.util.List;

/** Positions are UTF-16 offsets in the decoded, BOM-stripped source. */
final class Ast {
    record Body(List<Expr> items) {}
    sealed interface Expr { int pos(); }
    record Lit(int pos, Object value) implements Expr {}
    record Import(int pos, String path, String written) implements Expr {}
    record Name(int pos, String name) implements Expr {}
    record Operator(int pos, String op) implements Expr {}
    record Hole(int pos) implements Expr {} // Only as a complete call argument
    record Section(int pos, String attribute, String name, Expr suite) implements Expr {}
    record Transfer(int pos, String kind, Expr value) implements Expr {}
    record Let(int pos, boolean mutable, Pat pattern, Expr value) implements Expr {}
    record Assign(int pos, String name, Expr value) implements Expr {}
    record Block(int pos, Body body) implements Expr {}
    record Unary(int pos, String op, Expr value) implements Expr {}
    // Includes ranges (null right for open ranges), pipes and composition
    record Binary(int pos, String op, Expr left, Expr right) implements Expr {}
    record Backtick(int pos, Expr left, Name function, Expr right) implements Expr {}
    record Index(int pos, Expr receiver, Expr key) implements Expr {}
    record Arg(int pos, boolean spread, Expr value) {}
    record Call(int pos, Expr callee, List<Arg> args) implements Expr {}
    record Elements(int pos, boolean set, List<Arg> items) implements Expr {}
    record Entry(int pos, Expr key, Expr value) {}
    record Dict(int pos, List<Entry> entries) implements Expr {}
    record Lambda(int pos, List<Pat> params, Expr body) implements Expr {}
    record If(int pos, Pat pattern, Expr condition, Block yes, Expr no) implements Expr {}
    record Arm(Pat pattern, Expr guard, Block body) {}
    record Match(int pos, Expr subject, List<Arm> arms) implements Expr {}

    sealed interface Pat { int pos(); }
    // "_" is the wildcard in both Var and Rest.
    record Var(int pos, String name) implements Pat {}
    record Rest(int pos, String name) implements Pat {}
    record Tag(int pos, String tag, Pat inner) implements Pat {}
    record SeqPat(int pos, List<Pat> items) implements Pat {}
    record Field(String key, Pat pattern) {}
    record DictPat(int pos, List<Field> fields, Rest rest) implements Pat {}
    record LitPat(int pos, Object value) implements Pat {}
    record RangePat(int pos, BigInteger start, BigInteger end, boolean inclusive) implements Pat {}
}
