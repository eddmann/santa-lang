"""Check the public fixtures and optional local puzzle sources on disposable copies."""

import argparse
import os
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]


def fixtures():
    for profile in (["runner"], ["core", "--core-api", "--match", "^coreapi[.]"]):
        dump = subprocess.check_output(
            [sys.executable, ROOT / "conformance/run.py", "--profile", *profile, "--dump"]
        )
        for line in dump.splitlines():
            case = json.loads(line)
            # Runtime errors and Runner-specific validation are outside Tinsel.
            # A bad dependency still has a syntactically valid importer.
            # The third element of a location names the imported file at fault.
            broken = next(iter(case.get("location", [])[2:]), None)
            broken = broken if case["expect"].get("error") == "Syntax" else None
            if broken:
                for name, body in case["files"].items():
                    yield f"{case['id']}-{Path(name).stem}", body.encode(), name == broken
                yield case["id"], case["source"].encode(), False
                continue
            invalid = (
                case["expect"].get("error") == "Syntax"
                or case["id"] == "audit.decimalOverflow"
            )
            yield case["id"], case["source"].encode(), invalid


def compare(work, pairs):
    """Compile the test-only tree comparison against a local Cupid build."""
    lib = ROOT / "implementations/cupid/_build/default"
    shutil.copyfile(HERE / "compare.ml", work / "compare.ml")
    subprocess.run(
        [
            "ocamlfind", "ocamlopt", "-package", "zarith,yojson,unix", "-linkpkg",
            "-I", lib / ".santa_lang.objs/byte", "-I", lib / ".santa_lang.objs/native",
            lib / "santa_lang.cmxa", "compare.ml", "-o", "compare",
        ],
        cwd=work,
        check=True,
    )
    for i in range(0, len(pairs), 100):
        paths = [p for pair in pairs[i : i + 100] for p in pair]
        subprocess.run([work / "compare", *paths], check=True)
    print(f"Cupid verified {len(pairs)} equal syntax trees")


def check(args, work):
    before, after, invalid = (work / name for name in ["before", "after", "invalid"])
    for directory in [before, after, invalid]:
        directory.mkdir()
    pairs = []
    rejects = {}

    def add(name, data, reject=False):
        if reject:
            path = invalid / name
            path.write_bytes(data)
            rejects[path] = data
        else:
            src, dst = before / name, after / name
            src.write_bytes(data)
            dst.write_bytes(data)
            pairs.append((src, dst))

    for index, (name, data, reject) in enumerate(fixtures()):
        add(f"{index}-{name}.santa", data, reject)
    print(f"{len(pairs)} format candidates, {len(rejects)} static rejections")
    add("standard.santa", (ROOT / "stdlib/standard.santa").read_bytes())
    if args.solutions:
        sources = sorted(
            p for p in args.solutions.rglob("*.santa") if p.is_file() and not p.is_symlink()
        )
        if not sources:
            raise SystemExit("No .santa solutions found")
        for i, path in enumerate(sources):
            add(f"local-{i}-{path.name}", path.read_bytes())
        print(f"{len(sources)} local solutions")

    tool = args.binary.resolve()
    subprocess.run([tool, "fmt", "--check", ROOT / "examples"], check=True)
    for path, original in rejects.items():
        result = subprocess.run([tool, "fmt", "--write", path], capture_output=True)
        if result.returncode != 2 or not result.stderr or path.read_bytes() != original:
            raise SystemExit(f"Expected rejection without edits for {path.name}")

    subprocess.run([tool, "fmt", "--write", after], check=True)
    subprocess.run([tool, "fmt", "--check", after], check=True)
    print(f"Tinsel verified {len(pairs)} fixed points")
    if args.cupid:
        compare(work, pairs)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cupid", action="store_true", help="also compare Cupid syntax trees")
    parser.add_argument("--solutions", type=Path, help="directory of local Santa programs")
    parser.add_argument("--binary", type=Path, default=Path(os.getenv("CARGO_TARGET_DIR", HERE.parent / "target")) / "release/tinsel")
    (ROOT / "build").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "build") as directory:
        check(parser.parse_args(), Path(directory))
