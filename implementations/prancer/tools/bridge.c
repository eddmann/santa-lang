/* Small POSIX transport for the conformance suite. Every invocation sends
 * cwd, whitelisted environment, argv and raw stdin to a fresh BEAM worker.
 * No language processing, fixtures or expected results here. */
#define _POSIX_C_SOURCE 200809L
#include <arpa/inet.h>
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

static void fatal(const char *what) {
    perror(what);
    exit(70);
}

static void transfer(int fd, void *buffer, size_t count, int sending) {
    unsigned char *p = buffer;
    while (count) {
        ssize_t n = sending ? write(fd, p, count) : read(fd, p, count);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) fatal("bridge I/O");
        p += n;
        count -= (size_t)n;
    }
}

static void send_frame(int fd, void *buffer, size_t size) {
    if (size > UINT32_MAX) fatal("request too large");
    uint32_t header = htonl((uint32_t)size);
    transfer(fd, &header, sizeof header, 1);
    transfer(fd, buffer, size, 1);
}

static const char *env(const char *key) {
    const char *v = getenv(key);
    return v ? v : "";
}

int main(int argc, char **argv) {
    const char *socket_name = env("SANTA_PRANCER_SOCKET");
    struct sockaddr_un address = { .sun_family = AF_UNIX };
    if (!*socket_name || strlen(socket_name) >= sizeof address.sun_path) {
        fprintf(stderr, "Expected a local socket in SANTA_PRANCER_SOCKET\n");
        return 70;
    }
    strcpy(address.sun_path, socket_name);
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0 || connect(fd, (struct sockaddr *)&address, sizeof address) < 0)
        fatal("bridge connection");
    if (argc == 2 && !strcmp(argv[1], "--bridge-stop")) {
        send_frame(fd, "stop", 4);
        return 0;
    }

    int core = argc > 1 && !strcmp(argv[1], "--bridge-core");
    char *cwd = getcwd(NULL, 0), *request = NULL;
    size_t size = 0;
    FILE *s = open_memstream(&request, &size);
    if (!cwd || !s) fatal("request allocation");
    const char *metadata[] = {cwd, env("SANTA_CLI_SESSION_TOKEN"),
        env("SANTA_CONFORMANCE_AOC_ORIGIN"), env("SANTA_CONFORMANCE_LIBRARY")};
    fputc(core, s);
    uint32_t args = htonl((uint32_t)(argc - 1 - core));
    fwrite(&args, sizeof args, 1, s);
    for (size_t i = 0; i < sizeof metadata / sizeof *metadata; ++i)
        fwrite(metadata[i], 1, strlen(metadata[i]) + 1, s);
    for (int i = 1 + core; i < argc; ++i)
        fwrite(argv[i], 1, strlen(argv[i]) + 1, s);
    char bytes[8192];
    size_t got;
    while ((got = fread(bytes, 1, sizeof bytes, stdin)))
        fwrite(bytes, 1, got, s);
    if (ferror(stdin) || ferror(s) || fclose(s)) fatal("request bytes");
    send_frame(fd, request, size);
    free(request);
    free(cwd);

    for (;;) {
        uint32_t header;
        transfer(fd, &header, sizeof header, 0);
        size_t n = ntohl(header);
        unsigned char channel;
        if (n < 1) fatal("empty frame");
        transfer(fd, &channel, 1, 0);
        --n;
        if (channel == 2 && n == 1) {
            unsigned char status;
            transfer(fd, &status, 1, 0);
            return status;
        }
        if (channel > 1) fatal("invalid channel");
        while (n) {
            size_t m = n < sizeof bytes ? n : sizeof bytes;
            transfer(fd, bytes, m, 0);
            transfer(channel ? STDERR_FILENO : STDOUT_FILENO, bytes, m, 1);
            n -= m;
        }
        /* The next event must not pass this flush, including HTTP probes. */
        send_frame(fd, NULL, 0);
    }
}
