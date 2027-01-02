"""Ship the same compiler modules that build the local bootstrap project."""

import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
SOURCE = ROOT / "reference/compiler/compiler"


def publish(out):
    files = {file.relative_to(ROOT).as_posix(): file.read_text()
             for folder in (ROOT / "shared/santa", SOURCE)
             for file in sorted(folder.rglob("*.santa"))}
    entry = "website/src/compiler.santa"
    files[entry] = (ROOT / entry).read_text()
    (out / "compiler.json").write_text(json.dumps(dict(entry=entry, files=files)))

    # The compiler source example compiles a real module from this very project.
    return [
        ("values", "Values", "6 * 7"),
        ("branches", "Branches", "if 6 > 0 { 6 * 7 } else { 0 }"),
        ("closures", "Closures", "let scale = |k| |x| if x > 0 { k * x } else { 0 }\nscale(2)(21)"),
        ("bootstrap", "Bootstrap", files["reference/compiler/compiler/wat.santa"]),
    ]
