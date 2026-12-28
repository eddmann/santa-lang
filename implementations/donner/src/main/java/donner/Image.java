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
    private static final int MAGIC = 0x444E5203;

    static void write(Program program, List<Program.Unit> classes, OutputStream stream) throws IOException {
        var out = new DataOutputStream(stream);
        out.writeInt(MAGIC);
        out.writeBoolean(program.library);
        out.writeInt(classes.size());
        for (var unit : classes) {
            bytes(out, unit.bytes());
            out.writeInt(unit.methods());
        }
        out.writeInt(program.constants.length);
        for (Object value : program.constants) writeConstant(out, value);
        writeSections(out, program.sections());
        out.writeInt(program.sources.size());
        for (var source : program.sources) {
            bytes(out, source.file().getBytes(StandardCharsets.UTF_8));
            bytes(out, source.text().getBytes(StandardCharsets.UTF_8));
        }
        out.flush();
    }

    static Program read(InputStream stream) throws IOException {
        var in = new DataInputStream(stream);
        if (in.readInt() != MAGIC) throw new IOException("Incompatible Donner image");
        boolean library = in.readBoolean();
        var classes = new ArrayList<Program.Unit>();
        for (int i = in.readInt(); i > 0; i--) classes.add(new Program.Unit(bytes(in), in.readInt()));
        Object[] constants = new Object[in.readInt()];
        for (int i = 0; i < constants.length; i++) constants[i] = readConstant(in);
        var sections = readSections(in);
        var sources = new ArrayList<Modules.Source>();
        for (int i = in.readInt(); i > 0; i--) {
            String file = new String(bytes(in), StandardCharsets.UTF_8);
            sources.add(new Modules.Source(file, new String(bytes(in), StandardCharsets.UTF_8)));
        }
        return new Program(classes, constants, sections, library, List.copyOf(sources));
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

    private static void items(DataOutput out, Iterable<Object> values, int size) throws IOException {
        out.writeInt(size);
        for (Object value : values) writeConstant(out, value);
    }

    private static List<Object> items(DataInput in) throws IOException {
        var values = new ArrayList<Object>();
        for (int i = in.readInt(); i > 0; i--) values.add(readConstant(in));
        return values;
    }

    private static void writeSections(DataOutput out, List<Section> sections) throws IOException {
        out.writeInt(sections.size());
        for (Section section : sections) {
            out.writeUTF(section.name());
            out.writeUTF(section.attribute() == null ? "" : section.attribute());
            out.writeInt(section.pos());
            out.writeBoolean(section.block());
            out.writeInt(section.id());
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
            sections.add(new Section(name, attr.isEmpty() ? null : attr, pos, block, readSections(in), id));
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
            case Values.Vec v -> { out.writeByte(14); items(out, v, v.size()); }
            case Values.Bag s -> { out.writeByte(15); items(out, s, s.size()); }
            case Values.Dict d -> { out.writeByte(16); items(out, d, d.size()); }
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
            case 14 -> Values.Vec.from(items(in));
            case 15 -> {
                var set = new Values.Bag();
                for (Object item : items(in)) set = set.add(item);
                yield set;
            }
            case 16 -> {
                var dict = new Values.Dict();
                for (Object pair : items(in)) dict = dict.put(((Values.Vec) pair).get(0), ((Values.Vec) pair).get(1));
                yield dict;
            }
            default -> throw new IOException("Invalid constant in Donner image");
        };
    }
}
