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
    /** An imported file, named relative to the directory of the entry. */
    record Source(String file, String text) {}

    final List<Source> sources = new ArrayList<>();
    private final boolean core;
    private Path directory;
    private int nextOffset;

    Modules(boolean core) { this.core = core; }

    record Decoded(String source, boolean invalid) {}

    static Decoded decode(byte[] bytes) {
        var chars = CharBuffer.allocate(bytes.length);
        var result = StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes), chars, true);
        String source = chars.flip().toString();
        if (source.startsWith("\uFEFF")) source = source.substring(1);
        return new Decoded(source, result.isError());
    }

    Body parse(String source, Path path) {
        if (path != null) {
            path = path.toAbsolutePath().normalize();
            directory = path.getParent();
        }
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
        if (!entry) record(source, path);
        Parser.Unit unit;
        try {
            unit = Parser.parse(source, base);
        } catch (Fault fault) {
            throw fault.code().equals("Syntax") ? fault.say(Parser.unexpected(source, fault.pos() - base)) : fault;
        }
        if (entry && !core) Sections.validate(unit.sections());
        else if (!unit.sections().isEmpty()) {
            var first = unit.sections().getFirst();
            throw new Fault("Section", first.pos()).say(Messages.misplaced(first.name()));
        }
        for (Import site : unit.imports()) targets.put(site, resolve(path, site));
        if (path != null) files.put(path, unit.body());
        return unit.body();
    }

    private void record(String text, Path path) {
        String file = directory.relativize(path).toString();
        sources.add(new Source(file.replace(path.getFileSystem().getSeparator(), "/"), text));
    }

    private Body resolve(Path importer, Import site) {
        String name = site.path();
        if (importer == null || !(name.startsWith("./") || name.startsWith("../"))
                || !name.endsWith(".santa") || name.contains("\\")) {
            throw unavailable(site);
        }
        try {
            Path path = importer.resolveSibling(name).normalize();
            if (files.containsKey(path)) {
                Body body = files.get(path);
                if (body == null) throw new Fault("Import", site.pos())
                        .say("Importing " + site.written() + " leads back to itself.");
                return body;
            }
            Decoded file = decode(Files.readAllBytes(path));
            if (file.invalid()) {
                record(file.source(), path);
                throw new Fault("Syntax", nextOffset + file.source().length()).say(Messages.ENCODING);
            }
            return visit(file.source(), path, false);
        } catch (IOException | InvalidPathException | SecurityException error) {
            throw unavailable(site);
        }
    }

    private static Fault unavailable(Import site) {
        return new Fault("Import", site.pos()).say("Cannot import " + site.written() + ".");
    }
}
