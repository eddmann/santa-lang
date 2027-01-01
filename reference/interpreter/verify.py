"""Run shared fixtures directly via adapter.py with a fresh host per test."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys

import adapter

ROOT = adapter.HERE.parents[1]
sys.path.insert(0, str(ROOT / "conformance"))
import protocol

# Interpreting Santa raises these itself and promises the shared words (§11.5), but it
# suggests no similar name. The message of any other error comes from the host.
WORDED = {"Syntax", "Section", "Import", "Name", "Immutable", "Control"}


def promised(case):
    """The case with only the message that Interpreting Santa promises."""
    case = dict(case)
    message = case.pop("message", None)
    if message and (case["expect"].get("error") in WORDED or case.get("static")):
        case["message"] = message.split(" Did you mean ")[0]
    return case


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("mode", choices=["core", "source", "runner"])
    cli.add_argument("--sleigh", action="store_true",
                     help="translate Core/Runner fixtures, or bootstrap source from standard.sleigh")
    cli.add_argument("--host", default=os.environ.get("SANTA", "santa"))
    cli.add_argument("--match", default=".")
    cli.add_argument("--jobs", type=int, default=1)
    cli.add_argument("--timeout", type=float, default=180)
    cli.add_argument("--report", type=Path, required=True)
    args = cli.parse_args()
    testing_runner = args.mode == "runner"
    src = adapter.bundle.package("sleighapi") if args.sleigh else adapter.bundle.interpreter()
    evidence = adapter.evidence(args.host, interpreter=src)
    if args.sleigh:
        sys.path.insert(0, str(ROOT / "dialects/sleigh/conformance"))
        import sleigh_fixtures
        commands = sleigh_fixtures.commands(args.mode, args.host, src)
        evidence["sleigh_library_sha256"] = hashlib.sha256(
            sleigh_fixtures.LIBRARY.read_bytes()).hexdigest()
    elif testing_runner:
        commands = {tuple(flags): adapter.runner_driver(src, "-t" in flags, "-s" in flags)
                    for flags in [[], ["-t"], ["-t", "-s"]]}
    elif args.mode == "source":
        commands = {(): adapter.prepared(args.host, src, ROOT/"stdlib/standard.santa")}
    else:
        commands = {(): adapter.driver(src)}
    options = ["runner"] if testing_runner else ["core", "--core-api"]
    raw = subprocess.check_output([sys.executable, ROOT/"conformance/run.py", "--dump",
                                   "--profile", *options])
    pattern = re.compile(args.match)
    cases = [c for c in map(json.loads, raw.splitlines())
             if c.get("profile", "core") == options[0] and pattern.search(c["id"])]
    if not cases or args.timeout <= 0 or args.jobs < 1:
        cli.error("empty selection or invalid execution budget")

    if args.sleigh and args.mode != "source":
        cases, excluded = sleigh_fixtures.translate(args.host, cases, args.timeout)
        evidence["excluded"] = excluded
        evidence["translator_sha256"] = hashlib.sha256(
            adapter.bundle.package("sleighprint").encode()).hexdigest()
        evidence["translated_sha256"] = hashlib.sha256(
            json.dumps(cases, sort_keys=True).encode()).hexdigest()
        print(len(cases), "translated,", len(excluded), "Santa syntax cases excluded", flush=True)
        if not cases:
            cli.error("no translatable cases")

    def observe(c):
        try:
            script = commands[tuple(c.get("flags", []))]
            # Trace when the fixture specifies coordinates or frames. Unbounded
            # tracing of deep tail recursion would defeat the host trampoline.
            if c.get("trace_sleigh") or any(k in c for k in ("location", "frames", "sites")):
                script = adapter.traced(script)
            if "import" in c["source"]:
                script = adapter.with_files(script, "case.santa", c.get("files", {}))
            doc = adapter.execute(args.host, script, c["source"].encode(), args.timeout)
            if testing_runner:
                doc, status = adapter.runner_result(doc)
            else:
                status = 2 if doc["type"] == "error" else 0
            protocol.compare(promised(c), status, json.dumps(doc))
        except subprocess.TimeoutExpired:
            return "timeout"
        except (RuntimeError, ValueError, OSError, KeyError, TypeError, IndexError) as error:
            return str(error)[:500] or repr(error)
        return None

    results = {}
    with ThreadPoolExecutor(args.jobs) as pool:
        for case, error in zip(cases, pool.map(observe, cases)):
            results[case["id"]] = error
            if error:
                print(case["id"], error, flush=True)
            if len(results) % 500 == 0:
                print(len(results), "of", len(cases), flush=True)
    info = dict(mode=args.mode, sleigh=args.sleigh, host=Path(args.host).name, filter=args.match,
                timeout=args.timeout, jobs=args.jobs, results=results,
                **evidence,
                fixtures_sha256=hashlib.sha256(raw).hexdigest(),
                driver_sha256=[hashlib.sha256(s.encode()).hexdigest() for s in commands.values()],
                inconclusive=[k for k,v in results.items() if v == "timeout"])
    args.report.write_text(json.dumps(info, indent=2) + "\n")
    failed = sum(err is not None for err in results.values())
    print(args.mode, len(results)-failed, "passed,", failed, "failed")
    return int(bool(failed))


if __name__ == "__main__":
    raise SystemExit(main())
