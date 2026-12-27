package donner;

import static donner.Ast.*;

import java.io.DataInput;
import java.io.DataInputStream;
import java.io.DataOutput;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/** Versioned class image with literals, binding descriptors and the section index.
 * As for ordinary JVM classes, load only trusted compiler output. */
final class Image {
    private static final int ORIGINAL = 0x444E5201, MAGIC = 0x444E5202;

    static void write(Program program, int methods, OutputStream stream) throws IOException {
        var out = new DataOutputStream(stream);
        out.writeInt(MAGIC);
        out.writeBoolean(program.library);
        bytes(out, program.classBytes());
        out.writeInt(methods);
        out.writeInt(program.constants.length);
        for (Object value : program.constants) writeConstant(out, value);
        writeSections(out, program.sections());
        out.writeInt(program.sources.size());
        for (String source : program.sources) bytes(out, source.getBytes(StandardCharsets.UTF_8));
        out.flush();
    }

    static Program read(InputStream stream) throws IOException {
        var in = new DataInputStream(stream);
        int version = in.readInt();
        if (version != MAGIC && version != ORIGINAL) throw new IOException("Incompatible Donner image");
        boolean library = in.readBoolean();
        byte[] code = bytes(in);
        int methods = in.readInt();
        Object[] constants = new Object[in.readInt()];
        for (int i = 0; i < constants.length; i++) constants[i] = readConstant(in);
        var sections = readSections(in);
        var sources = new ArrayList<String>();
        if (version != ORIGINAL) {
            for (int i = in.readInt(); i > 0; i--) sources.add(new String(bytes(in), StandardCharsets.UTF_8));
        }
        return new Program(code, constants, methods, sections, library, List.copyOf(sources));
    }

    private static void bytes(DataOutput out, byte[] data) throws IOException {
        out.writeInt(data.length);
        out.write(data);
    }

    private static byte[] bytes(DataInput in) throws IOException {
        byte[] data = new byte[in.readInt()];
        in.readFully(data);
        return data;
    }

    private static void writeSections(DataOutput out, List<Section> sections) throws IOException {
        out.writeInt(sections.size());
        for (Section section : sections) {
            out.writeUTF(section.name());
            out.writeUTF(section.attribute() == null ? "" : section.attribute());
            out.writeInt(section.pos());
            out.writeBoolean(section.block());
            out.writeInt(section.id());
            out.writeBoolean(section.nested());
            writeSections(out, section.sections());
        }
    }

    private static List<Section> readSections(DataInput in) throws IOException {
        var sections = new ArrayList<Section>();
        for (int i = in.readInt(); i > 0; i--) {
            String name = in.readUTF(), attr = in.readUTF();
            int pos = in.readInt();
            boolean block = in.readBoolean();
            int id = in.readInt();
            boolean nested = in.readBoolean();
            sections.add(new Section(name, attr.isEmpty() ? null : attr, pos, block, readSections(in), id, nested));
        }
        return List.copyOf(sections);
    }

    private static void writeConstant(DataOutput out, Object value) throws IOException {
        switch (value) {
            case null -> out.writeByte(0);
            case Boolean b -> { out.writeByte(1); out.writeBoolean(b); }
            case BigInteger n -> { out.writeByte(2); bytes(out, n.toByteArray()); }
            case Double d -> { out.writeByte(3); out.writeDouble(d); }
            case String s -> { out.writeByte(4); bytes(out, s.getBytes(StandardCharsets.UTF_8)); }
            case Scope.Declaration[] decls -> {
                out.writeByte(5);
                out.writeInt(decls.length);
                for (Scope.Declaration d : decls) {
                    out.writeUTF(d.name());
                    out.writeInt(d.item());
                    out.writeBoolean(d.function());
                    out.writeBoolean(d.mutable());
                }
            }
            case Var p -> {
                out.writeByte(6); out.writeInt(p.pos()); out.writeUTF(p.name());
            }
            case Rest p -> {
                out.writeByte(7); out.writeInt(p.pos()); out.writeUTF(p.name());
            }
            case Tag p -> {
                out.writeByte(8); out.writeInt(p.pos()); out.writeUTF(p.tag());
                writeConstant(out, p.inner());
            }
            case SeqPat p -> {
                out.writeByte(9); out.writeInt(p.pos()); out.writeInt(p.items().size());
                for (Pat part : p.items()) writeConstant(out, part);
            }
            case DictPat p -> {
                out.writeByte(10); out.writeInt(p.pos()); out.writeInt(p.fields().size());
                for (Field field : p.fields()) {
                    writeConstant(out, field.key());
                    writeConstant(out, field.pattern());
                }
                writeConstant(out, p.rest());
            }
            case LitPat p -> {
                out.writeByte(11); out.writeInt(p.pos()); writeConstant(out, p.value());
            }
            case RangePat p -> {
                out.writeByte(12); out.writeInt(p.pos());
                writeConstant(out, p.start());
                writeConstant(out, p.end());
                out.writeBoolean(p.inclusive());
            }
            default -> {
                if (value != Values.NIL) throw new IOException("Unsupported constant " + value.getClass());
                out.writeByte(13);
            }
        }
    }

    private static Object readConstant(DataInput in) throws IOException {
        return switch (in.readUnsignedByte()) {
            case 0 -> null;
            case 1 -> in.readBoolean();
            case 2 -> new BigInteger(bytes(in));
            case 3 -> in.readDouble();
            case 4 -> new String(bytes(in), StandardCharsets.UTF_8);
            case 5 -> {
                var decls = new Scope.Declaration[in.readInt()];
                for (int i = 0; i < decls.length; i++) {
                    decls[i] = new Scope.Declaration(in.readUTF(), in.readInt(), in.readBoolean(), in.readBoolean());
                }
                yield decls;
            }
            case 6 -> new Var(in.readInt(), in.readUTF());
            case 7 -> new Rest(in.readInt(), in.readUTF());
            case 8 -> new Tag(in.readInt(), in.readUTF(), (Pat) readConstant(in));
            case 9 -> {
                int pos = in.readInt();
                List<Pat> parts = new ArrayList<>();
                for (int i = in.readInt(); i > 0; i--) parts.add((Pat) readConstant(in));
                yield new SeqPat(pos, parts);
            }
            case 10 -> {
                int pos = in.readInt();
                List<Field> fields = new ArrayList<>();
                for (int i = in.readInt(); i > 0; i--) {
                    fields.add(new Field((String) readConstant(in), (Pat) readConstant(in)));
                }
                yield new DictPat(pos, fields, (Rest) readConstant(in));
            }
            case 11 -> new LitPat(in.readInt(), readConstant(in));
            case 12 -> new RangePat(in.readInt(), (BigInteger) readConstant(in),
                    (BigInteger) readConstant(in), in.readBoolean());
            case 13 -> Values.NIL;
            default -> throw new IOException("Invalid constant in Donner image");
        };
    }
}
