#!/usr/bin/env python3
"""Evaluate Santa source in Lean using the shared Santa-in-Santa parser."""
import argparse
import hashlib
import shutil
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SHARED = ROOT / "shared/santa"
sys.path.insert(0, str(SHARED))
from santa_bundle import package
from santa_host import execute

MODULES = ["Supply", "Values", "Unicode", "Regex", "Machine", "Patterns", "Apply", "Eval"]


def check_axioms(module, output):
    """Only the two reviewed foundational axioms occur in the pinned proofs."""
    statements = re.findall(r"^#print axioms (\S+)", (HERE / (module + ".lean")).read_text(), re.M)
    reports = re.findall(
        r"^'([^']+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]*)\])$",
        output, re.M,
    )
    if len(statements) != len(reports) or any(
        name.split(".")[-1] != printed.split(".")[-1]
        for name, (printed, _) in zip(statements, reports)
    ):
        raise SystemExit(f"{module}: missing or unexpected axiom report")
    for theorem, names in reports:
        extra = {name.strip() for name in names.split(",")} - {"", "propext", "Quot.sound"}
        if extra:
            raise SystemExit(f"{theorem}: unexpected axioms {sorted(extra)}")


def build(folder, modules=MODULES, verbose=False):
    env = dict(os.environ, LEAN_PATH=str(folder))
    # Reuse local artifacts only for an identical compiler and module prefix.
    # The proof checker always elaborates every file again.
    fingerprint = hashlib.sha256(subprocess.check_output(["lean", "--version"], cwd=HERE))
    cache = ROOT / "build/lean"
    cache.mkdir(parents=True, exist_ok=True)
    for module in modules:
        fingerprint.update(module.encode()+b"\0"+(HERE/(module+".lean")).read_bytes())
        dest = folder / (module+".olean")
        previous = cache / (fingerprint.hexdigest()+".olean")
        if not verbose and previous.is_file():
            shutil.copyfile(previous, dest)
            continue
        run = subprocess.run(["lean", "-DwarningAsError=true", "-o",
                              str(folder / (module+".olean")), module+".lean"],
                             cwd=HERE, env=env, text=True, capture_output=True)
        if run.returncode or "sorryAx" in run.stdout:
            raise SystemExit(run.stdout + run.stderr)
        check_axioms(module, run.stdout)
        with tempfile.NamedTemporaryFile(dir=cache, delete=False) as tmp:
            with dest.open("rb") as source:
                shutil.copyfileobj(source, tmp)
        Path(tmp.name).replace(previous)
        if verbose:
            print(module, "checked", flush=True)
            print(run.stdout, end="")
    return env


def encode_tree(display):
    # Preserve numeric spelling, including the difference between 1 and 1.0.
    # Replace nil only outside strings. Santa also allows raw control scalars.
    def encode(token):
        if token[0] == 'nil':
            return 'null'
        return json.dumps(json.loads(token[0], strict=False), ensure_ascii=False)
    return re.sub(r'"(?:[^"\\]|\\.)*"|\bnil\b', encode, display).strip()


def parser(action="parse(program)"):
    """Bundle only the shared parser and its dependencies. Guest text stays on stdin."""
    return package(SHARED / "frontend/parser.santa", prefix="shared_") + """
let #{parse} = shared_parser
shared_diagnostics["set_diagnostics"](|kind, detail, line, column| puts([kind, detail, line, column]))
let program = read("/dev/stdin")
""" + action


def parse(host, source):
    doc = execute(host, parser(), source)
    if doc["type"] == "error":
        loc = doc["location"]
        raise ValueError(f"{doc['code']} at {loc['line']}:{loc['column']}: {doc['message']}")
    return encode_tree(doc["value"])


def native_build(folder):
    """Build Main from the same source as lean --run. Never trust a cached binary."""
    env = dict(os.environ, LEAN_PATH=str(folder))
    objects = []
    for module in [*MODULES, "Main"]:
        base = folder / module
        subprocess.run(["lean", "-DwarningAsError=true", "-o", base.with_suffix(".olean"),
                        "-c", base.with_suffix(".c"), module + ".lean"],
                       cwd=HERE, env=env, check=True, stdout=sys.stderr)
        obj = base.with_suffix(".o")
        subprocess.run(["leanc", "-O1", "-c", base.with_suffix(".c"), "-o", obj],
                       cwd=HERE, env=env, check=True)
        objects.append(obj)
    executable = folder / "santa-model"
    subprocess.run(["leanc", "-o", executable, *objects], cwd=HERE, env=env, check=True)
    return executable


def stream(env, trees, depth, executable=None):
    data = "\n".join(trees) + "\n"
    command = [executable] if executable else ["lean", "-s", "65536", "--run", "Main.lean"]
    result = subprocess.run([*command, str(depth)],
                            cwd=HERE, env=env, text=True, input=data, capture_output=True)
    if result.returncode:
        raise SystemExit(result.stderr + result.stdout[-1000:])
    docs = [json.loads(line) for line in result.stdout.rstrip("\n").split("\n")]
    if len(docs) != len(trees)-1:
        raise SystemExit("missing evaluator results")
    return docs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", default=os.environ.get("SANTA", "santa"))
    parser.add_argument("--depth", type=int, default=2048)
    parser.add_argument("--trace", action="store_true", help="include lazy pull counts")
    parser.add_argument("-e", action="append", default=[], help="evaluate one program")
    parser.add_argument("files", type=Path, nargs="*")
    args = parser.parse_args()
    if args.depth < 1:
        parser.error("depth must be positive")
    programs = [s.encode() for s in args.e] + [p.read_bytes() for p in args.files]
    if not programs:
        programs.append(sys.stdin.buffer.read())
    standard = (ROOT/"stdlib/standard.santa").read_bytes()
    try:
        trees = [parse(args.host, s) for s in [standard, *programs]]
    except ValueError as exc:
        parser.error(str(exc))
    with tempfile.TemporaryDirectory() as tmp:
        results = stream(build(Path(tmp)), trees, args.depth)
    for doc in results:
        print(json.dumps(doc, ensure_ascii=False) if args.trace or "value" not in doc else doc["value"])
    return int(any("value" not in doc for doc in results))


if __name__ == "__main__":
    raise SystemExit(main())
