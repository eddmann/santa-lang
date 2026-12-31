package donner;

import java.io.IOException;
import java.net.*;
import java.net.http.*;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Set;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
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
        HttpResponse<byte[]> get(URI target, String session, Duration limit) throws IOException, InterruptedException;
    }

    private static class Web {
        static final HttpClient CLIENT = HttpClient.newBuilder().connectTimeout(TIMEOUT)
            .followRedirects(HttpClient.Redirect.NEVER).build();
    }

    static HttpResponse<byte[]> request(URI uri, String session, Duration limit)
            throws IOException, InterruptedException {
        var builder = HttpRequest.newBuilder(uri).GET();
        if (session != null) builder.header("Cookie", "session=" + session);
        // The timeout of a request stops at the headers. Bound the body as well.
        var response = Web.CLIENT.sendAsync(builder.build(), HttpResponse.BodyHandlers.ofByteArray());
        try {
            return response.get(limit.toNanos(), TimeUnit.NANOSECONDS);
        } catch (TimeoutException slow) {
            throw new IOException(slow);
        } catch (ExecutionException failure) {
            if (failure.getCause() instanceof OutOfMemoryError exhausted) throw exhausted;
            throw new IOException(failure.getCause());
        } finally {
            response.cancel(true);
        }
    }

    Read(Path directory, Transport transport) {
        this.directory = directory;
        this.transport = transport;
    }

    Object read(Object[] args) {
        if (!(args[0] instanceof String path)) throw new Fault("Type");
        try {
            if (path.startsWith("aoc://")) return puzzle(path);
            if (path.regionMatches(true, 0, "http://", 0, 7) ||
                path.regionMatches(true, 0, "https://", 0, 8)) {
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
        // A separator would add a second cookie.
        if (session == null || !session.matches("[!-:<-~]+")) return NIL;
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
        long deadline = System.nanoTime() + TIMEOUT.toNanos();
        for (int hops = 0; hops <= 5; hops++) {
            if (uri.getHost() == null || !("https".equalsIgnoreCase(uri.getScheme()) ||
                                          "http".equalsIgnoreCase(uri.getScheme()))) return NIL;
            var response = transport.get(uri, session, Duration.ofNanos(deadline - System.nanoTime()));
            int code = response.statusCode();
            if (code >= 200 && code < 300)
                return StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(response.body())).toString();
            if (session != null || !REDIRECT.contains(code)) return NIL;
            String location = response.headers().firstValue("Location").orElse("");
            if (location.isBlank()) return NIL;
            uri = resolve(uri, URI.create(location));
        }
        return NIL;
    }

    // RFC 3986 §5.2. URI.resolve keeps a ".." above the root, merges adjacent
    // slashes and drops the last path component before a query-only reference.
    static URI resolve(URI base, URI target) {
        if (target.isOpaque()) return target;
        String path = target.getRawPath(), query = target.getRawQuery();
        boolean absolute = target.getScheme() != null || target.getRawAuthority() != null;
        if (!absolute && path.isEmpty()) {
            path = base.getRawPath();
            if (query == null) query = base.getRawQuery();
        } else if (!absolute && !path.startsWith("/")) {
            path = base.getRawPath().substring(0, base.getRawPath().lastIndexOf('/') + 1) + path;
        }
        if (!path.isEmpty() && !path.startsWith("/")) path = "/" + path;
        var kept = new ArrayList<String>();
        String last = "";
        for (String part : path.split("/", -1)) {
            if (part.equals("..") && kept.size() > 1) kept.removeLast();
            else if (!part.equals(".") && !part.equals("..")) kept.add(part);
            last = part;
        }
        if (last.equals(".") || last.equals("..")) kept.add("");
        String scheme = target.getScheme() == null ? base.getScheme() : target.getScheme();
        String authority = absolute ? target.getRawAuthority() : base.getRawAuthority();
        return URI.create(scheme + "://" + authority + String.join("/", kept) + (query == null ? "" : "?" + query));
    }
}
