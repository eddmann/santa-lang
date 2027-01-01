// Per-case transport for the standard process-based conformance driver.
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

static int fd;
static void send_all(const void *data, size_t n) {
    const char *p = data;
    while (n) {
        ssize_t sent = write(fd, p, n);
        if (sent <= 0) exit(70);
        p += sent;
        n -= sent;
    }
}
static void number(uint32_t n) {
    uint32_t net = htonl(n);
    send_all(&net, sizeof net);
}
static void string(const char *s) {
    size_t n = strlen(s);
    number(n);
    send_all(s, n);
}

int main(int argc, char **argv) {
    const char *sock = getenv("DONNER_SOCKET");
    struct sockaddr_un addr = {.sun_family = AF_UNIX};
    if (!sock || strlen(sock) >= sizeof addr.sun_path) return 70;
    strcpy(addr.sun_path, sock);
    fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0 || connect(fd, (struct sockaddr *)&addr, sizeof addr)) return 70;
    char *cwd = getcwd(NULL, 0);
    if (!cwd) return 70;
    // The conformance driver selects source or optimized mode per invocation.
    const char *library = getenv("SANTA_CONFORMANCE_LIBRARY");
    string(library ? library : "");
    string(cwd);
    free(cwd);
    number(argc - 1);
    for (int i = 1; i < argc; i++) string(argv[i]);
    char buf[16384];
    size_t n;
    // End stdin explicitly so the socket can acknowledge relayed output.
    while ((n = fread(buf, 1, sizeof buf, stdin))) {
        number(n);
        send_all(buf, n);
    }
    if (ferror(stdin)) return 70;
    number(0);
    FILE *input = fdopen(fd, "r");
    if (!input) return 70;
    for (;;) {
        int channel = fgetc(input);
        uint32_t size;
        if (channel == EOF || fread(&size, sizeof size, 1, input) != 1) return 70;
        size = ntohl(size);
        if (!channel) return size;
        FILE *output = channel == 1 ? stdout : stderr;
        while (size) {
            n = fread(buf, 1, size < sizeof buf ? size : sizeof buf, input);
            if (!n || fwrite(buf, 1, n, output) != n) return 70;
            size -= n;
        }
        if (fflush(output)) return 70;
        number(channel);
    }
}
