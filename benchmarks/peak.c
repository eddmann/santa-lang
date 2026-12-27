// Start each measurement from a small process. Forking the Python driver
// directly would include its own resident set in the child's high-water mark.
#include <stdio.h>
#include <sys/wait.h>
#include <sys/resource.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 2) return 1;
    pid_t pid = fork();
    if (pid < 0) return 1;
    if (!pid) {
        execvp(argv[1], argv + 1);
        _exit(127);
    }
    struct rusage usage;
    int status;
    if (wait4(pid, &status, 0, &usage) < 0 || !WIFEXITED(status) || WEXITSTATUS(status))
        return 1;
    fprintf(stderr, "\n%ld\n", usage.ru_maxrss);
    return 0;
}
