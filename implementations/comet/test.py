"""Comet-specific smoke and regression tests. No conformance harness required."""
import json
import os
from pathlib import Path
from subprocess import run
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent
KIT = Path(os.environ.get("SANTA_ROOT", ROOT.parent.parent)).resolve()


def execute(source, *, cmd="santa", flags=(), status=0, library=None):
    env = os.environ.copy()
    env.pop("SANTA_CONFORMANCE_LIBRARY", None)
    if library:
        env["SANTA_CONFORMANCE_LIBRARY"] = str(library)
    result = run([ROOT / cmd, "-o", "json", *flags, "-e", source], timeout=30, env=env,
                 capture_output=True, encoding="utf8")
    if result.returncode != status:
        raise AssertionError((result.returncode, result.stdout, result.stderr))
    return json.loads(result.stdout)


class Comet(unittest.TestCase):
    def test_library(self):
        # A different source must invalidate the compiled library and bypass
        # the default size specialization, even on an ordinary List.
        text = (KIT / "stdlib/standard.santa").read_text(encoding="utf8")
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "custom.santa"
            path.write_text(text + "\nlet size = |_| 12345\n", encoding="utf8")
            self.assertEqual(execute("size([1,2])", library=path)["value"], "12345")
        for library in (None, KIT / "stdlib/standard.santa"):
            self.assertEqual(execute("size([1,2])", library=library)["value"], "2")

    def test_pages(self):
        source = """
          let old = [0] * 70000
          let a = assoc(-2, 42, old)
          let b = assoc(2047, 33, a)
          let c = assoc(2048, 9, b)
          [size(c), old[-2], a[-2], b[2048], c[2047..2049], c[-3..],
           list(c) == c, #[c][list(c)] == c, [..c][-2]]
        """
        self.assertEqual(execute(source)["value"], "[70000, 0, 42, 0, [33, 9], [0, 42, 0], true, true, 42]")

    def assert_both_modes(self, source, expected):
        for library in (None, KIT / "stdlib/standard.santa"):
            with self.subTest(library=library):
                self.assertEqual(execute(source, library=library)["value"], expected)

    def test_shared_windows(self):
        self.assert_both_modes("""
          let raw = list(0..160)
          let slice = raw[10..150]
          let joined = [..slice, ..slice]
          let edited = assoc(140, -7, joined)
          let [first_item, ..middle, last_item] = edited
          let [x, ..xs] = middle
          [first_item, last_item, x, size(xs), middle[139], xs[138],
           raw[10], joined[140], edited[0], edited[138..142],
           #[slice][list(10..150)] == slice, slice * 2 == joined]
        """, "[10, 149, 11, 277, -7, -7, 10, 10, 10, [148, 149, -7, 11], true, true]")

    def test_collision_and_first_key(self):
        # Empty Lists and empty Sets deliberately exercise the same hash bucket.
        self.assert_both_modes("""
          let original = #{[]: nil, #[]: 1, #[2, 1]: 3, 1.0: 4, 1: 5, true: 6, "x": 7}
          let changed = original + #{#[1, 2]: 8, []: 9}
          let #{x, ..other} = changed
          [includes?(original, []), original[[]], original[#[1, 2]], x,
           other, other[#[]], (#[[], #[]] - #[[]]) + #[[]]]
        """, "[true, nil, 3, 7, #{[]: 9, #[]: 1, #[2, 1]: 8, 1.0: 4, 1: 5, true: 6}, 1, #[#[], []]]")

    def test_removal_and_reinsertion(self):
        self.assert_both_modes("""
          let old = set(0..100)
          let rest = old - set(1..80)
          let again = rest + #[4, 3, 0]
          [size(old), size(rest), list(rest)[0..3], list(again)[-4..],
           uncons(again)[0], includes?(uncons(again)[1], 0)]
        """, "[100, 21, [0, 80, 81], [98, 99, 4, 3], 0, false]")

    def test_memo_structural_keys(self):
        self.assert_both_modes("""
          let mut hits = 0
          let f = memoize(|x| { hits = hits + 1; nil })
          [f(#[2, 1]), f(#[1, 2]), f([1]), f(1), f(1.0), hits]
        """, "[nil, nil, nil, nil, nil, 4]")

    def test_runner_table_snapshot(self):
        source = """
          let mut seen = #{}
          let step = memoize(|k| { seen = assoc(k, size(seen), seen); seen })
          input: step(0)
          part_one: [step(1), step(2)]
          part_two: [seen, step(2)]
        """
        for library in (None, KIT / "stdlib/standard.santa"):
            result = execute(source, library=library)
            self.assertEqual(result["part_one"]["value"], "[#{0: 0, 1: 1}, #{0: 0, 1: 1, 2: 2}]")
            self.assertEqual(result["part_two"]["value"], "[#{0: 0}, #{0: 0, 2: 1}]")

    def test_few_large_module_bindings(self):
        # Fewer than 96 statements, but each one contains a block of closures.
        # A reservation and a shared location span the split compilation units.
        steps = "; ".join(f"let step{i} = |x| x + {i}" for i in range(24))
        blocks = "\n".join(f"let m{i} = {{ {steps}; step23 }}" for i in range(16))
        self.assert_both_modes(f"""
          let mut x = 1
          let early = || later(x)
          {blocks}
          let later = |n| m15(n)
          x = 19
          [early(), m0(x), x]
        """, "[42, 42, 19]")

    def test_large_literal_spread(self):
        items = ", ".join(map(str, range(100)))
        self.assert_both_modes(f"let a = [..(0..64), {items}]; [size(a), a[63..66], a[-1]]",
                               "[164, [63, 0, 1], 99]")

    def test_table_failure_stops_demand(self):
        source = """
          dict(map(|i| if i > 2 { 1 / 0 } else if i == 2 { [i] } else { [i, i] }, 0..5))
        """
        for library in (None, KIT / "stdlib/standard.santa"):
            result = execute(source, library=library, status=2)
            self.assertEqual(result["code"], "Pattern")

    def test_tail_control(self):
        source = """
          let loop = |f, n| if n == 0 { break 11 } else { breakable(|| f(f, n-1)) }
          let twice = memoize(|x| loop(loop, x))
          [twice(15000), twice(15000)]
        """
        self.assertEqual(execute(source)["value"], "[11, 11]")

    def test_replay(self):
        source = """
          let mut seen = 0
          let xs = map(|n| { seen = seen + 1; n }, 1..)
          match xs {
            [1,2] { false }
            [_,..rest] { [seen, take(3,rest), seen, take(3,rest), seen] }
          }
        """
        self.assertEqual(execute(source)["value"], "[3, [2, 3, 4], 4, [2, 3, 4], 5]")

    def test_scope_across_compilation_units(self):
        declarations = "\n".join(f"let v{i} = {i}" for i in range(180))
        source = "let a = || end()\n" + declarations + "\nlet end = || v0 + v179\na()"
        self.assertEqual(execute(source)["value"], "179")

    def test_runner(self):
        source = """
          let mut n = 0
          let f = memoize(|k| { puts(k); n = n + 1 })
          input: f(0)
          part_two: [n, f(1)]
          part_one: [n, f(1)]
        """
        self.assertEqual(execute(source, cmd="santa-core", status=2)["code"], "Section")
        result = execute(source)
        for part in ["part_one", "part_two"]:
            self.assertEqual(result[part]["value"], "[1, 2]")
        self.assertEqual([e["message"] for e in result["console"]], ["0", "1", "1"])

    def test_exact_input(self):
        source = r'[lower("ΟΣ"), split("", "क्‍ष"), regex_match("((a)?b)+","abb"), 2.0 / 4]'
        self.assertEqual(execute(source)["value"], '["ος", ["क्‍ष"], ["b", nil], 0.5]')


if __name__ == "__main__":
    unittest.main()
