package donner;

import java.io.*;
import java.lang.classfile.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.Map;

final class Artifacts {
    static void inspect(Program program, PrintStream out) {
        for (byte[] file : program.classFiles()) inspect(ClassFile.of().parse(file), out);
    }

    private static void inspect(ClassModel model, PrintStream out) {
        for (var method : model.methods()) {
            out.println(method.methodName().stringValue() + method.methodType().stringValue());
            method.code().ifPresent(code -> code.forEach(element -> {
                if (element instanceof Instruction inst) out.println("  " + inst);
            }));
        }
    }

    static void build(Program program, String source, Path target) throws IOException {
        // The distribution is a self-contained runtime JAR. Append the compiled
        // module and retain original text for scalar diagnostic coordinates.
        var url = Main.class.getProtectionDomain().getCodeSource().getLocation();
        var path = Path.of(target.toAbsolutePath().toString());
        if (Files.exists(path)) throw new IOException("Output file exists: " + target);
        var tmp = Files.createTempFile(path.getParent(),".donner-",".jar");
        try {
            // Let the JDK ZIP provider copy existing compressed entries verbatim.
            // Inflating and recompressing the runtime (especially ICU) costs more
            // than compiling most programs. Only the two new entries need encoding.
            try (var input = url.openStream()) {
                Files.copy(input, tmp, StandardCopyOption.REPLACE_EXISTING);
            }
            try (var archive = FileSystems.newFileSystem(tmp, Map.of())) {
                Files.writeString(archive.getPath("/donner.source"), source, StandardCharsets.UTF_8);
                try (var out = new BufferedOutputStream(Files.newOutputStream(archive.getPath("/donner.program")))) {
                    program.writeTo(out);
                }
            }
            Files.move(tmp,path);
        } finally {
            Files.deleteIfExists(tmp);
        }
    }
}
