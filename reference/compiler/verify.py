"""Check compiled WebAssembly with the canonical Santa 2.0 protocol."""
import argparse
import concurrent.futures
import hashlib
import json
import os
from pathlib import Path
import re
import selectors
import subprocess
import sys
import threading

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "conformance"))
import protocol


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile", choices=["core", "runner"])
    parser.add_argument("--library", choices=["optimized", "source"], default="optimized")
    parser.add_argument("--compiler", type=Path, default=ROOT / "build/wasm/c3.wasm")
    parser.add_argument("--report", type=Path)
    parser.add_argument("--match", default=".")
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--timeout", type=int, default=90)
    opts = parser.parse_args()
    if min(opts.jobs, opts.timeout) < 1:
        parser.error("use a positive job count and timeout")
    if not opts.compiler.is_file():
        parser.error("missing compiler, run make bootstrap-compiler first")
    run = opts.profile == "runner"
    extra = ["--group", "runner"] if run else ["--core-api"]
    raw = subprocess.check_output([sys.executable, ROOT / "conformance/run.py",
                                   "--dump", "--profile", opts.profile, *extra])
    match = re.compile(opts.match)
    cases = [c for c in map(json.loads, raw.splitlines()) if match.search(c["id"])]
    if not cases:
        parser.error("no cases matched")
    command = ["node", "--stack-size=32768", HERE / "worker.cjs", opts.compiler.resolve(), opts.library]
    library = ROOT / "stdlib/standard.santa"
    if opts.library == "source" and os.getenv("SANTA_CONFORMANCE_LIBRARY"):
        library = Path(os.environ["SANTA_CONFORMANCE_LIBRARY"]).resolve()
    if not library.is_file():
        parser.error(f"missing standard library {library}")
    env = dict(os.environ, SANTA_CONFORMANCE_LIBRARY=str(library))
    local = threading.local()
    children = []

    def observe(case):
        proc = getattr(local, "proc", None)
        if proc is None or proc.poll() is not None:
            proc = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                    text=True, encoding="utf8", cwd=ROOT, env=env)
            children.append(proc)
            local.proc = proc
        request = {k: case[k] for k in ("source", "files", "flags") if k in case}
        request["sections"] = run
        try:
            proc.stdin.write(json.dumps(request) + "\n")
            proc.stdin.flush()
            with selectors.DefaultSelector() as selector:
                selector.register(proc.stdout, selectors.EVENT_READ)
                if not selector.select(opts.timeout):
                    proc.kill()
                    proc.wait()
                    return "timeout"
            response = json.loads(proc.stdout.readline())
            if "failed" in response:
                return response["failed"][:600]
            protocol.compare(case, response["status"], response["out"])
        except (OSError, ValueError, KeyError, TypeError, IndexError) as exc:
            return str(exc)[:600] or repr(exc)
        return None

    results = {}
    try:
        with concurrent.futures.ThreadPoolExecutor(opts.jobs) as pool:
            for case, error in zip(cases, pool.map(observe, cases)):
                results[case["id"]] = error
                if error:
                    print("FAIL", case["id"], error, flush=True)
                if len(results) % 250 == 0:
                    print(len(results), "of", len(cases), flush=True)
    finally:
        for child in children:
            child.stdin.close()
            child.wait()
            child.stdout.close()
    if opts.report:
        report = dict(profile=opts.profile, library_mode=opts.library, match=opts.match,
                      library_sha256=hashlib.sha256(library.read_bytes()).hexdigest(),
                      compiler_sha256=hashlib.sha256(opts.compiler.read_bytes()).hexdigest(),
                      fixtures_sha256=hashlib.sha256(raw).hexdigest(), results=results)
        opts.report.write_text(json.dumps(report, indent=2) + "\n")
    failures = sum(error is not None for error in results.values())
    print(opts.profile, opts.library, len(results) - failures, "passed,", failures, "failed")
    return int(bool(failures))


if __name__ == "__main__":
    raise SystemExit(main())
