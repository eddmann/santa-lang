package donner;

import java.util.ArrayList;
import java.util.List;

/** A Santa diagnostic. Offsets count UTF-16 code units in decoded source. */
public class Fault extends RuntimeException {
    public record Frame(String function, int pos) {}

    // Runaway recursion leaves far more frames than anyone can read.
    private static final int EXHAUSTED_FRAMES = 4096;

    List<Modules.Source> sources = List.of();
    private final String code;
    private int pos = -1;
    private final List<Frame> frames = new ArrayList<>();

    // A failure inside a library function has no text of its own. The label of
    // the function that the program called and its arguments make up the message.
    private String message;
    private int label;
    private Object[] given = NONE;
    private static final Object[] NONE = {};

    public Fault(String code) { this(code, null); }

    public Fault(String code, String message) {
        super(null, null, false, false);
        this.code = code;
        this.message = message;
    }

    /** A site carries the label of a library function above the offset (see Fn). */
    public Fault(String code, long site) {
        this(code, null);
        at(site);
    }

    public String code() { return code; }
    public int pos() { return pos; }
    public List<Frame> frames() { return List.copyOf(frames); }

    @Override public String getMessage() {
        return message == null ? Messages.describe(code, label, given) : message;
    }

    /** Neither a message nor a position yet, so the operation that raised it can say more. */
    boolean open() { return message == null && pos < 0; }

    Fault say(String text) {
        message = text;
        return this;
    }

    Fault at(long site) {
        if (pos < 0) {
            pos = (int) site;
            label = Fn.label(site);
        }
        return this;
    }

    /** Keep the arguments of the failed call for the message. Only a Type error
     * describes them. Others must not hold on to values that fill the heap. */
    Fault given(long site, Object[] args) {
        if (message == null && code.equals("Type") && site != 0 && pos == (int) site && label == Fn.label(site)) given = args;
        return this;
    }

    /** Translate a failure of the JVM where evaluation can still see the call. */
    static Fault of(Throwable error) {
        return error instanceof Fault fault ? fault : new Fault("Resource");
    }

    Fault frame(String name, long offset) {
        if (name != null) {
            at(offset);
            if (code.equals("Resource") && frames.size() >= EXHAUSTED_FRAMES && !name.equals("<top-level>")) return this;
            frames.add(new Frame(name, frames.isEmpty() ? pos : (int) offset));
        }
        return this;
    }
}
