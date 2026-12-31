package donner;

import java.io.*;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.LinkedHashMap;

import static donner.Json.object;
import static java.nio.charset.StandardCharsets.UTF_8;

/** One trusted, sequential pipe. Only compiled programs survive between requests. */
final class Persistent {
    static final int CAPACITY = 32;
    private static final int MAX_SOURCE = 256 * 1024;
    private final LinkedHashMap<String,Program> cache = new LinkedHashMap<>(32, .75f, true);
    private boolean hit;

    Program compile(String source, Path path) {
        Program program = cache.get(source);
        hit = program != null;
        if (hit) return program;
        program = Program.compile(source, path);
        // The source string alone cannot identify a dependency graph.
        if (program.sources.isEmpty() && source.length() <= MAX_SOURCE) {
            cache.put(source, program);
            if (cache.size() > CAPACITY) cache.pollFirstEntry();
        }
        return program;
    }

    int serve(String[] flags, InputStream in, PrintStream out, Path cwd, Read.Transport transport)
            throws IOException {
        for (String flag : flags) {
            switch (flag) {
                case "-t", "--test", "-s", "--slow" -> {}
                default -> throw new IOException("Expected --persistent [-t [-s]]");
            }
        }
        Main.Options.parse(flags);
        var args = Arrays.copyOf(flags, flags.length + 4);
        args[flags.length] = "-o";
        args[flags.length + 1] = "jsonl";
        args[flags.length + 2] = "--";
        // A class that fails to initialize on a full stack or heap is lost to all later
        // requests. This one loads and initializes what every request needs.
        var nowhere = new PrintStream(OutputStream.nullOutputStream());
        Main.invoke(new String[]{"-o", "jsonl", "-e", "puts(1.5); 1 / 0"}, InputStream.nullInputStream(), nowhere, nowhere,
                cwd, false, transport);
        var reader = new BufferedReader(new InputStreamReader(in, UTF_8.newDecoder()));
        out.println(Json.encode(object("type","ready","protocol",1)));
        long id = 0;
        while (!out.checkError()) {
            String line = reader.readLine();
            if (line == null) return 0;
            boolean prepare = line.startsWith(":prepare ");
            String path = prepare ? line.substring(9) : line;
            hit = false;
            int code;
            var errors = new ByteArrayOutputStream();
            try (var err = new PrintStream(errors, true, UTF_8)) {
                if (line.equals(":clear")) {
                    cache.clear();
                    code = 0;
                } else if (path.isEmpty()) {
                    err.println("santa: Expected a file path");
                    code = 1;
                } else {
                    args[args.length - 1] = path;
                    code = Main.invoke(args, InputStream.nullInputStream(), out, err, cwd,
                            false, transport, this, prepare);
                }
            }
            var done = object("type","done","id",++id,"exit",code,"cache_hit",hit);
            if (errors.size() != 0) done.put("stderr",errors.toString(UTF_8));
            out.println(Json.encode(done));
        }
        return 1;
    }
}
