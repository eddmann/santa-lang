/* Test-only relay to one local Racket instance. No Santa parsing or semantics.
   Only run against a socket in your own private temporary directory. */
#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

static void transfer(int fd, void *buf, size_t n, int send) {
    char *p = buf;
    while (n) {
        ssize_t k = send ? write(fd, p, n) : read(fd, p, n);
        if (k < 0 && errno == EINTR) continue;
        if (k <= 0) { perror("test relay"); exit(125); }
        p += k;
        n -= k;
    }
}
static void field(int fd, char *s) {
    char absent[] = "";
    if (!s) s = absent;
    transfer(fd, s, strlen(s) + 1, 1);
}
int main(int argc, char **argv) {
    struct sockaddr_un addr = {.sun_family = AF_UNIX};
    char *path = getenv("BLITZEN_SOCKET");
    if (!path || strlen(path) >= sizeof(addr.sun_path)) return 125;
    strcpy(addr.sun_path, path);
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0 || connect(fd, (struct sockaddr *)&addr, sizeof(addr))) {
        perror("test socket"); return 125;
    }
    char *cwd = getcwd(NULL, 0);
    if (!cwd) return 125;
    field(fd, cwd);
    free(cwd);
    field(fd, getenv("SANTA_CLI_SESSION_TOKEN"));
    char *library = getenv("SANTA_CONFORMANCE_LIBRARY");
    field(fd, library ? "y" : "n");
    field(fd, library);
    dprintf(fd, "%d\n", argc-1);
    for (int i = 1; i < argc; ++i) field(fd, argv[i]);
    char buf[8192];
    size_t n;
    do {
        n = fread(buf, 1, sizeof(buf), stdin);
        uint32_t size = n;
        transfer(fd, &size, sizeof(size), 1);
        if (n) transfer(fd, buf, n, 1);
    } while (n);
    for (;;) {
        uint8_t channel;
        transfer(fd, &channel, 1, 0);
        if (channel > 2) return channel - 3;
        uint32_t size;
        transfer(fd, &size, sizeof(size), 0);
        while (size) {
            n = size > sizeof(buf) ? sizeof(buf) : size;
            transfer(fd, buf, n, 0);
            transfer(channel, buf, n, 1);
            size -= n;
        }
        /* Acknowledge only after stdout/stderr has actually been written. */
        transfer(fd, &channel, 1, 1);
    }
}
