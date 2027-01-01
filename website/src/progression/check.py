"""Run the course from the same files a learner has at each step."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "website"))
from interpreter import bundle, project_sources


def main():
    host = os.environ.get("SANTA", ROOT / "implementations/dancer/target/release/santa")
    steps = json.loads((HERE / "steps.json").read_text())
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        entry = root / "main.santa"
        for i, step in enumerate(steps, 1):
            if i == 13:
                for name, source in project_sources():
                    path = root / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text(source)
            if i == 15:
                (root / "bundle.santa").write_text(bundle.quote(bundle.interpreter()) + "\n")
            shutil.copy(HERE / step["file"], root)
            entry.write_text(step["source"] + "\n")
            result = subprocess.check_output([host, entry], text=True).rstrip("\n")
            if result != step["answer"]:
                raise SystemExit(f"{step['file']} expected {step['answer']}, got {result}")
            print(step["file"], result, flush=True)


if __name__ == "__main__":
    main()
