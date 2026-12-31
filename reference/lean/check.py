"""Recheck the Lean proofs and, optionally, run examples on built Santa CLIs."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import model

HERE = Path(__file__).resolve().parent


def check_proofs(hosts):
    modules = model.MODULES + ["Main", "Laws", "Operational", "LazyFusion", "PagedList"]
    if set(modules) != {p.stem for p in HERE.glob("*.lean")}:
        raise SystemExit("Update the Lean check order for the changed module set")
    with tempfile.TemporaryDirectory() as tmp:
        env = model.build(Path(tmp), modules, verbose=True)
        if hosts:
            compare_models(env, hosts[0])


def compare_models(env, host):
    tests = [
        ("1.. |> filter(_ % 2 == 0) |> map(|i| i*i) |> take(5) |> sum", "220"),
        ("let f=|x| if x==0 {1} else {x*f(x-1)}; f(6)", "720"),
        ("let t=|a,b,c| [a,b,c]; t(_,nil,_)(false)(3)", "[false, nil, 3]"),
        ("[-7 / 2, 7 % -3, 0.1 + 0.2]", "[-4, -2, 0.30000000000000004]"),
        ('size("é🇬🇧")', "2"),
        ('uncons("🇬🇧🇬🇧x")', '["🇬🇧", "🇬🇧x"]'),
        ('[#[2, 1, 2], #[], {2}]', "[#[2, 1], #[], 2]"),
        ('ints("3-4 +5")', "[3, -4, 5]"),
        ('map(int, ["-", "+", "+-1", "-0"])', "[nil, nil, nil, 0]"),
        ((HERE/"witnesses.santa").read_text(), "true"),
        # A suffix that fails or loses its guard still records items and End.
        ("""let mut calls = 0
            let xs = unfold(0, |i| { calls = calls + 1; if i < 2 { [i, i + 1] } })
            match xs {
              [.._, 99] { 0 }
              [.._, 1] if false { 1 }
              [a, ..tail] { [a, list(tail), calls] }
            }""", "[0, [1], 3]"),
        # A prefix and a nested suffix must use absolute positions at their own paths.
        ("""let mut calls = 0
            let xs = unfold(0, |i| { calls = calls + 1; if i < 2 { [nil, i + 1] } })
            match [xs] {
              [[nil, .._, 99]] { 0 }
              [[nil, nil]] { calls }
            }""", "3"),
        # Both operands of >> come before either type check.
        ("5 >> (1 / 0)", "ZeroDivision"),
        # An alias named memoize is not the standard binding, so f has no self reference.
        ("let m=memoize; let memoize=m; let f=memoize(|n| if n==0 {0} else {f(n-1)}); f(3)",
         "Name"),
        # A Set spread checks each member before it requests the next.
        ("#[..map(|x| if x==1 {1..} else {1/0}, 1..3)]", "Hash"),
        # Ranges never convert an Integer, however large.
        ("let big=10 |> repeat |> take(400) |> fold(1, *); big..2.5", "Type"),
    ]
    sources = [(model.ROOT / "stdlib/standard.santa").read_text()] + [s for s,_ in tests]
    trees = [model.parse(str(host.resolve()), s.encode()) for s in sources]
    for (_,answer), doc in zip(tests, model.stream(env, trees, 2048), strict=True):
        if doc.get("value", doc.get("error")) != answer:
            raise SystemExit(f"expected {answer}, got {doc}")
    # A dormant import still requires linking. An import-shaped string literal
    # is ordinary data and must reach the evaluator.
    probes = [
        'if false { import "./absent.santa" } else { 42 }',
        '1 / 0; let never = || import "./absent.santa"; 42',
        '["import", "./absent.santa"]',
    ]
    checks = [trees[0], *(model.parse(str(host.resolve()), s.encode()) for s in probes)]
    skipped, closure, data = model.stream(env, checks, 2048)
    unsupported = {"unsupported": "imports", "pulls": 0}
    if skipped != unsupported or closure != unsupported or data.get("value") != probes[-1]:
        raise SystemExit(f"unexpected import handling: {skipped}, {closure}, {data}")
    print(f"{len(tests)} model examples and {len(probes)} scope checks passed")


def check_cli(cli):
    for program, key, expected in [
        (["witnesses.santa"], "value", "true"),
        (["-e", "id(_, 42)"], "code", "Arity"),
        (["-e", "1.. |> map(|x| require(false, \"Type\")) |> limit(1) |> fold(0, +)"],
         "code", "Type"),
    ]:
        run = subprocess.run([cli, "-o", "json", *program], cwd=HERE,
                             text=True, stdout=subprocess.PIPE, timeout=30)
        result = json.loads(run.stdout)
        if result.get(key) != expected or (run.returncode == 0) != (key == "value"):
            raise SystemExit(f"{cli} failed {program}: {result}")
    print(f"{cli} passed the Santa examples")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, action="append", default=[])
    args = parser.parse_args()
    subprocess.run([sys.executable, HERE / "test_corpus.py"], check=True)
    check_proofs(args.cli)
    for executable in args.cli:
        check_cli(executable.resolve())
