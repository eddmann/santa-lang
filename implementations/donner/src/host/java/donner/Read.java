package donner;

import java.io.IOException;
import java.net.*;
import java.net.http.*;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.time.Duration;
import java.util.Set;
import java.util.regex.Pattern;
import static donner.Values.NIL;

/** File and network policy for one invocation. The test adapter injects its own transport. */
final class Read {
    private static final Pattern PUZZLE = Pattern.compile("aoc://([0-9]{4})/0*([1-9]|1[0-9]|2[0-5])");
    private static final Set<Integer> REDIRECT = Set.of(301,302,303,307,308);
    private static final Duration TIMEOUT = Duration.ofSeconds(20);
    private final Path directory;
    private final Transport transport;

    interface Transport {
        HttpResponse<byte[]> get(URI target, String session) throws IOException, InterruptedException;
    }

    private static class Web {
        static final HttpClient CLIENT = HttpClient.newBuilder().connectTimeout(TIMEOUT)
            .followRedirects(HttpClient.Redirect.NEVER).build();
    }

    static HttpResponse<byte[]> request(URI uri, String session) throws IOException, InterruptedException {
        var builder = HttpRequest.newBuilder(uri).timeout(TIMEOUT).GET();
        if (session != null) builder.header("Cookie", "session=" + session);
        return Web.CLIENT.send(builder.build(), HttpResponse.BodyHandlers.ofByteArray());
    }

    Read(Path directory, Transport transport) {
        this.directory = directory;
        this.transport = transport;
    }

    Object read(Object[] args) {
        if (!(args[0] instanceof String path)) throw new Fault("Type");
        try {
            if (path.startsWith("aoc:")) return puzzle(path);
            if (path.regionMatches(true, 0, "http:", 0, 5) ||
                path.regionMatches(true, 0, "https:", 0, 6)) {
                return fetch(URI.create(path), null);
            }
            return Files.readString(directory.resolve(path));
        } catch (IOException | IllegalArgumentException | SecurityException ex) {
            return NIL;
        } catch (InterruptedException ex) {
            Thread.currentThread().interrupt();
            return NIL;
        }
    }

    private Object puzzle(String path) throws IOException, InterruptedException {
        var m = PUZZLE.matcher(path);
        if (!m.matches() || Integer.parseInt(m.group(1)) < 2015) return NIL;
        String year = m.group(1), day = m.group(2);
        Path cache = directory.resolve("aoc" + year + "_day" + day + ".input");
        if (!Files.notExists(cache) && !Files.isDirectory(cache)) return Files.readString(cache);
        String session = System.getenv("SANTA_CLI_SESSION_TOKEN");
        if (session == null || session.isEmpty()) return NIL;
        URI url = URI.create("https://adventofcode.com/" + year + "/day/" + day + "/input");
        Object result = fetch(url, session);
        if (result instanceof String body) {
            try {
                store(cache, body);
            } catch (IOException | SecurityException ignored) {
                // The response is usable even with a read-only cache.
            }
        }
        return result;
    }

    /** The next run trusts the cache, so only a complete file may appear there. */
    private static void store(Path cache, String body) throws IOException {
        Path partial = Files.createTempFile(cache.toAbsolutePath().getParent(), "aoc-", ".tmp");
        try {
            Files.writeString(partial, body);
            Files.move(partial, cache, StandardCopyOption.ATOMIC_MOVE);
        } finally {
            Files.deleteIfExists(partial);
        }
    }

    private Object fetch(URI uri, String session) throws IOException, InterruptedException {
        for (int hops = 0; hops <= 5; hops++) {
            if (uri.getHost() == null || !("https".equalsIgnoreCase(uri.getScheme()) ||
                                          "http".equalsIgnoreCase(uri.getScheme()))) return NIL;
            var response = transport.get(uri, session);
            int code = response.statusCode();
            if (code >= 200 && code < 300)
                return StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(response.body())).toString();
            if (session != null || !REDIRECT.contains(code)) return NIL;
            String location = response.headers().firstValue("Location").orElse("");
            if (location.isBlank()) return NIL;
            // URI.resolve drops the final path component on query-only references.
            uri = location.startsWith("?")
                ? URI.create(uri.toString().split("[?#]", 2)[0] + location)
                : uri.resolve(location);
        }
        return NIL;
    }
}
