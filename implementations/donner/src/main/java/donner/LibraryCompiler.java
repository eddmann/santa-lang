package donner;

import java.io.BufferedOutputStream;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

/** Compile the distribution library at build time using the same backend as user programs. */
public final class LibraryCompiler {
    public static void main(String[] args) throws IOException {
        var source = Files.readString(Path.of(args[0]));
        Program library = new Bytecode(true).compile(source, null, true);
        Files.createDirectories(Path.of(args[1]).toAbsolutePath().getParent());
        try (var out = new BufferedOutputStream(Files.newOutputStream(Path.of(args[1])))) {
            library.writeTo(out);
        }
    }
}
