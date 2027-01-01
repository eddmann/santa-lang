"""Run unmodified Core and Runner sources over UART and check the returned Santa JSON."""
import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import re
import select
import struct
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "conformance"))
import run

SMOKE = (
    "operator.plus", "range.exclusive", "scope.capture", "scope.mut", "lazy.map",
    "lazy.filter", "library.ints", "dict.missing", "text.family", "text.accent",
    "predicates.sequence", "tags.unknown", "syntax.comma", "imports.function",
    "imports.stdlib", "coreapi.part",
)


def field(data):
    return struct.pack("<I", len(data)) + data


def request(case):
    flags = 1  # section-free Core
    if case.get("profile") == "runner":
        options = set(case.get("flags", []))
        if options - {"-t", "-s"}:
            raise ValueError("unsupported Runner flags")
        flags = (2 if "-t" in options else 0) | (4 if "-s" in options else 0)
    body = bytearray([flags])
    body.extend(field(case["source"].encode()))
    for name, value in case.get("files", {}).items():
        body.extend(field(name.encode()))
        body.extend(field(run.fixture_bytes(value)))
    if len(body) > 32768:
        raise ValueError("program and virtual files exceed the device packet size")
    return b"\0" + field(body)


class Console:
    def __init__(self, reader, writer, timeout):
        self.reader, self.writer = reader, writer
        self.timeout = timeout
        self.buffer = bytearray()

    def more(self):
        delay = self.deadline - time.monotonic()
        if delay <= 0 or not select.select([self.reader], [], [], delay)[0]:
            raise TimeoutError(f"UART timeout, last bytes {self.buffer[-256:]!r}")
        chunk = os.read(self.reader.fileno(), 4096)
        if not chunk:
            raise EOFError(f"UART closed, last bytes {self.buffer[-256:]!r}")
        self.buffer.extend(chunk)
        if len(self.buffer) > 2 ** 20:
            raise ValueError("oversized device response")

    def take(self, n):
        while len(self.buffer) < n:
            self.more()
        value = self.buffer[:n]
        del self.buffer[:n]
        return value

    def until(self, marker):
        while marker not in self.buffer:
            self.more()
        return self.take(self.buffer.index(marker) + len(marker))

    def send(self, case):
        self.deadline = time.monotonic() + self.timeout
        self.until(b"vixen> ")
        # A pipe can feed QEMU faster than a physical 115200-baud UART.
        # Pace long frames so the simulated receiver can drain its FIFO.
        packet = request(case)
        for start in range(0, len(packet), 64):
            if start:
                time.sleep(64 * 10 / 115200)
            self.writer.write(packet[start:start + 64])
            self.writer.flush()
        header = self.until(b"\n").split()
        if len(header) != 7 or header[0] != b"RESULT":
            raise ValueError(f"bad response header {header!r}")
        status, size, micros, stack, free, low = map(int, header[1:])
        return status, self.take(size).decode(), dict(
            device_us=micros, stack_unused_bytes=stack, free_bytes=free, low_bytes=low
        )


@contextlib.contextmanager
def connect(args):
    if args.port:
        import serial
        with serial.Serial(args.port, 115200, write_timeout=args.timeout) as uart:
            print("Reset the board to begin.", flush=True)
            yield Console(uart, uart, args.timeout)
        return
    command = [
        "qemu-system-xtensa", "-machine", "esp32s3", "-m", "8M",
        "-nographic", "-monitor", "none", "-serial", "stdio", "-no-reboot",
        "-drive", f"file={args.image},if=mtd,format=raw,snapshot=on",
    ]
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        try:
            yield Console(proc.stdout, proc.stdin, args.timeout)
        finally:
            proc.kill()


def exchange(console, case, restart, retries):
    """Retry an unanswered QEMU transfer once, always on a fresh boot."""
    try:
        return console, console.send(case)
    except TimeoutError as exc:
        if restart is None:
            raise
        retries[case["id"]] = str(exc)
        print("UART timeout, restarting QEMU", flush=True)
        console = restart()
        return console, console.send(case)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    connection = parser.add_mutually_exclusive_group(required=True)
    connection.add_argument("--image", type=Path, help="merged QEMU flash image")
    connection.add_argument("--port", help="physical UART0 device, requires pyserial")
    parser.add_argument("--suite", choices=("core", "runner"), default="core",
                        help="Runner selects just the additional section cases")
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--match", help="case ID regex, Core defaults to the smoke suite")
    selection.add_argument("-e", "--eval", help="one program, print raw JSON")
    parser.add_argument("--report", type=Path)
    parser.add_argument("--timeout", type=float, default=30)
    parser.add_argument("--retry-timeout", action="store_true",
                        help="retry a timed-out fixture once on a fresh QEMU boot")
    args = parser.parse_args()
    if args.retry_timeout and (args.port or args.eval is not None):
        parser.error("--retry-timeout is only available for QEMU fixture runs")
    if args.report and args.eval is not None:
        parser.error("--report requires a suite, omit --eval")
    if not args.timeout > 0:
        parser.error("--timeout must be positive")
    if args.eval is not None:
        with connect(args) as console:
            status, result, metrics = console.send({"source": args.eval, "profile": args.suite})
            print(result)
            print(metrics, file=sys.stderr)
        return status
    runner = args.suite == "runner"
    match = args.match or ("." if runner else "^(" + "|".join(map(re.escape, SMOKE)) + ")$")
    output = subprocess.check_output([
        sys.executable, ROOT / "conformance/run.py", "--dump", "--profile", args.suite,
        *([] if runner else ["--core-api"]), "--match", match,
    ])
    cases = [json.loads(line) for line in output.splitlines()]
    if runner:
        cases = [c for c in cases if c.get("profile") == "runner"]
    if not cases:
        parser.error("no matching cases")
    if not runner and not args.match and {c["id"] for c in cases} != set(SMOKE):
        raise ValueError("Core smoke inventory has changed")
    report = {
        "target": "uart" if args.port else "qemu",
        "suite": args.suite,
        "timeout": args.timeout,
        "selected": len(cases),
        "retried_timeouts": {},
        "results": {},
    }
    if args.image and args.report:
        report["image_sha256"] = hashlib.sha256(args.image.read_bytes()).hexdigest()
    results = report["results"]
    try:
        with contextlib.ExitStack() as stack:
            def boot():
                stack.close()
                return stack.enter_context(connect(args))

            console = boot()
            for case in cases:
                name = case["id"]
                print(name, end=" ", flush=True)
                try:
                    console, (status, answer, metrics) = exchange(
                        console, case, boot if args.retry_timeout else None,
                        report["retried_timeouts"],
                    )
                except (OSError, EOFError, ValueError) as exc:
                    # Framing can no longer be trusted. Keep the failing ID
                    # in the partial report, then abort this boot.
                    results[name] = {"error": f"{type(exc).__name__}: {exc}"}
                    raise
                try:
                    observation = run.compare(case, status, answer)
                    if observation:
                        run.messages.check(case, observation)
                    error = None
                except (ValueError, KeyError, AssertionError, TypeError) as exc:
                    error = str(exc) or type(exc).__name__
                results[name] = dict(error=error, **metrics)
                print("PASS" if not error else "FAIL " + error, flush=True)
    finally:
        if args.report:
            args.report.write_text(json.dumps(report, indent=2) + "\n")
    passed = sum(r["error"] is None for r in results.values())
    print(f"{passed}/{len(cases)} {args.suite.title()} cases passed")
    return int(passed != len(cases))


if __name__ == "__main__":
    sys.exit(main())
