package donner;

import java.io.*;
import java.net.UnixDomainSocketAddress;
import java.nio.channels.*;
import java.nio.file.Path;
import static java.nio.charset.StandardCharsets.UTF_8;

/** Reuse only the JVM and compiled library. Each call constructs a fresh CLI. */
public final class Worker {
    public static void main(String[] args) throws IOException {
        try (var server = ServerSocketChannel.open(java.net.StandardProtocolFamily.UNIX)) {
            server.bind(UnixDomainSocketAddress.of(args[0]));
            for (;;) {
                try (var client = server.accept()) {
                    handle(client, args[1].equals("core"));
                } catch (IOException ex) {
                    System.err.println(ex);
                }
            }
        }
    }

    private static String string(DataInputStream in) throws IOException {
        return new String(in.readNBytes(in.readInt()),UTF_8);
    }

    private static PrintStream stream(DataInputStream in, DataOutputStream out, int channel) {
        return new PrintStream(new OutputStream() {
            public void write(int b) throws IOException { write(new byte[]{(byte)b},0,1); }
            public void write(byte[] data,int offset,int size) throws IOException {
                out.writeByte(channel);
                out.writeInt(size);
                out.write(data,offset,size);
                // A write finishes only once the client has flushed it. In
                // particular, a following read can already observe stdout.
                out.flush();
                if (in.readInt() != channel) throw new IOException("invalid relay acknowledgment");
            }
        },true,UTF_8);
    }

    // Program caches the library once per JVM. Read the harness's actual
    // selection before the first invocation and refuse any later mismatch.
    private static String libraryPath;

    private static void selectLibrary(String path) throws IOException {
        if (libraryPath == null) {
            System.clearProperty("donner.source");
            if (path.isEmpty()) System.clearProperty("donner.library");
            else System.setProperty("donner.library", path);
            libraryPath = path;
        } else if (!path.equals(libraryPath)) {
            throw new IOException("Cannot change library in a running Donner worker");
        }
    }

    private static void handle(SocketChannel client, boolean core) throws IOException {
        var in = new DataInputStream(Channels.newInputStream(client));
        var out = new DataOutputStream(Channels.newOutputStream(client));
        selectLibrary(string(in));
        Path cwd = Path.of(string(in));
        String[] args = new String[in.readInt()];
        for (int i=0; i<args.length; i++) args[i] = string(in);
        var input = new ByteArrayOutputStream();
        for (int size; (size = in.readInt()) != 0;) {
            if (size < 0 || size > 16384) throw new IOException("invalid stdin frame");
            byte[] chunk = new byte[size];
            in.readFully(chunk);
            input.writeBytes(chunk);
        }
        var stdout = stream(in,out,1);
        var stderr = stream(in,out,2);
        int status;
        try {
            status = Main.invoke(args,new ByteArrayInputStream(input.toByteArray()),
                                 stdout,stderr,cwd,core,Adapter::local);
        } catch (Throwable t) {
            t.printStackTrace(stderr);
            status = 70;
        }
        out.writeByte(0);
        out.writeInt(status);
    }
}
