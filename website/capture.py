"""Refresh the walkthrough extracts from the engines after make build.

Name engines to limit the run. With --check, compare the saved extracts and
leave them alone.
"""

import argparse
import difflib
import json
import os
import re
from pathlib import Path
from subprocess import check_output
import sys
from tempfile import TemporaryDirectory

WEB = Path(__file__).resolve().parent
SRC = WEB / "src/inside"
IMPL = WEB.parent / "implementations"
CAPTURES = SRC / "captures.json"
source = (WEB.parent / "examples/fundamentals/double.santa").read_text()


def command(*args, stdin=None, cwd=None):
    return check_output(args, input=stdin, cwd=cwd, text=True, timeout=60)


def interpreter(out, script):
    # The interpreter imports its own modules, so load the one-file edition.
    sys.path.insert(0, str(IMPL.parent / "reference/interpreter"))
    import bundle

    program = out / "parse.santa"
    program.write_text(bundle.interpreter() + "\nparse(" + json.dumps(source) + ")")
    tree = command(IMPL / "dancer/target/release/santa", program)
    return json.dumps(json.loads(tree), indent=2)


def cupid(out, script):
    build = IMPL / "cupid/_build/default"
    printer = out / "show_tree.ml"
    printer.write_text((SRC / "show_tree.ml").read_text())
    command("ocamlfind", "ocamlopt", "-package", "zarith,yojson,unix", "-linkpkg",
            "-I", build / ".santa_lang.objs/byte", "-I", build / ".santa_lang.objs/native",
            build / "santa_lang.cmxa", printer, "-o", out / "tree")
    return command(out / "tree", stdin=source)


def dancer(out, script):
    return command(IMPL / "dancer/target/release/santa-disasm", "-e", source)


def rudolph(out, script):
    command(IMPL / "rudolph/target/release/santa", "--compile", out / "sum",
            "--emit-llvm", out / "sum.ll", script)
    assert command(out / "sum").strip() == "42"
    ir = (out / "sum.ll").read_text()
    ir = ir[ir.index("; fused range") :]
    return ir[: ir.index("%dist", 0)]


def donner(out, script):
    return command(IMPL / "donner/santa", "bytecode", script)


def prancer(out, script):
    command(IMPL / "prancer/santac", script, out / "double.beam")
    code = command(IMPL / "prancer/santa-disasm", out / "double.beam")
    return code[code.index("{move,{integer,6}") :]


def comet(out, script):
    return command(os.environ.get("SBCL", "sbcl"), "--script", SRC / "show_forms.lisp",
                   stdin=source, cwd=IMPL / "comet")


def vixen(out, script):
    impl = IMPL / "vixen"
    (out / "generated.hpp").write_text(
        command(sys.executable, impl / "generate.py", IMPL.parent / "stdlib"))
    command(os.environ.get("CXX", "c++"), "-std=c++20", "-ffp-contract=off", "-I", impl,
            "-I", out, SRC / "show_code.cpp", "-o", out / "code")
    return command(out / "code", stdin=source)


def dasher(out, script):
    module = out / "double.wasm"
    command(IMPL / "dasher/build/santa", "--emit-wasm", module, script)
    wat = command("wasm-tools", "print", module)
    # Extract only the calls. Function numbers and local slots can move.
    body = wat.split("  (func $run_entry ", 1)[1].split("\n  )", 1)[0]
    calls = [line.strip() for line in body.splitlines() if line.strip().startswith("call ")]
    return "\n".join(calls)


def blitzen(out, script):
    collects = str(IMPL / "blitzen/collects") + os.pathsep + os.getenv("PLTCOLLECTS", "")
    forms = check_output(["racket", SRC / "show_forms.rkt"], input=source, text=True,
                         env=dict(os.environ, PLTCOLLECTS=collects), timeout=60)
    # Racket numbers fresh local names according to previous allocations.
    names = {}
    return re.sub(r"\bg\d+\b", lambda m: names.setdefault(m[0], f"g{len(names)}"), forms)


ENGINES = {f.__name__: f for f in (interpreter, cupid, dancer, rudolph, donner, prancer, comet, vixen, dasher, blitzen)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("engines", nargs="*", metavar="engine", help=", ".join(ENGINES))
    parser.add_argument("--check", action="store_true", help="fail if a saved extract is out of date")
    args = parser.parse_args()
    unknown = set(args.engines) - ENGINES.keys()
    if unknown:
        parser.error("unknown engine " + ", ".join(sorted(unknown)))
    saved = json.loads(CAPTURES.read_text())
    current = dict(saved)
    for name in args.engines or ENGINES:
        with TemporaryDirectory() as folder:
            out = Path(folder)
            script = out / "double.santa"
            script.write_text(source)
            current[name] = ENGINES[name](out, script).strip()
        print(name, "matches" if saved.get(name) == current[name] else "changed", flush=True)
    if not args.check:
        CAPTURES.write_text(json.dumps(current, indent=2) + "\n")
    elif saved != current:
        for name in current:
            sys.stdout.writelines(line + "\n" for line in difflib.unified_diff(
                saved.get(name, "").splitlines(), current[name].splitlines(),
                f"captures.json/{name}", name, lineterm=""))
        raise SystemExit("Run python3 website/capture.py with these engines and review the changes")


if __name__ == "__main__":
    main()
