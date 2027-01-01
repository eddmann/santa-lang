"""Render the text fixtures marked for manual review in a CLI report."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile


binary = Path(sys.argv[1]).resolve()
root = Path(sys.argv[2])
pending = set(json.loads(Path(sys.argv[3]).read_text(encoding="utf8"))["additional_review"])
dump = subprocess.check_output([
    sys.executable, root / "conformance/run.py", "--profile", "cli", "--dump",
], text=True)

for case in map(json.loads, dump.splitlines()):
    if case["id"] not in pending:
        continue
    pending.remove(case["id"])
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory)
        source = case["source"]
        for name, content in {"case.santa": source, **case.get("files", {})}.items():
            target = work / name
            assert target.resolve().is_relative_to(work.resolve())
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(content, encoding="utf8")
        mode = case.get("mode", "file")
        defaults = {"inline": ["-e", "{source}"], "stdin": [], "file": ["{file}"]}
        argv = case.get("argv", defaults.get(mode, []))
        args = [{"{file}": "case.santa", "{source}": source}.get(arg, arg) for arg in argv]
        print(f"\n{case['id']}", flush=True)
        subprocess.run([binary, *args], input=source, text=True, cwd=work, timeout=30)
if pending:
    raise SystemExit(f"Unavailable review items {sorted(pending)}")
