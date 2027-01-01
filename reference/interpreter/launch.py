"""Text bridge for Interpreting Santa's run script. The guest linker owns all path resolution."""
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "shared/santa"))
from santa_host import invalid_utf8, result


def report(code, detail, line, column, file=None):
    place = f"{file}:{line}:{column}" if file else f"{line}:{column}"
    print(f"{code} at {place}: {detail}", file=sys.stderr)
    return 2


def main():
    source = sys.stdin.buffer.read()
    if error := invalid_utf8(source):
        return report(error["code"], error["message"], **error["location"])
    driver = "sleighmain.santa" if sys.argv[2:3] == ["sleighmain"] else "main.santa"
    folder = HERE.parents[1] / "dialects/sleigh/src" if driver == "sleighmain.santa" else HERE
    child = subprocess.run(
        [os.getenv("SANTA", "santa"), "-o", "jsonl", str(folder / driver)],
        pass_fds=(3, 4, 5, 6) if driver == "sleighmain.santa" else (3, 4, 5),
        input=source, capture_output=True,
    )
    if child.returncode not in (0, 2) or not child.stdout:
        sys.stderr.buffer.write(child.stderr)
        return child.returncode
    doc = result(child.stdout, child.returncode, files=True, emit=print)
    if doc["type"] == "error":
        sys.stdout.flush()
        return report(doc["code"], doc["message"], **doc["location"])
    if sys.argv[1] in ("--runner", "--test", "--slow"):
        return 3 if doc["value"] == "false" else 0
    if sys.argv[1] not in ("--translate", "--emit-santa"):
        print(doc["value"])
    return 0


if __name__ == "__main__":
    sys.exit(main())
