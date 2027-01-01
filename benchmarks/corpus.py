"""Serial cold CLI benchmarks for a local corpus of Santa runner programs."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import resource
import signal
import statistics
import subprocess
import tempfile
import time

from scorecard import standard

ROOT = Path(__file__).resolve().parents[1]


def digest(data):
    return hashlib.sha256(data).hexdigest()


def validate(directory, cases):
    if not cases:
        raise ValueError("empty corpus")
    for name, case in cases.items():
        for field, checksum in (("path", "sha"), ("input", "input_sha")):
            if field == "input" and field not in case and checksum not in case:
                continue
            if digest((directory / case[field]).read_bytes()) != case[checksum]:
                raise ValueError(f"{name}: {field} checksum mismatch")
        parts = case["expected"]
        if not parts or set(parts) - {"part_one", "part_two"}:
            raise ValueError(f"{name}: expected part_one and/or part_two")
        if any(len(h) != 64 or any(c not in "0123456789abcdef" for c in h)
               for h in parts.values()):
            raise ValueError(f"{name}: invalid answer digest")


def classify(doc, expected, code, cpu, budget):
    # Only the CPU limit sends SIGXCPU. Its clock can run ahead of rusage by
    # several per cent on a busy virtual machine.
    if code == -signal.SIGXCPU or code == -signal.SIGKILL and cpu >= budget - 0.1:
        return "timeout"
    if code or not isinstance(doc, dict) or doc.get("status") != "complete":
        return "error"
    actual = {}
    for part in ("part_one", "part_two"):
        entry = doc.get(part)
        if entry is None:
            continue
        if (not isinstance(entry, dict) or entry.get("status") != "complete"
                or not isinstance(entry.get("value"), str)):
            return "error"
        actual[part] = digest(entry["value"].encode())
    if actual != expected:
        return "wrong"
    return "over" if cpu > budget else "ok"


def build_launcher(folder):
    launcher = Path(folder) / "peak"
    subprocess.run(["cc", "-O2", Path(__file__).with_name("peak.c"), "-o", launcher], check=True)
    return launcher


def measure(launcher, binary, path, expected, budget):
    # The harness is single-threaded. Only the child inherits the CPU limit.
    def cap():
        resource.setrlimit(resource.RLIMIT_CPU, (budget, budget + 1))

    env = dict(os.environ, ERL_CRASH_DUMP="/dev/null")
    for key in ("SANTA_CLI_SESSION_TOKEN", "SANTA_CONFORMANCE_LIBRARY",
                "SANTA_RUDOLPH_GENERAL", "SANTA_RUDOLPH_CACHE", "SANTA_DANCER_FAST", "SANTA_PRANCER_FAST"):
        env.pop(key, None)
    with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as errors:
        start = time.monotonic()
        with subprocess.Popen([launcher, binary, "-o", "json", path], cwd=path.parent,
                              env=env, stdout=output, stderr=errors,
                              start_new_session=True, preexec_fn=cap) as proc:
            # wait4 reports CPU for the launcher and the engine it waited for. Reap
            # it ourselves so that Popen.wait cannot consume the usage record.
            deadline = start + max(90, 6 * budget)
            expired = False
            try:
                while True:
                    pid, status, usage = os.wait4(proc.pid, os.WNOHANG)
                    if pid:
                        break
                    if time.monotonic() >= deadline:
                        # The launcher stops the engine and reports its peak.
                        expired = True
                        os.kill(proc.pid, signal.SIGTERM)
                        _, status, usage = os.wait4(proc.pid, 0)
                        try:
                            os.killpg(proc.pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass  # no helpers left behind
                        break
                    time.sleep(0.005)
                proc.returncode = os.waitstatus_to_exitcode(status)
            except BaseException:
                if proc.returncode is None:
                    os.killpg(proc.pid, signal.SIGKILL)
                raise
        wall = time.monotonic() - start
        cpu = usage.ru_utime + usage.ru_stime
        errors.seek(0)
        try:
            peak = int(errors.read().splitlines()[-1])
        except (IndexError, ValueError):
            peak = 0  # the launcher itself was killed, for example to reclaim memory
        output.seek(0)
        try:
            doc = json.load(output)
        except (ValueError, UnicodeError):
            doc = None
    result = "wall" if expired else classify(doc, expected, proc.returncode, cpu, budget)
    return dict(status=result, cpu=cpu, wall=wall, rss_kib=peak,
                exit_code=proc.returncode)


def summarize(rows):
    # Never let a fast successful sample hide a timeout or a wrong answer.
    ok = sum(row["status"] == "ok" for row in rows)
    result = dict(passed=ok, trials=len(rows))
    if rows and ok == len(rows):
        for metric in ("cpu", "wall", "rss_kib"):
            result[metric] = statistics.median(row[metric] for row in rows)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--implementations", type=Path, default=ROOT / "implementations")
    parser.add_argument("--engine", action="append")
    parser.add_argument("--case", action="append")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--budget", type=int, default=12)
    parser.add_argument("--seed", type=int, default=2025)
    parser.add_argument("--cpu", type=int)
    args = parser.parse_args()
    if platform.system() != "Linux":
        parser.error("CPU affinity and RSS accounting require Linux")
    if min(args.repeat, args.budget) < 1:
        parser.error("repeat and budget must be positive")
    root = args.directory.resolve()
    impl = args.implementations.resolve()
    engines = json.loads((impl / "engines.json").read_text())
    manifest = args.manifest.read_bytes()
    cases = json.loads(manifest)
    try:
        cases = {k: cases[k] for k in args.case or cases}
        validate(root, cases)
        binaries = {e: impl / e / engines[e]["binary"] for e in args.engine or standard(engines)}
        for binary in binaries.values():
            if not os.access(binary, os.X_OK):
                parser.error(f"build {binary} first")
    except (KeyError, ValueError, OSError) as error:
        parser.error(str(error))
    allowed = os.sched_getaffinity(0)
    cpu = min(allowed) if args.cpu is None else args.cpu
    if cpu not in allowed:
        parser.error(f"CPU {cpu} unavailable")
    report = dict(mode="cold", cpu=cpu, seed=args.seed, budget=args.budget, repeat=args.repeat,
                  host=platform.platform(), manifest_sha=digest(manifest),
                  launcher_sha={e: digest(p.read_bytes()) for e, p in binaries.items()},
                  samples=[])
    groups = {case: {e: [] for e in binaries} for case in cases}
    rng = random.Random(args.seed)
    folder = tempfile.TemporaryDirectory()
    try:
        launcher = build_launcher(folder.name)
    except (OSError, subprocess.CalledProcessError) as error:
        parser.error(f"cannot build the memory launcher: {error}")
    os.sched_setaffinity(0, [cpu])
    try:
        for trial in range(1, args.repeat + 1):
            jobs = [(k, e) for k in cases for e in binaries]
            rng.shuffle(jobs)
            for k, e in jobs:
                entry = cases[k]
                row = measure(launcher, binaries[e], root / entry["path"], entry["expected"], args.budget)
                groups[k][e].append(row)
                report["samples"].append(dict(case=k, engine=e, trial=trial, **row))
                print(trial, k, e, row["status"], round(row["cpu"], 4), flush=True)
    finally:
        os.sched_setaffinity(0, allowed)
        folder.cleanup()
    report["medians"] = {k: {e: summarize(rows) for e, rows in by_engine.items()}
                         for k, by_engine in groups.items()}
    args.report.write_text(json.dumps(report, indent=2) + "\n")
    return int(any(row["status"] != "ok" for row in report["samples"]))


if __name__ == "__main__":
    raise SystemExit(main())
