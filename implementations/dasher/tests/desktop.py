"""Desktop smoke tests complementing the cross-engine conformance fixtures."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "build"
LIB = ROOT.parents[1] / "stdlib" / "standard.santa"


def run(*args, binary="santa", status=0, **kw):
    result = subprocess.run(
        [BIN / binary, "-o", "json", *args], capture_output=True, text=True, **kw
    )
    assert result.returncode == status, result
    return json.loads(result.stdout)


class Desktop(unittest.TestCase):
    def test_saturation_and_captured_location(self):
        source = """
let mut counter = 0
let up = || counter = counter + 1
let counter = -1
let joiner = |a, b, c| [a, b, c]
joiner(up(), _, _)(_, up())(up())
"""
        self.assertEqual(run("-e", source)["value"], "[1, 3, 2]")

    def test_sibling_tail_calls(self):
        source = """
let left = |n, x| if n == 0 { x } else { right(n - 1, _)(x + 1) }
let right = |n, x| if n == 0 { x } else { x + 1 |> left(n - 1) }
left(100000, 0)
"""
        self.assertEqual(run("-e", source)["value"], "100000")

    def test_replay(self):
        source = """
let mut calls = 0
let xs = unfold(0, |i| {
  calls = calls + 1
  if i == 3 { 1 / 0 }
  [if i > 0 { i }, i + 1]
})
match xs {
  [nil, 9] { false }
  [nil, ..tail] { [calls, take(2, tail), calls, take(2, tail), calls] }
}
"""
        self.assertEqual(run("-e", source)["value"], "[2, [1, 2], 3, [1, 2], 4]")

    def test_persistent_sets(self):
        source = """
let a = #[0]
let b = push(1, a)
let c = push(2, b)
let other = push(42, a)
[a, b, c, other, map(|x| push(x + 10, c), c)]
"""
        self.assertEqual(
            run("-e", source)["value"],
            "[#[0], #[0, 1], #[0, 1, 2], #[0, 42], "
            "#[#[0, 1, 2, 10], #[0, 1, 2, 11], #[0, 1, 2, 12]]]",
        )

    def test_override_path_and_mode(self):
        with tempfile.TemporaryDirectory() as tmp:
            override = Path(tmp) / "standard.santa"
            env = dict(os.environ, SANTA_CONFORMANCE_LIBRARY=str(override))
            result = subprocess.run(
                [BIN / "santa-core", "-e", "1"], capture_output=True, env=env
            )
            self.assertEqual(result.returncode, 1)
            self.assertIn(str(override).encode(), result.stderr)
            override.write_bytes(LIB.read_bytes() + b"\nlet size = |_| 42\n")
            self.assertEqual(
                run("-e", "size([])", binary="santa-core", env=env)["value"], "42"
            )
            self.assertEqual(run("-e", "size([])", env=env)["value"], "0")
            self.assertEqual(
                run("-e", "part_one: 0", binary="santa-core", status=2)["code"],
                "Section",
            )

    def test_require_callback_owns_its_diagnostic(self):
        for source_mode in [False, True]:
            env = dict(os.environ)
            env.pop("SANTA_CONFORMANCE_LIBRARY", None)
            if source_mode:
                env["SANTA_CONFORMANCE_LIBRARY"] = str(LIB)
            cases = [
                ('map(require(false, _), ["Arity"])', "Arity"),
                ('map(require(false, _), ["Hash"])', "Hash"),
                ('fold(false, require, ["Type"])', "Type"),
                ('list(map(require(false, _), seq(["Empty"])))', "Empty"),
            ]
            for script, code in cases:
                with self.subTest(source_mode=source_mode, script=script):
                    error = run("-e", script, binary="santa-core", env=env, status=2)
                    self.assertEqual(error["code"], code)
                    self.assertEqual(error["message"], "A `require` check failed.")
                    column = 6 if script.startswith("list") else 1
                    self.assertEqual(error["location"], {"line": 1, "column": column})
            error = run("-e", "map(upper, [nil])", binary="santa-core", env=env, status=2)
            self.assertEqual(error["message"], "`upper` needs a String, but got nil.")
            error = run("-e", 'chunk(0, [])', binary="santa-core", env=env, status=2)
            self.assertEqual(error["message"], "`chunk` got a value out of range.")

    def test_runner_branch_rollback(self):
        source = """
let mut n = 0
let next = memoize(|i| { n = n + 1; n })
input: [next(1), next]
part_one: [next(2), input[1](1), n]
part_two: [next(3), input[1](2), n]
"""
        result = run("-e", source)
        self.assertEqual(result["part_one"]["value"], "[2, 1, 2]")
        self.assertEqual(result["part_two"]["value"], "[2, 3, 3]")

    def test_runner_rollback_under_heap_limit(self):
        # Saving every intermediate array, or retaining each callback's
        # short-lived cell or memo table, would exceed this heap limit.
        source = """
let mut shared = [0] * 4096
let peek = || shared[0]
part_one: {
  0..8192 |> each |i| {
    let mut temp = assoc(0, i + 1, shared)
    let lookup = memoize(|_| temp)
    shared = lookup(i)
    temp = []
  }
  peek()
}
part_two: peek()
"""
        env = dict(os.environ, NODE_OPTIONS="--max-old-space-size=96")
        result = run("-e", source, env=env)
        self.assertEqual(result["part_one"]["value"], "8192")
        self.assertEqual(result["part_two"]["value"], "0")

    @unittest.skipUnless(Path("/dev/stdin").exists(), "Unix file descriptor access")
    def test_seekable_standard_input(self):
        with tempfile.TemporaryDirectory() as directory, tempfile.TemporaryFile() as data:
            script = Path(directory) / "script.santa"
            script.write_text('read("/dev/stdin")')
            data.write(b"hello\n")
            data.seek(0)
            self.assertEqual(run(script, stdin=data)["value"], '"hello\\n"')

    def test_no_evaluation_with_invalid_output_path(self):
        result = subprocess.run(
            [BIN / "santa", "--emit-wasm", "", "-e", "puts(1)"], capture_output=True
        )
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout, b"")

    def test_malformed_source_has_no_excerpt(self):
        result = subprocess.run(
            [BIN / "santa"], input=b"let x = 1\xff", capture_output=True
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn(b"not valid UTF-8", result.stderr)
        self.assertNotIn(b"let x", result.stderr)

    def test_link_before_effect(self):
        result = run("-e", 'puts(1); false && import "./no.santa"', status=2)
        self.assertEqual(result["code"], "Import")
        self.assertEqual(result["stack"], [])


if __name__ == "__main__":
    unittest.main()
