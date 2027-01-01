"""End-to-end tests of the repository launcher. Each target hosts its own exporter."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "tooling"))
from registry import ENGINES, SELECTORS, select
VALUE = ('[[1, 12, 11, 2], [1, [2, 3], [4, 5]], [4, 9, 16], true, 42, 7, '
         '"in range", false, 11, 42, [2, 3], 42]')
RUNTIME = "[[42, nil, [7, 9]], 0, [nil, nil, 7, 7], 2, 42, 3, [[], nil, 7], false, [1, nil]]"


def check_standalone(name, env):
    # One large generated file also stresses a native compiler differently
    # from the separate modules on the portable path.
    with tempfile.TemporaryDirectory() as tmp:
        driver = Path(tmp) / "sleigh.santa"
        driver.write_bytes(subprocess.check_output([sys.executable, HERE.parent / "standalone.py"]))
        with (HERE / "runtime.sleigh").open("rb") as guest:
            result = subprocess.check_output([ROOT / "santa", "--impl", name, driver],
                                             stdin=guest, cwd=tmp, env=env, timeout=180)
        assert result.decode().strip() == RUNTIME, (name, result[:500])


def check(name):
    env = os.environ.copy()
    for key in ("SLEIGH_HOST", "SANTA_CLI_SESSION_TOKEN", "SANTA_CONFORMANCE_LIBRARY"):
        env.pop(key, None)
    check_standalone(name, env)
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)

        def run(*args, status=0, output="json"):
            argv = [ROOT / "santa", "--impl", name, "-o", output, *args]
            p = subprocess.run(argv, capture_output=True, timeout=180, cwd=tmp, env=env)
            if p.returncode != status:
                raise RuntimeError((name, args, p.returncode, p.stdout[:500], p.stderr[:500]))
            return json.loads(p.stdout)

        entry = directory / "a b.sleigh"
        entry.write_bytes((HERE / "portable.sleigh").read_bytes())
        assert run(entry)["value"] == VALUE, name
        entry.write_bytes((HERE / "runtime.sleigh").read_bytes())
        assert run(entry)["value"] == RUNTIME, name
        entry.write_bytes((HERE / "macros.sleigh").read_bytes())
        assert run(entry)["value"] == "[false, 1, 7, nil, false, 3, 9, 3, 42]", name
        (directory / "stdlib").mkdir()
        shutil.copy(HERE.parent / "stdlib/syntax.sleigh", directory / "stdlib")
        (directory / "conformance").mkdir()
        kernel = directory / "conformance/kernel.sleigh"
        shutil.copy(HERE / "kernel.sleigh", kernel)
        assert run(kernel)["value"] == (
            "[42, 9, 1, 0, 30, 42, 42, 42, 41, false, true, 1, [true, nil], [false], 42, 42]")
        modules = directory / "mixed files"
        shutil.copytree(HERE.parent / "examples/modules", modules)
        assert run(modules / "main.sleigh")["value"] == "[2, 4, 42, [3, 2, 1], 2]"
        (modules / "bad.sleigh").write_text(
            '(import_macros "./syntax/flow.sleigh")\n(backwards 1)')
        entry.write_text('(import "./mixed files/bad.sleigh")')
        err = run(entry, status=2)
        assert err["code"] == "Syntax" and err["message"] == "Expected a bracketed list.", err
        assert err["location"] == {"file": "mixed files/bad.sleigh", "line": 2, "column": 12}, err
        entry.write_text('(part_one: (import "./absent.sleigh")) (part_one: 2)')
        assert run(entry, status=2)["code"] == "Section"
        entry.write_text("(macro bad [arg] `[,@arg]) (bad [1])")
        assert run(entry, status=2)["code"] == "Syntax"
        assert run("-e", '"file.sleigh"')["value"] == '"file.sleigh"'
        plain = directory / "unchanged.santa"
        plain.write_text("6 * 7")
        assert run(plain)["value"] == "42"
        (directory / "module.santa").write_text("let mut x = 0; || { x = x + 1 }")
        (directory / "example.input").write_text("41")
        nested = directory / "sub"
        nested.mkdir()
        puzzle = nested / "-puzzle.sleigh"
        (directory / "state.sleigh").write_text('(import "./module.santa")')
        puzzle.write_text('(let next (import "../state.sleigh"))\n'
                          '(input: (read "../example.input"))\n'
                          '(part_one: (+ (next) (int input)))\n'
                          '(part_two: ((import ".././module.santa")))\n'
                          '(test: (input: "0") (part_one: 1))\n'
                          '(@slow test: (input: "2") (part_one: 3))')
        before = puzzle.read_bytes()
        record = run("--", "sub/-puzzle.sleigh")
        assert record["part_one"]["value"] == "42" and record["part_two"]["value"] == "1"
        assert run("-t", puzzle)["summary"]["skipped"] == 1
        assert run("-t", "-s", puzzle)["summary"]["passed"] == 2
        assert puzzle.read_bytes() == before
        entry.write_text('(test: (part_one: 99)) (part_one: 42)')
        assert run("-t", entry, status=3)["summary"]["failed"] == 1
        entry.write_text('; do not run a partial export\n(let x)')
        err = run(entry, status=2, output="jsonl")
        assert err["code"] == "Syntax" and err["location"] == {"line": 2, "column": 2}
        # Invalid flags take precedence over reading a malformed file.
        for invalid in (["-s", entry], ["-t", "--test", entry], [directory / "missing.sleigh"]):
            p = subprocess.run([ROOT / "santa", "--impl", name, "-o", "json", *invalid],
                               capture_output=True, cwd=tmp, env=env, timeout=60)
            assert p.returncode == 1 and not p.stdout and p.stderr
        entry.write_bytes(b'1\n\xff')
        assert run(entry, status=2)["code"] == "Syntax"
        entry.write_text("(/ 1 0)")
        assert run(entry, status=2)["code"] == "ZeroDivision"
        assert not list(directory.rglob(".sleigh-*"))
    print(f"{name}: portable Sleigh passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("engine", choices=SELECTORS)
    parser.add_argument("--jobs", type=int, default=1)
    args = parser.parse_args()
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        list(pool.map(check, select(args.engine)))
