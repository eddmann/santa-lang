"""Publish the checked-in Sleigh seed and the examples for the two guides."""

import json
import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
DIALECT = ROOT / "dialects/sleigh"


def publish(out):
    # Keep imports and their shared module identities intact. Self-compilation
    # replaces exactly one of these virtual files on the second pass.
    names = sorted(p.name for p in (DIALECT / "compiler").glob("*.sleigh"))
    modules = [DIALECT / "src" / Path(name).with_suffix(".santa") for name in names]
    modules.append(DIALECT / "src/sleighprelude.santa")
    modules.extend((ROOT / "shared/santa").rglob("*.santa"))
    files = {p.relative_to(ROOT).as_posix(): p.read_text() for p in sorted(modules)}
    entry = "website/src/sleigh.santa"
    files[entry] = (ROOT / entry).read_text()
    (out / "sleigh.json").write_text(json.dumps(dict(entry=entry, files=files, names=names)))


def examples():
    # Pair each handwritten dialect example with its existing Santa namesake.
    pairs = {
        "double": """(let double (fn [x] (* x 2)))
(|> (..= 1 6) (map double) sum)""",
        "unpack": """(let [first second ..others] [3 5 8 13])
[(+ first second) others]""",
        "pipeline": """(let parse (>> lines (filter_map int)))
(let product (fold 1 *))

(|> "2\\n?\\n3\\n7" parse product)""",
        "squares": """(let square (fn [n] (* n n)))

(|> (.. 1)
  (filter (fn [n] (== (% n 2) 0)))
  (map square)
  (take 5)
  sum)""",
    }

    def sample(name, source, group):
        return dict(name=name + ".sleigh", group=group, source=source.strip(),
                    value="Ready to run", dialect="sleigh")

    result = [sample(k, v, "Language patterns") for k, v in pairs.items()]
    result.extend([
        sample("twice", TWICE, "Macros"),
        sample("once", ONCE, "Macros"),
        sample("hygiene", HYGIENE, "Macros"),
    ])
    for key, path in [("calories", "aoc2022_day01"), ("dive", "macros/aoc2021_day02")]:
        source = (DIALECT / f"examples/{path}.sleigh").read_text()
        # Browser read() returns nil. Reuse the first public test input.
        fixture = re.search(r'^  (\(input: ".*"\))$', source, flags=re.M)
        if not fixture:
            raise ValueError(f"Missing sample input in {path}")
        source, count = re.subn(r'^\(input: \(read ".*"\)\)$', lambda _: fixture[1], source, flags=re.M)
        if count != 1:
            raise ValueError(f"Expected one puzzle input in {path}")
        result.append(sample(key, source, "Advent of Code"))
    return result


TWICE = """(macro twice [expr] `(+ ,expr ,expr))

(let mut n 0)
(let next (fn [] (set! n (+ n 1))))
[(twice (next)) n]"""

BIND = """(macro twice [expr]
  `(do
     (let value ,expr)
     (+ value value)))"""

ONCE = BIND + "\n\n" + TWICE.split("\n\n")[1]

HYGIENE = """(macro add_to [expr extra]
  `(do
     (let value ,expr)
     (+ value ,extra)))

(let value 20)
(add_to 22 value)"""


def showcases():
    return [
        ("reader", "Reader", "sleighforms", "read", "(+ 20 22)"),
        ("quotation", "Quotation", "sleighsyntax", "run", """(macro surround [forms]
  `[0 ,@(syntax_items forms) 4])

(surround [1 (+ 1 1) 3])"""),
        ("expansion", "Expansion", "sleighmacros", "run", TWICE),
        ("binding", "Bind once", "sleigh", "run", ONCE),
        ("hygiene", "Hygiene", "sleighscopes", "run", HYGIENE),
        ("dive", "Dive!", "sleighback", "test",
         (DIALECT / "examples/macros/aoc2021_day02.sleigh").read_text().strip()),
        ("interpreter", "Interpreter", "sleigheval", "interpret", """(let counter
  (fn [start]
    (let mut n start)
    (fn [] (set! n (+ n 1)))))

(let a (counter 40))
(let b (counter 0))
[(a) (b) (a) (b)]"""),
        ("bootstrap", "Self-compilation", "sleighcompile", "bootstrap",
         (DIALECT / "compiler/sleighcompile.sleigh").read_text().strip()),
    ]
