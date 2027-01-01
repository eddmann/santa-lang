"""Rebuild Sleigh with the checked-in seed, then with the compiler it produced."""
import argparse
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DIALECT = HERE.relative_to(ROOT)
SHARED = Path("shared/santa")
PRELUDE = "sleighprelude.santa"
HEADER = "// Generated from ../compiler/{} by make bootstrap-sleigh.\n"


def run(argv, data=b"", *, check=True, timeout=180):
    # The host reads /dev/stdin. Some implementations require a seekable file.
    with tempfile.TemporaryFile() as src:
        src.write(data)
        src.seek(0)
        proc = subprocess.run(argv, stdin=src, stdout=subprocess.PIPE, timeout=timeout)
    if check and proc.returncode:
        raise RuntimeError(f"{argv[0]} failed ({proc.returncode}): {proc.stdout[:800]!r}")
    return proc


def compile_stage(host, stage, sources, *, interpreted=False):
    driver = stage / DIALECT / ("conformance/recompile.santa" if interpreted else "compile.santa")
    # JSONL preserves the reader's source diagnostic on a terminal error.
    proc = run([host, "-o", "jsonl", driver], "\n".join(sources).encode(),
               check=False, timeout=1800 if interpreted else 180)
    messages = []
    for line in proc.stdout.splitlines():
        patch = json.loads(line)
        if isinstance(patch, list):
            messages.extend(op["value"]["message"] for op in patch if op["path"] == "/console/-")
    if proc.returncode:
        if messages and messages[-1].startswith("["):
            name, kind, detail, row, column = json.loads(messages[-1], strict=False)
            raise RuntimeError(f"compiler/{name}:{row}:{column}: {kind}: {detail}")
        raise RuntimeError(f"Compiler exited {proc.returncode}: {proc.stdout[-800:]!r}")
    if len(messages) != len(sources):
        raise RuntimeError("Expected exactly one output per compiler module")
    return dict(zip(sources, (text.encode() for text in messages)))


def install_stage(stage, modules, tinsel):
    # Copy only the host boundary. A stale seed must not fill a missing module.
    dest = stage / DIALECT
    (dest / "src").mkdir(parents=True)
    # Preserve relative imports. Neither stage contains a Interpreting Santa checkout.
    for path in (ROOT / SHARED).rglob("*.santa"):
        target = stage / path.relative_to(ROOT)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, target)
    for path in ("compile.santa", "src/sleighmain.santa", "src/export.santa", "src/project.santa"):
        shutil.copyfile(HERE / path, dest / path)
    for folder in ("stdlib", "compiler"):
        shutil.copytree(HERE / folder, dest / folder)
    generated = {PRELUDE: runpy.run_path(str(HERE / "stdlib/embed.py"))["embedded"]().encode()}
    for name, data in modules.items():
        code = HEADER.format(name).encode() + data + b"\n"
        generated[Path(name).with_suffix(".santa").name] = run([tinsel, "fmt"], code).stdout
    for name, code in generated.items():
        (dest / "src" / name).write_bytes(code)
    return generated


def compare(before, after, label):
    for name in sorted(before.keys() | after.keys()):
        if before.get(name) != after.get(name):
            raise RuntimeError(f"{label} differs at {name}")


def bootstrap(host, tinsel, write, *, interpret=False):
    sources = sorted(p.name for p in (HERE / "compiler").glob("*.sleigh"))
    if not sources:
        raise RuntimeError("No Sleigh compiler modules found")
    with tempfile.TemporaryDirectory(prefix="sleigh-bootstrap-") as tmp:
        one, two = Path(tmp) / "stage1", Path(tmp) / "stage2"
        first = compile_stage(host, ROOT, sources)
        built = install_stage(one, first, tinsel)
        second = compile_stage(host, one, sources)
        compare(first, second, "Raw compiler output")
        final = install_stage(two, second, tinsel)
        compare(built, final, "Formatted compiler output")
        run([tinsel, "check", two / DIALECT / "src"])
        # Exercise the new compiler with ordinary user macros and operator holes.
        fixture = (HERE / "conformance/macros.sleigh").read_bytes()
        emitted = run([host, two / DIALECT / "src/export.santa"], fixture).stdout
        if emitted != run([host, ROOT / DIALECT / "src/export.santa"], fixture).stdout:
            raise RuntimeError("Macro fixture changed during bootstrap")
        # Both library modes must run a mixed project in the isolated build.
        dest = two / DIALECT
        shutil.copytree(HERE / "examples/modules", dest / "examples/modules")
        (dest / "conformance").mkdir()
        probe = dest / "conformance/bootstrap.santa"
        shutil.copyfile(HERE / "conformance/bootstrap.santa", probe)
        if run([host, probe]).stdout.strip() != b"true":
            raise RuntimeError("Rebuilt interpreter failed its module and library check")
        if interpret:
            # A second route through the editable compiler catches divergence
            # between the guest evaluator and compiled Santa execution.
            probe = dest / "conformance/recompile.santa"
            shutil.copyfile(HERE / "conformance/recompile.santa", probe)
            direct = compile_stage(host, two, sources, interpreted=True)
            compare(second, direct, "Interpreted compiler output")
            print("Interpreted compiler matches compiled output byte for byte.")
        print(f"{len(sources)} modules reproduce byte for byte before and after formatting.")

    seed = HERE / "src"
    stale = [p.name for p in seed.glob("sleigh*.santa")
             if p.name not in final and p.read_bytes().startswith(b"// Generated from ")]
    if stale:
        raise RuntimeError(f"Obsolete generated modules: {stale}")
    changed = [name for name, code in final.items()
               if not (seed / name).exists() or (seed / name).read_bytes() != code]
    if changed and not write:
        raise RuntimeError(f"Stale seed: {', '.join(changed)}. Run make bootstrap-sleigh.")
    for name in changed:
        (seed / name).write_bytes(final[name])
    print(f"Updated {len(changed)} seed files." if changed else "Checked-in seed matches.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", default=os.getenv("SANTA", "santa"))
    parser.add_argument("--tinsel", default=os.getenv("TINSEL", "tinsel"))
    parser.add_argument("--write", action="store_true", help="refresh the seed after checking both stages")
    parser.add_argument("--interpret", action="store_true",
                        help="also interpret the editable Sleigh compiler to rebuild every module")
    args = parser.parse_args()
    try:
        bootstrap(args.host, args.tinsel, args.write, interpret=args.interpret)
    except (RuntimeError, OSError, subprocess.TimeoutExpired) as error:
        parser.exit(1, f"bootstrap: {error}\n")
