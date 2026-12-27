"""Refresh the walkthrough extracts from the engines after make build."""

import json
from pathlib import Path
from subprocess import check_output
from tempfile import TemporaryDirectory

WEB = Path(__file__).resolve().parent
SRC = WEB / "src/inside"
IMPL = WEB.parent / "implementations"
source = (WEB.parent / "examples/fundamentals/double.santa").read_text()


def command(*args, stdin=None):
    return check_output(args, input=stdin, text=True, timeout=60)


with TemporaryDirectory() as work:
    out = Path(work)
    script = out / "double.santa"
    script.write_text(source)
    cupid = IMPL / "cupid/_build/default"
    printer = out / "show_tree.ml"
    printer.write_text((SRC / "show_tree.ml").read_text())
    command(
        "ocamlfind",
        "ocamlopt",
        "-package",
        "zarith,yojson,unix",
        "-linkpkg",
        "-I",
        cupid / ".santa_lang.objs/byte",
        "-I",
        cupid / ".santa_lang.objs/native",
        cupid / "santa_lang.cmxa",
        printer,
        "-o",
        out / "tree",
    )
    ast = command(out / "tree", stdin=source)
    bytecode = command(IMPL / "dancer/target/release/santa-disasm", "-e", source)
    command(
        IMPL / "rudolph/target/release/santa",
        "--compile",
        out / "sum",
        "--emit-llvm",
        out / "sum.ll",
        script,
    )
    assert command(out / "sum").strip() == "42"
    ir = (out / "sum.ll").read_text()
    ir = ir[ir.index("; fused range") :]
    ir = ir[: ir.index("%dist", 0)]
    command(IMPL / "olive/santac", script, out / "double.beam")
    olive = command(IMPL / "olive/santa-disasm", out / "double.beam")
    olive = olive[olive.index("{move,{integer,6}") :].rstrip()
    donner = command(IMPL / "donner/santa", "bytecode", script)
    tree = command(IMPL / "dancer/target/release/santa", "-e",
                   (IMPL / "prancer/interpreter.santa").read_text() + "\nparse(" + json.dumps(source) + ")")
    prancer = json.dumps(json.loads(tree), indent=2)
    artifacts = {"prancer": prancer, "cupid": ast, "dancer": bytecode, "rudolph": ir, "donner": donner, "olive": olive}
    (SRC / "captures.json").write_text(
        json.dumps({k: v.strip() for k, v in artifacts.items()}, indent=2) + "\n"
    )
