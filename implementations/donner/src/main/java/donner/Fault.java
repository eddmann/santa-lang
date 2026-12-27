package donner;

import java.util.ArrayList;
import java.util.List;

/** A Santa diagnostic. Offsets count UTF-16 code units in decoded source. */
public class Fault extends RuntimeException {
    public record Frame(String function, int pos) {}

    List<String> sources = List.of();
    private final String code;
    private int pos;
    private final List<Frame> frames = new ArrayList<>();

    public Fault(String code) { this(code, -1); }
    public Fault(String code, int pos) {
        super(switch (code) {
            case "Import" -> "Invalid, unavailable or cyclic module import";
            case "Syntax" -> "Invalid Santa syntax";
            case "Numeric" -> "Nonfinite decimal";
            case "Section" -> "Invalid section";
            case "Name" -> "Unknown or uninitialized binding";
            case "Immutable" -> "Assignment to immutable binding";
            case "Type" -> "Incompatible value type";
            case "Arity" -> "Too many arguments";
            case "Pattern" -> "Value does not match the required pattern";
            case "ZeroDivision" -> "Division by zero";
            case "Domain" -> "Argument outside the accepted domain";
            case "Empty" -> "Empty input";
            case "Hash" -> "Unhashable key or member";
            case "Regex" -> "Invalid regular expression";
            case "Control" -> "Uncaught control transfer";
            case "Resource" -> "Runtime resource limit exceeded";
            default -> code;
        }, null, false, false);
        this.code = code;
        this.pos = pos;
    }

    public String code() { return code; }
    public int pos() { return pos; }
    public List<Frame> frames() { return List.copyOf(frames); }

    Fault at(int offset) {
        if (pos < 0) pos = offset;
        return this;
    }

    Fault frame(String name, int offset) {
        if (name != null) {
            at(offset);
            frames.add(new Frame(name, frames.isEmpty() ? pos : offset));
        }
        return this;
    }
}
