package donner;

import java.io.*;
import java.nio.file.*;
import java.util.*;
import static donner.Json.object;
import static java.nio.charset.StandardCharsets.UTF_8;

public final class Main {
    private static final String HELP = """
        Santa 2.0 · Donner JVM compiler
          santa [options] [--] [FILE]     Read stdin when FILE is omitted
          santa [options] -e SOURCE       --eval inline source
          santa -t [options] [FILE]       --test examples
          santa -s -t [options] [FILE]    --slow include slow tests
          santa -o FORMAT                 --output text, json or jsonl
          santa -v | --version            Print version
          santa -h | --help               Show usage
          santa --persistent [-t [-s]]    Read file paths on stdin and stream JSONL
          santa compile FILE -o JAR       Create a standalone executable JAR
          santa bytecode FILE             Inspect JVM instructions
          santa fmt [options]             Format with Tinsel
          santa check [options]           Check with Tinsel
        """;

    static final class Options {
        boolean test, slow, version, help, core;
        String format = "text", eval, path;
        static Options parse(String[] args) throws IOException {
            var o = new Options();
            var seen = new HashSet<String>();
            for (int i = 0; i < args.length; i++) {
                String arg = args[i];
                String flag = switch (arg) {
                    case "--version" -> "-v";
                    case "--help" -> "-h";
                    case "--test" -> "-t";
                    case "--slow" -> "-s";
                    case "--output" -> "-o";
                    case "--eval" -> "-e";
                    default -> arg;
                };
                if (!seen.add(flag)) throw new IOException("Repeated option " + flag);
                switch (flag) {
                    case "-v" -> o.version = true;
                    case "-h" -> o.help = true;
                    case "-t" -> o.test = true;
                    case "-s" -> o.slow = true;
                    case "-e", "-o" -> {
                        if (++i == args.length) throw new IOException("Missing argument for " + flag);
                        if (flag.equals("-e")) o.eval = args[i];
                        else o.format = args[i];
                    }
                    default -> {
                        if (arg.equals("--")) ++i;
                        else if (arg.startsWith("-")) throw new IOException("Unknown option " + arg);
                        if (i != args.length - 1) throw new IOException("Expected a final source file");
                        o.path = args[i];
                    }
                }
            }
            if (o.test == false && o.slow || o.eval != null && o.path != null ||
                o.version && (o.test || o.eval != null || o.path != null) || o.help && args.length != 1 ||
                !Set.of("text","json","jsonl").contains(o.format)) throw new IOException("Invalid options");
            return o;
        }
    }

    /** Standard output cannot take more, so finish at once with a host failure. */
    private static final class Closed extends RuntimeException {
        Closed(IOException cause) { super(cause.getMessage(), cause, false, false); }
    }

    private static PrintStream output() {
        // PrintStream records an IOException but keeps going. This one gets through.
        return new PrintStream(new BufferedOutputStream(new FileOutputStream(FileDescriptor.out)) {
            @Override public void flush() {
                try {
                    super.flush();
                } catch (IOException error) {
                    throw new Closed(error);
                }
            }
            @Override public void write(byte[] data, int offset, int size) {
                try {
                    super.write(data, offset, size);
                } catch (IOException error) {
                    throw new Closed(error);
                }
            }
        }, true, UTF_8);
    }

    private static Map<String,Object> position(String src, List<Modules.Source> sources, int pos) {
        String file = null;
        for (var dependency : sources) {
            if (pos <= src.length()) break;
            pos -= src.length() + 1;
            src = dependency.text();
            file = dependency.file();
        }
        int line = 1, column = 1;
        for (int i = 0; i < pos && i < src.length();) {
            int ch = src.codePointAt(i);
            i += Character.charCount(ch);
            if (ch == 13 || ch == 10) {
                if (ch == 13 && i < src.length() && src.charAt(i) == 10) i++;
                line++;
                column = 1;
            } else column++;
        }
        var place = object("line",line,"column",column);
        if (file != null) place.put("file",file);
        return place;
    }

    private static String describe(Map<String,Object> place) {
        String point = place.get("line") + ":" + place.get("column");
        return place.containsKey("file") ? place.get("file") + ":" + point : point;
    }

    private static int diagnostic(Fault fault, String source, Runner runner,
                                  Options options, PrintStream out, PrintStream err) {
        var stack = new ArrayList<Map<String,Object>>();
        var positions = new HashMap<Integer,Map<String,Object>>(); // Recursion repeats a few sites.
        for (var frame : fault.frames()) {
            var entry = new LinkedHashMap<>(positions.computeIfAbsent(frame.pos(),
                pos -> position(source,fault.sources,pos)));
            entry.put("function",frame.function());
            stack.add(entry);
        }
        var location = position(source,fault.sources,fault.pos());
        var error = object("code",fault.code(),"message",fault.getMessage(),"location",location,"stack",stack);
        if (options.format.equals("text")) {
            err.printf("%s at %s · %s%n",fault.code(),describe(location),fault.getMessage());
            for (var frame : stack) err.printf("  %s at %s%n",frame.get("function"),describe(frame));
        } else if (runner == null || !runner.fail(error)) {
            error.put("type","error");
            out.println(Json.encode(error));
        }
        return 2;
    }

    public static void main(String[] args) {
        // System.out follows the locale and replaces what it cannot encode.
        var out = output();
        var err = new PrintStream(System.err, true, UTF_8);
        // A packaged JAR has no launcher to pass -Xss, and the default stack is
        // too small for the nested calls that §7.2 of the specification requires.
        new Thread(null, () -> System.exit(start(args, out, err)), "santa", 64L << 20).start();
    }

    private static int start(String[] args, PrintStream out, PrintStream err) {
        try {
            if (!decoded(args)) {
                err.println("santa: Arguments must be valid UTF-8");
                return 1;
            }
            return invoke(args, System.in, out, err, Path.of("").toAbsolutePath(), false, Read::request);
        } catch (Closed closed) {
            err.println("santa: Cannot write to standard output: " + closed.getMessage());
            return 1;
        } catch (RuntimeException | Error bug) {
            // This thread would otherwise end with exit status 0.
            bug.printStackTrace(err);
            return 70;
        }
    }

    // Java has already replaced malformed bytes. Look for the originals.
    private static boolean decoded(String[] args) {
        if (Arrays.stream(args).noneMatch(arg -> arg.indexOf(0xFFFD) >= 0)) return true;
        try {
            return !Modules.decode(Files.readAllBytes(Path.of("/proc/self/cmdline"))).invalid();
        } catch (IOException unknown) {
            return true;
        }
    }

    static int invoke(String[] args, InputStream in, PrintStream out, PrintStream err, Path cwd,
                      boolean core, Read.Transport transport) {
        return invoke(args, in, out, err, cwd, core, transport, null, false);
    }

    static int invoke(String[] args, InputStream in, PrintStream out, PrintStream err, Path cwd,
                      boolean core, Read.Transport transport, Persistent worker, boolean prepare) {
        long start = System.nanoTime();
        Runner runner = null;
        String source = "";
        Options options = new Options();
        try {
            boolean bundled = Main.class.getResource("/donner.program") != null;
            if (!bundled && !core && args.length > 0 && args[0].equals("--persistent"))
                return new Persistent().serve(Arrays.copyOfRange(args, 1, args.length), in, out, cwd, transport);
            boolean compile = !bundled && args.length == 4 && args[0].equals("compile") && args[2].equals("-o");
            boolean inspect = !bundled && args.length == 2 && args[0].equals("bytecode");
            options = Options.parse(compile || inspect ? new String[]{"--",args[1]} : args);
            options.core = core;
            if (options.help) { out.print(HELP); return 0; }
            if (options.version) {
                out.println(options.format.equals("text") ? "Donner 2.0.0" :
                    Json.encode(object("reindeer","Donner","version","2.0.0")));
                return 0;
            }
            if (bundled && (options.eval != null || options.path != null))
                throw new IOException("This JAR contains a compiled program");
            // Path drops a final slash, which names a directory.
            if (options.path != null && options.path.endsWith("/")) throw new IOException("Not a file: " + options.path);
            Path path = options.path == null ? null : cwd.resolve(options.path);
            Path base = path == null ? cwd : path.toAbsolutePath().getParent();
            Program program;
            if (bundled) {
                try (var binary = Main.class.getResourceAsStream("/donner.program");
                     var original = Main.class.getResourceAsStream("/donner.source")) {
                    source = new String(original.readAllBytes(),UTF_8);
                    program = Program.readFrom(new BufferedInputStream(binary));
                }
            } else {
                byte[] bytes = path != null ? Files.readAllBytes(path) :
                    options.eval != null ? options.eval.getBytes(UTF_8) : in.readAllBytes();
                var decoded = Modules.decode(bytes);
                source = decoded.source();
                if (decoded.invalid()) throw new Fault("Syntax",source.length());
                program = worker == null ? Program.compile(source,path,core) : worker.compile(source,path);
            }
            runner = new Runner(program,options,new Read(base,transport),out,start);
            if (prepare) return 0;
            if (inspect) Artifacts.inspect(program,out);
            else if (compile) Artifacts.build(program,source,cwd.resolve(args[3]));
            else return runner.run();
            return 0;
        } catch (IOException | InvalidPathException | SecurityException ex) {
            err.println("santa: " + ex.getMessage());
            return 1;
        } catch (Fault fault) {
            return diagnostic(fault,source,runner,options,out,err);
        } catch (StackOverflowError | OutOfMemoryError ex) {
            // Displaying or comparing a result happens outside any Santa call.
            var fault = new Fault("Resource",0);
            if (runner != null) fault.frame("<top-level>",0);
            return diagnostic(fault,source,runner,options,out,err);
        }
    }
}
