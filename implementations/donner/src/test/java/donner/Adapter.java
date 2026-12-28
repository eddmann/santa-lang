package donner;

import java.io.IOException;
import java.net.URI;
import java.net.http.HttpResponse;
import java.nio.file.Path;
import java.time.Duration;
import java.util.Arrays;

/** Test-only transport. No non-loopback destination can reach the network. */
public class Adapter {
    static HttpResponse<byte[]> local(URI uri, String session, Duration limit)
            throws IOException, InterruptedException {
        if ("https".equals(uri.getScheme()) && "adventofcode.com".equals(uri.getRawAuthority())) {
            String endpoint = System.getenv("SANTA_CONFORMANCE_AOC_ORIGIN");
            if (endpoint == null) throw new IOException("No mock origin");
            uri = URI.create(endpoint + uri.getRawPath() +
                (uri.getRawQuery() == null ? "" : "?" + uri.getRawQuery()));
        } else if (session != null) throw new IOException("Unexpected cookie");
        if (!"127.0.0.1".equals(uri.getHost()) || !"http".equals(uri.getScheme()))
            throw new IOException("Only the loopback fixture is accessible");
        return Read.request(uri,session,limit);
    }

    public static void main(String[] args) {
        String library = System.getenv("SANTA_CONFORMANCE_LIBRARY");
        if (library != null) System.setProperty("donner.library",library);
        System.exit(Main.invoke(Arrays.copyOfRange(args,1,args.length), System.in, System.out,
            System.err,Path.of("").toAbsolutePath(),args[0].equals("--core"),Adapter::local));
    }
}
