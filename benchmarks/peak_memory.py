"""Linux peak RSS study. Build the CLIs before running from the repo root."""

import csv
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from scorecard import standard
from workloads import WORKLOADS


def measure(command, folder, answer):
    result = subprocess.run([folder / "peak", *command], capture_output=True,
                            text=True, check=True, timeout=90)
    if result.stdout.strip() != str(answer):
        raise RuntimeError(f"Failed answer check for {command}")
    return int(result.stderr.splitlines()[-1])


def main():
    if sys.platform != "linux":
        raise SystemExit("Linux reports ru_maxrss in KiB")
    engines = json.loads(Path("implementations/engines.json").read_text())
    work = next(w for w in WORKLOADS if w.name == "range-map")
    n = 8000
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(["engine", "mode", "workload", "n", "expected", "kib_1", "kib_2", "kib_3"])
    with TemporaryDirectory() as tmp:
        folder = Path(tmp)
        subprocess.run(["cc", "benchmarks/peak.c", "-o", folder / "peak"], check=True)
        script = folder / "range.santa"
        script.write_text(work.source(n))
        for name, engine in standard(engines).items():
            cli = Path("implementations") / name / engine["binary"]
            modes = {"cli": [cli, script]}
            if name == "rudolph":
                binary = folder / "range"
                subprocess.run([cli, "--compile", binary, script], check=True, stdout=sys.stderr)
                modes["native"] = [binary]
            for mode, command in modes.items():
                runs = [measure(command, folder, work.expected(n)) for _ in range(4)]
                writer.writerow([name, mode, work.name, n, work.expected(n), *runs[1:]])


if __name__ == "__main__":
    main()
