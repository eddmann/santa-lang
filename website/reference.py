"""Capture Lean observations on demand. Static builds check the sources for drift."""

import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
REFERENCE = ROOT / "reference"
LEAN = REFERENCE / "lean"
SHARED = ROOT / "shared/santa"
INTERPRETER = ROOT / "reference/interpreter/interpreter.santa"
CAPTURE = HERE / "src/inside/observations.json"


def examples():
    def file(name):
        return (ROOT / f"examples/fundamentals/{name}.santa").read_text().strip()

    return [
        ("Double and sum", file("double"), "42",
         "The same six values as the engine tour. Each value doubles before the sum."),
        ("Even squares", file("squares"), "220",
         "Only five even numbers are needed. The model also counts work by library producers."),
        ("Zero demand", "1.. |> map(|x| x / 0) |> take(0)", "[]",
         "No item is requested. The division never runs."),
        ("An item can be nil", "uncons([nil, 7])", "[nil, [7]]",
         "A pair carries a first item and a tail. Only a bare nil means there was no item."),
        ("False is present", "false ?? (1 / 0)", "false",
         "The left side is present, so the division on the right never runs."),
        ("A captured cell", "let mut n = 0\nlet bump = || { n = n + 1 }\n[bump(), bump(), n]", "[1, 2, 2]",
         "Both calls update the same captured cell. Its final value survives the second call."),
    ]


def fingerprint():
    files = [*sorted(SHARED.rglob("*.santa")), *sorted(SHARED.glob("*.py")),
             ROOT / "stdlib/standard.santa", LEAN / "lean-toolchain",
             LEAN / "model.py", *sorted(LEAN.glob("*.lean")),
             *sorted((ROOT / "implementations/dancer/unicode").glob("*.bin"))]
    h = hashlib.sha256(json.dumps(examples()).encode())
    for path in files:
        h.update(path.relative_to(ROOT).as_posix().encode() + b"\0" + hashlib.sha256(path.read_bytes()).digest())
    return h.hexdigest()


def capture():
    sys.path.insert(0, str(LEAN))
    import model

    host = os.environ.get("SANTA", str(ROOT / "implementations/dancer/target/release/santa"))
    trees = [model.parse(host, (ROOT / "stdlib/standard.santa").read_bytes())]
    trees += [model.parse(host, source.encode()) for _, source, _, _ in examples()]
    with tempfile.TemporaryDirectory() as tmp:
        results = model.stream(model.build(Path(tmp)), trees, 2048)
    for (_, _, expected, _), result in zip(examples(), results, strict=True):
        if result.get("value") != expected:
            raise ValueError(f"Expected {expected}, received {result}")
    CAPTURE.write_text(json.dumps(dict(fingerprint=fingerprint(), results=results), indent=2) + "\n")


def context():
    recorded = json.loads(CAPTURE.read_text())
    if recorded["fingerprint"] != fingerprint():
        raise ValueError("Reference sources changed. Run python3 website/reference.py")
    samples = []
    for (name, source, expected, note), result in zip(examples(), recorded["results"], strict=True):
        assert result["value"] == expected and type(result["pulls"]) is int
        samples.append(dict(name=name, source=source, note=note, **result))
    laws = (LEAN / "Laws.lean").read_text()
    proof = laws[laws.index("theorem itemsAreNotEnd"):].split("\n\n")[0]
    return dict(observations=samples, proof=proof)


if __name__ == "__main__":
    capture()
    print("Recorded", len(context()["observations"]), "Lean evaluations")
