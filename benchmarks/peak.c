// Start each measurement from a small process. Forking the Python driver
// directly would include its own resident set in the child's high-water mark.
// The last stderr line is the peak in KiB, whatever became of the child.
#include <signal.h>
#include <stdio.h>
#include <sys/wait.h>
#include <sys/resource.h>
#include <unistd.h>

static volatile pid_t child;

static void stop(int number) {
    (void)number;
    kill(child, SIGKILL);
}

int main(int argc, char **argv) {
    if (argc < 2) return 1;
    child = fork();
    if (child < 0) return 1;
    if (!child) {
        execvp(argv[1], argv + 1);
        _exit(127);
    }
    signal(SIGTERM, stop); // lets a driver end the run and still get the peak
    struct rusage usage;
    int status;
    if (wait4(child, &status, 0, &usage) < 0) return 1;
    fprintf(stderr, "\n%ld\n", usage.ru_maxrss);
    if (WIFEXITED(status)) return WEXITSTATUS(status);
    // Pass on the signal, so that the driver sees a CPU limit as one.
    signal(WTERMSIG(status), SIG_DFL);
    raise(WTERMSIG(status));
    return 1;
}
