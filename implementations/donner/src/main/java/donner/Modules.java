package donner;

import static donner.Ast.*;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.InvalidPathException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** Resolve the complete graph before generating code. Each source occupies
 * a distinct offset range including EOF, even after packaging the program. */
final class Modules {
    private final Map<Path, Body> files = new HashMap<>();
    final Map<Import, Body> targets = new HashMap<>();
    final List<String> sources = new ArrayList<>();
    private int nextOffset;

    record Decoded(String source, boolean invalid) {}

    static Decoded decode(byte[] bytes) {
        var chars = CharBuffer.allocate(bytes.length);
        var result = StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes), chars, true);
        String source = chars.flip().toString();
        if (source.startsWith("\uFEFF")) source = source.substring(1);
        return new Decoded(source, result.isError());
    }

    Body parse(String source, Path path) {
        if (path != null) path = path.toAbsolutePath().normalize();
        try {
            return visit(source, path, true);
        } catch (Fault fault) {
            fault.sources = sources;
            throw fault;
        }
    }

    private Body visit(String source, Path path, boolean entry) {
        if (path != null) files.put(path, null); // in progress
        int base = nextOffset;
        if (source.length() >= Integer.MAX_VALUE - base) throw new Fault("Resource", base);
        nextOffset += source.length() + 1;
        if (!entry) sources.add(source);
        Parser.Unit unit = Parser.parse(source, base);
        if (!entry && unit.firstSection() >= 0) throw new Fault("Section", unit.firstSection());
        for (Import site : unit.imports()) targets.put(site, resolve(path, site));
        if (path != null) files.put(path, unit.body());
        return unit.body();
    }

    private Body resolve(Path importer, Import site) {
        String name = site.path();
        if (importer == null || !(name.startsWith("./") || name.startsWith("../"))
                || !name.endsWith(".santa") || name.contains("\\")) {
            throw new Fault("Import", site.pos());
        }
        try {
            Path path = importer.resolveSibling(name).normalize();
            if (files.containsKey(path)) {
                Body body = files.get(path);
                if (body == null) throw new Fault("Import", site.pos());
                return body;
            }
            Decoded file = decode(Files.readAllBytes(path));
            if (file.invalid()) {
                sources.add(file.source());
                throw new Fault("Syntax", nextOffset + file.source().length());
            }
            return visit(file.source(), path, false);
        } catch (IOException | InvalidPathException | SecurityException error) {
            throw new Fault("Import", site.pos());
        }
    }
}
