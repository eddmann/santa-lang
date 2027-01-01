"""Coordinate independent builds, tests and measurements from the repository root."""

import argparse
import hashlib
import json
import os
import re
import resource
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from registry import ENGINES, ROOT, SELECTORS, STANDARD, select
PYTHON = sys.executable


def run(*args, cwd=ROOT):
    print("+", *args, flush=True)
    subprocess.run(args, cwd=cwd, check=True)


def build(engine, folder, test):
    if engine in ("rudolph", "dancer"):
        # Both packages produce a binary called santa. The registry and all
        # consumers use distinct per-engine paths even with a shared Cargo config.
        flags = ("--release", "--locked", "--target-dir", folder / "target")
        run("cargo", "build", *flags, cwd=folder)
        if test:
            run("cargo", "test", *flags, cwd=folder)
    elif engine == "comet":
        run("make", "adapters", *(["test"] if test else []), cwd=folder)
    elif engine == "vixen":
        run("make", "all", "transport", *(["regression"] if test else []), cwd=folder)
    elif engine in ("donner", "dasher", "blitzen"):
        run("make", "test" if test else "all", cwd=folder)
    elif engine == "prancer":
        run("make", "bridge", *(["test"] if test else []), cwd=folder)
    else:
        run("make", "check" if test else "all", cwd=folder)


def payloads(engine, binary):
    """Identify the code behind launch scripts as well as the command itself."""
    folder = ROOT / "implementations" / engine
    paths = [binary]
    if engine == "comet":
        paths.append(folder / "build/comet")
    if engine == "donner":
        paths += [folder / "build/donner.jar", *sorted((folder / "build/test-classes").rglob("*.class"))]
    elif engine == "prancer":
        modules = sorted((folder / "ebin").glob("*.beam"))
        if not modules:
            raise ValueError("Missing Prancer modules")
        paths += [folder / "tools/launch", folder / "_build/bridge", *modules]
    else:
        paths += [binary.with_name("santa-core"),
                  binary.with_name("santa-mock" if engine == "cupid" else "santa-transport")]
    if engine == "dasher":
        # All three launchers share the module, library and Node host.
        paths += [folder / "build/dasher.wasm", folder / "build/standard.santa",
                  folder / "build/arguments.txt", folder / "host/main.cjs",
                  folder / "host/cli.cjs", folder / "host/bridge.js"]
    elif engine == "blitzen":
        # The shell launchers load Racket modules. Include the compiled code,
        # its sources and the warm conformance adapter in the receipt.
        paths += sorted(folder.rglob("*.rkt")) + sorted(folder.rglob("*.zo"))
        paths += [ROOT / "stdlib/arguments.txt", ROOT / "stdlib/standard.santa",
                  folder / "collects/santa/private/unicode.rktd",
                  folder / "tests/suite", folder / "tests/client.c"]
    return {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}


def verify(engine, binary, output, action):
    smoke = action == "smoke"
    # A mock adapter, never the production executable, receives synthetic credentials.
    selection = (
        [
            "--match",
            "^(library[.]|runner[.]good|host[.]console|syntax[.]comma|transport[.])",
        ]
        if smoke
        else []
    )
    core = ["--profile", "core", "--core-api", "--match", "^coreapi[.]"]
    cli = ["--profile", "cli", *selection]
    revision = (
        subprocess.run(
            ["git", "rev-parse", "HEAD"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        ).stdout.strip()
        if shutil.which("git")
        else ""
    )

    runtime = payloads(engine, binary)

    def check(label, exe, opts, mode="optimized"):
        report = output / (label + ".json")
        options = [*opts, "--library-mode", mode, "--report", report]
        if engine == "prancer" or (engine == "donner" and label != "transport"):
            cmd = [folder / "tools/check", ROOT, *options]
        elif engine == "blitzen" and label != "transport":
            # tests/suite takes the profile as its first positional argument.
            cmd = [folder / "tests/suite", *options[1:],
                   "--implementation-revision", revision or "source archive"]
        else:
            cmd = [
                PYTHON,
                "conformance/run.py",
                "--jobs",
                os.getenv("JOBS", "2"),
                "--implementation-revision",
                revision or "source archive",
                "--timeout",
                "90",
                *options,
                "--",
                exe,
            ]
        print("+", *cmd, flush=True)
        # A developer's local diagnostic setting must not disable the optimized pass.
        env = os.environ.copy()
        for key in (
            "SANTA_DANCER_FAST", "SANTA_DANCER_GC", "SANTA_DANCER_STATS",
            "SANTA_RUDOLPH_GENERAL", "SANTA_RUDOLPH_CACHE",
            "SANTA_RUDOLPH_GC_STRESS", "SANTA_RUDOLPH_GC_STATS",
            "SANTA_PRANCER_FAST",
        ):
            env.pop(key, None)
        subprocess.run(cmd, env=env, cwd=ROOT, check=True)
        if runtime != payloads(engine, binary):
            raise ValueError(f"{engine} changed during {label}")
        data = json.loads(report.read_text())
        data.update(engine=engine, runtime_sha256=runtime)
        report.write_text(json.dumps(data, indent=2) + "\n")

    folder = ROOT / "implementations" / engine
    adapter = binary.with_name("santa-core")
    if action == "compare-core":
        failed = []
        for mode in ("source", "optimized"):
            try:
                check(
                    "core-" + mode, adapter, ["--profile", "core", "--core-api"], mode
                )
            except subprocess.CalledProcessError:
                failed.append(mode)
        if failed:
            raise SystemExit(
                f"{engine}: failed Core checks in {', '.join(failed)} mode"
            )
        return

    check("core-api", adapter, core)
    if engine == "prancer":
        check("cli", binary, [*cli, "--mock-aoc"])
        return
    mock = "santa-mock" if engine == "cupid" else "santa-transport"
    check(
        "transport",
        binary.with_name(mock),
        ["--profile", "cli", "--mock-aoc", "--match", "^transport[.]"],
    )
    check("cli", binary, cli)


def examples(binary):
    for name, expected in json.loads(
        (ROOT / "examples/answers.json").read_text()
    ).items():
        path = ROOT / "examples" / name
        result = json.loads(
            subprocess.check_output([binary, "-o", "json", path], cwd=ROOT)
        )
        actual = (
            result["value"]
            if isinstance(expected, str)
            else [result[p]["value"] for p in ("part_one", "part_two")]
        )
        if actual != expected:
            raise SystemExit(f"{path}: expected {expected}, got {actual}")
        if isinstance(expected, list):
            run(binary, "-t", path)
        print("Passed", name)


def guide(binary):
    """Every result shown in the design guide must be what the engine prints."""
    text = (ROOT / "language/decisions.md").read_text(encoding="utf8")
    claims = 0
    for block in re.findall(r"^```santa\n(.*?)^```$", text, re.MULTILINE | re.DOTALL):
        lines = []
        for line in block.splitlines():
            code, _, expected = line.partition("  // ")
            source = "\n".join([*lines, code])
            if expected:
                actual = subprocess.check_output([binary, "-e", source], text=True, encoding="utf8").strip()
                if actual != expected:
                    raise SystemExit(f"{binary} {source!r}: expected {expected}, got {actual}")
                claims += 1
            else:
                lines.append(line)
    print("Passed", claims, "design guide results")


def launcher(binary):
    """Run the shipped command outside a UTF-8 locale, as in a container or cron.

    The conformance suite reaches Donner, Prancer and Blitzen through a warm process, so
    this is the only check of how their launchers treat text.
    """
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder).resolve()
        (folder / "é🎅.txt").write_text("→é", encoding="utf8")
        source = '[size("é🎅"), "é🎅", read("é🎅.txt")]'
        expected = '[2, "é🎅", "→é"]'
        (folder / "naïve.santa").write_text(source, encoding="utf8")
        for name in ("C", "en_US.ISO-8859-1", "missing.UTF-8"):
            env = {k: v for k, v in os.environ.items() if k != "LANG" and not k.startswith("LC_")}
            env["LC_ALL"] = name
            for args, stdin in (
                (["-e", source], b""),
                (["naïve.santa"], b""),
                ([], source.encode()),
            ):
                output = subprocess.run(
                    [binary, "-o", "json", *args], cwd=folder, env=env, input=stdin,
                    stdout=subprocess.PIPE, check=True,
                ).stdout
                value = json.loads(output.decode("utf8"))["value"]
                if value != expected:
                    raise SystemExit(f"{binary} {args} with LC_ALL={name}: expected {expected}, got {value}")
    print("Passed launcher locale checks")


def fresh(binary):
    """Fail in a new process of the shipped command each time.

    An earlier error can leave a warm process prepared for the next one, so the
    adapters that Donner, Prancer and Blitzen use for the full suite do not show this.
    """
    cases = "^(recursion[.]|messages[.](require|section|text_))"
    run(PYTHON, "conformance/run.py", "--timeout", "90", "--match", cases, "--", binary)


def partial_cache(engine, binary):
    """A puzzle input that cannot be saved in full must not reach the next run."""
    if engine == "prancer":
        return  # Its test adapter is a server, so tests/santac.sh covers this.
    body = b"0123456789abcde\n" * 8192

    class Puzzle(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    def limit():
        # Writes past 64 KiB fail as they would on a full disk.
        signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
        resource.setrlimit(resource.RLIMIT_FSIZE, (65536, 65536))

    mock = binary.with_name("santa-mock" if engine == "cupid" else "santa-transport")
    server = ThreadingHTTPServer(("127.0.0.1", 0), Puzzle)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    env = {
        **os.environ,
        "SANTA_CLI_SESSION_TOKEN": "synthetic",
        "SANTA_CONFORMANCE_AOC_ORIGIN": f"http://127.0.0.1:{server.server_port}",
    }
    try:
        with tempfile.TemporaryDirectory() as folder:
            for attempt in (limit, None):
                output = subprocess.check_output(
                    [mock, "-o", "json", "-e", 'size(read("aoc://2020/3") ?? "")'],
                    cwd=folder, env=env, preexec_fn=attempt,
                )
                value = json.loads(output)["value"]
                if value != str(len(body)):
                    raise SystemExit(f"{mock}: expected {len(body)} characters, got {value}")
                files = os.listdir(folder)
                if files != ([] if attempt else ["aoc2020_day3.input"]):
                    raise SystemExit(f"{mock}: unexpected cache files {files}")
    finally:
        server.shutdown()
    print("Passed partial cache check")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "action",
        choices=[
            "tinsel",
            "cli-path",
            "build",
            "test",
            "examples",
            "smoke",
            "conformance",
            "compare-core",
            "benchmark",
        ],
    )
    parser.add_argument("implementation", choices=SELECTORS)
    parser.add_argument("options", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if args.action == "benchmark":
        os.environ.pop("SANTA_RUDOLPH_GENERAL", None)
    selected = args.implementation
    if args.action == "cli-path":
        if selected not in ENGINES:
            parser.error("cli-path requires a single implementation")
        print(ROOT / "implementations" / selected / ENGINES[selected]["binary"])
        return
    for engine in select(selected):
        folder = ROOT / "implementations" / engine
        binary = folder / ENGINES[engine]["binary"]
        if args.action == "tinsel":
            target = Path(os.getenv("CARGO_TARGET_DIR", ROOT / "tooling/tinsel/target"))
            binary.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryDirectory(dir=binary.parent) as stage:
                helper = Path(stage) / "tinsel"
                shutil.copy2(target / "release/tinsel", helper)
                helper.replace(binary.with_name("tinsel"))
            continue
        output = ROOT / "build" / args.action / engine
        output.mkdir(parents=True, exist_ok=True)
        build(engine, folder, args.action == "test")
        if args.action in ("test", "smoke"):
            version = json.loads(
                subprocess.check_output([binary, "--version", "-o", "json"])
            )
            if version["reindeer"] != ENGINES[engine]["name"]:
                raise SystemExit(f"{binary} reported the wrong implementation: {version}")
            launcher(binary)
            fresh(binary)
            partial_cache(engine, binary)
        if args.action in ("smoke", "conformance", "compare-core"):
            verify(engine, binary, output, args.action)
        elif args.action in ("test", "examples"):
            examples(binary)
            if args.action == "test":
                guide(binary)
        elif args.action == "benchmark":
            run(
                PYTHON,
                "benchmarks/run.py",
                "--label",
                engine,
                "--report",
                output / "results.json",
                *(["--aot"] if engine == "rudolph" else []),
                *args.options,
                "--",
                binary,
            )


if __name__ == "__main__":
    main()
