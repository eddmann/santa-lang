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
    final List<Modules.Source> sources;
    Map<String, Fn> accelerators = Map.of();
    final Object[] constants;
    /** Methods are numbered across all classes in order. */
    record Unit(byte[] bytes, int methods) {}
    private final List<Unit> classes;
    private final List<Section> sections;
    private final MethodHandle[] bodies;

    Program(List<Unit> classes, Object[] constants, List<Section> sections, boolean library,
            List<Modules.Source> sources) {
        this.sources = sources;
        this.classes = List.copyOf(classes);
        this.constants = constants;
        this.library = library;
        this.sections = sections;
        this.bodies = new MethodHandle[classes.stream().mapToInt(Unit::methods).sum()];
        var type = MethodType.methodType(Object.class, Context.class, Object[].class);
        int id = 0;
        try {
            for (Unit unit : classes) {
                var lookup = MethodHandles.lookup().defineHiddenClass(unit.bytes, true);
                for (int end = id + unit.methods; id < end; id++) {
                    bodies[id] = lookup.findStatic(lookup.lookupClass(), "body" + id, type);
                }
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
        return compile(source, path, false);
    }

    /** Core alone has no puzzle sections. */
    static Program compile(String source, Path path, boolean core) {
        return new Bytecode(core).compile(source, path, false);
    }

    public void writeTo(OutputStream out) throws IOException {
        Image.write(this, classes, out);
    }

    /** Load a trusted image containing JVM bytecode. */
    public static Program readFrom(InputStream in) throws IOException {
        return Image.read(in);
    }

    public List<Section> sections() { return sections; }
    /** The generated class files. Only a very large program needs more than one. */
    public List<byte[]> classFiles() { return classes.stream().map(unit -> unit.bytes.clone()).toList(); }

    public Session start(Map<String, Fn> host) {
        Session session = new Session(this, Standard.SCOPE);
        host.forEach((name, function) -> session.bind(name, function.labelled(name)));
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

    Object initialize(int id, Context importer) {
        var context = new Context(this, Standard.SCOPE, null, 0);
        try {
            return execute(id, context, null);
        } catch (Fault | StackOverflowError | OutOfMemoryError | ArithmeticException error) {
            Fault fault = Fault.of(error);
            // A caller's breakable cannot handle a transfer out of a module.
            if (fault instanceof Fn.Break) {
                var escaped = new Fault("Control", fault.pos());
                for (var frame : fault.frames()) escaped.frame(frame.function(), frame.pos());
                fault = escaped;
            }
            // The module has no frame. Its position belongs to the importing function.
            importer.pos = context.pos;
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
                if (path != null) library = new Bytecode(true).compile(Files.readString(Path.of(path)), null, true);
                else try (InputStream image = Program.class.getResourceAsStream("/standard.donner")) {
                    if (image != null) library = readFrom(new java.io.BufferedInputStream(image));
                    else try (InputStream stream = Program.class.getResourceAsStream("/standard.santa")) {
                        if (stream == null) throw new IOException("Missing /standard.santa");
                        String source = new String(stream.readAllBytes(), StandardCharsets.UTF_8);
                        library = new Bytecode(true).compile(source, null, true);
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
            rehearse();
            return session.definitions();
        }

        /** Report one failure before any program runs. The JVM initializes a class on first
         * use, and a class whose initializer overflows is lost for the rest of the process. */
        private static void rehearse() {
            try {
                Fn.apply(Fn.of(0, 0, _ -> { throw new StackOverflowError(); }), new Object[0], 0);
            } catch (Fault fault) {
                fault.frame("<top-level>", 0).getMessage();
            }
        }
    }
}
