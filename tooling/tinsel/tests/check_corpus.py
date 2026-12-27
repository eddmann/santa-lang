"""Every Core example with an expected value should pass static checking."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "tooling/tinsel/target"))
checker = TARGET / "release/tinsel"
rows = subprocess.check_output(
    [sys.executable, ROOT / "conformance/run.py", "--profile", "core", "--dump"],
    text=True,
)
with tempfile.TemporaryDirectory() as tmp:
    inputs = {}
    # Check each imported program as one entry, leaving its dependency
    # sources to the resolver. Unused modules can contain runtime failures.
    projects = []
    flat = Path(tmp) / "flat"
    flat.mkdir()
    for line in rows.splitlines():
        case = json.loads(line)
        if "value" in case["expect"]:
            path = flat / f"{len(inputs)}.santa"
            if "files" in case:
                folder = Path(tmp) / case["id"]
                folder.mkdir()
                for name, text in case["files"].items():
                    dependency = folder / name
                    dependency.parent.mkdir(exist_ok=True, parents=True)
                    dependency.write_text(text, encoding="utf8")
                path = folder / "case.santa"
                projects.append(path)
            inputs[path] = case["id"]
            path.write_text(case["source"], encoding="utf8")
    result = subprocess.run([checker, "check", "--json", flat, *projects], capture_output=True, text=True)
    if result.returncode not in (0, 1):
        raise SystemExit(result.stderr)
    data = json.loads(result.stdout)
    assert data["checked"] == len(inputs) > 0
    for row in data["files"]:
        if row["diagnostics"]:
            print(inputs[Path(row["path"])], row["diagnostics"], file=sys.stderr)
    print(f"{len(inputs)} Core value examples, {data['diagnostics']} diagnostics")
    raise SystemExit(result.returncode)
