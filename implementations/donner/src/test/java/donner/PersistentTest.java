package donner;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.nio.file.Files;
import static java.nio.charset.StandardCharsets.UTF_8;

final class PersistentTest {
    private static void check(boolean ok) { if (!ok) throw new AssertionError(); }

    public static void main(String[] args) throws Exception {
        var cache = new Persistent();
        Program a = cache.compile("42", null);
        for (int i=0; i<Persistent.CAPACITY-1; i++) cache.compile("100+"+i, null);
        check(cache.compile("42", null) == a);
        for (int i=0; i<Persistent.CAPACITY; i++) cache.compile("200+"+i, null);
        check(cache.compile("42", null) != a);

        var dir = Files.createTempDirectory("donner test ");
        try {
            Files.createDirectory(dir.resolve("second"));
            var source = """
                let mut i = 0
                let f = memoize(|x| { i = i + 1; read("data") })
                [f(1), f(1), i]
                """;
            Files.writeString(dir.resolve("first file"), source);
            Files.writeString(dir.resolve("second/file"), source);
            Files.writeString(dir.resolve("data"), "first");
            Files.writeString(dir.resolve("second/data"), "other");
            Files.writeString(dir.resolve("fault"), "1 / 0");
            var input = ":prepare first file\nfirst file\nsecond/file\nmissing\nfault\n:clear\nfirst file\n";
            var buffer = new ByteArrayOutputStream();
            var out = new PrintStream(buffer, true, UTF_8);
            int rc = Main.invoke(new String[]{"--persistent"},
                    new ByteArrayInputStream(input.getBytes(UTF_8)),out,out,dir,false,Read::request);
            String result = buffer.toString(UTF_8);
            check(rc == 0 && result.startsWith("{\"type\":\"ready\""));
            var done = result.lines().filter(s -> s.contains("\"type\":\"done\"")).toList();
            check(done.size()==7);
            check(done.get(0).contains("\"cache_hit\":false"));
            check(done.get(1).contains("\"cache_hit\":true"));
            check(done.get(2).contains("\"cache_hit\":true"));
            check(done.get(3).contains("\"exit\":1"));
            check(done.get(4).contains("\"exit\":2") && result.contains("Cannot divide by zero."));
            check(done.get(6).contains("\"cache_hit\":false"));
            check(result.lines().filter(s -> s.contains(Json.encode("[\"first\", \"first\", 1]"))).count()==2);
            check(result.contains(Json.encode("[\"other\", \"other\", 1]")));
        } finally {
            try (var paths = Files.walk(dir)) {
                for (var path : paths.sorted(java.util.Comparator.reverseOrder()).toList())
                    Files.delete(path);
            }
        }
        System.out.println("Persistent runner isolation, cache eviction and recovery passed");
    }
}
