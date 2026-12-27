package donner;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.UncheckedIOException;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;

/** Reusable compiled code. Each start creates a fresh program environment. */
public final class Program {
    final boolean library;
    final List<String> sources;
    Map<String, Fn> accelerators = Map.of();
    final Object[] constants;
    private final byte[] bytes;
    private final List<Section> sections;
    private final MethodHandle[] bodies;

    Program(byte[] bytes, Object[] constants, int count, List<Section> sections, boolean library,
            List<String> sources) {
        this.sources = sources;
        this.bytes = bytes;
        this.constants = constants;
        this.library = library;
        this.sections = sections;
        this.bodies = new MethodHandle[count];
        try {
            var lookup = MethodHandles.lookup().defineHiddenClass(bytes, true);
            var type = MethodType.methodType(Object.class, Context.class, Object[].class);
            for (int i = 0; i < count; i++) {
                bodies[i] = lookup.findStatic(lookup.lookupClass(), "body" + i, type);
            }
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    public static Program compile(String source) {
        return compile(source, null);
    }

    /** Compile source with a file origin for relative imports. */
    public static Program compile(String source, Path path) {
        try {
            return new Bytecode().compile(source, path, false);
        } catch (StackOverflowError | OutOfMemoryError exhausted) {
            throw new Fault("Resource", 0);
        } catch (IllegalArgumentException limit) {
            // java.lang.classfile reports oversized Code and CONSTANT_Utf8
            // entries as argument errors. Preserve unrelated compiler faults.
            String message = String.valueOf(limit.getMessage());
            if (message.startsWith("Code length ") || message.equals("string too long")
                    || message.startsWith("Constant pool is too large")) {
                throw new Fault("Resource", 0);
            }
            throw limit;
        }
    }

    public void writeTo(OutputStream out) throws IOException {
        Image.write(this, bodies.length, out);
    }

    /** Load a trusted image containing JVM bytecode. */
    public static Program readFrom(InputStream in) throws IOException {
        return Image.read(in);
    }

    public List<Section> sections() { return sections; }
    public byte[] classBytes() { return bytes.clone(); }

    public Session start(Map<String, Fn> host) {
        Session session = new Session(this, Standard.SCOPE);
        host.forEach(session::bind);
        return session;
    }

    Object execute(int id, Context context, Object[] args) {
        try {
            return (Object) bodies[id].invokeExact(context, args);
        } catch (RuntimeException | Error cause) {
            throw cause;
        } catch (Throwable impossible) {
            throw new AssertionError(impossible);
        }
    }

    Object initialize(int id) {
        var context = new Context(this, Standard.SCOPE, null, 0);
        try {
            return execute(id, context, null);
        } catch (Fault fault) {
            // A caller's breakable cannot handle a transfer out of a module.
            if (fault instanceof Fn.Break) {
                var escaped = new Fault("Control", fault.pos());
                for (var frame : fault.frames()) escaped.frame(frame.function(), frame.pos());
                fault = escaped;
            }
            throw fault.at(context.pos);
        }
    }

    static boolean standard(String name, Object value) {
        return Standard.OPTIMIZED && Standard.SCOPE.lookup(name).read() == value;
    }

    private static final class Standard {
        static final boolean OPTIMIZED = System.getProperty("donner.library") == null
                && !Boolean.getBoolean("donner.source");
        static final Scope SCOPE = load();

        private static Scope load() {
            Program library;
            try {
                String path = System.getProperty("donner.library");
                if (path != null) library = new Bytecode().compile(Files.readString(Path.of(path)), null, true);
                else try (InputStream image = Program.class.getResourceAsStream("/standard.donner")) {
                    if (image != null) library = readFrom(new java.io.BufferedInputStream(image));
                    else try (InputStream stream = Program.class.getResourceAsStream("/standard.santa")) {
                        if (stream == null) throw new IOException("Missing /standard.santa");
                        String source = new String(stream.readAllBytes(), StandardCharsets.UTF_8);
                        library = new Bytecode().compile(source, null, true);
                    }
                }
            } catch (IOException error) {
                throw new UncheckedIOException(error);
            }

            if (OPTIMIZED) {
                library.accelerators = Fast.operations();
            }
            Session session = new Session(library, Services.scope());
            session.run();
            return session.definitions();
        }
    }
}
