"""After make build, compare the Inside Santa exercises on the standard engines or those named."""

import json
import subprocess
import sys

from inside import exercises
from pathlib import Path

HERE = Path(__file__).resolve().parent
impl = HERE.parent / "implementations"
labs, overrides = exercises()
labs.extend({"slug": slug, **lab} for topics in overrides.values() for slug, lab in topics.items())
engines = json.loads((impl / "engines.json").read_text())
for key in sys.argv[1:] or [k for k, e in engines.items() if not e.get("preview")]:
    engine = engines[key]
    binary = impl / key / engine["binary"]
    for lab in labs:
        for name, src, expected in lab["samples"]:
            data = subprocess.check_output(
                [binary, "-o", "json", "-e", src], timeout=60
            )
            r = json.loads(data)
            actual = "\n".join(
                [line["message"] for line in r["console"]] + [r["value"]]
            )
            assert actual == expected, (
                engine["name"],
                lab["slug"],
                name,
                actual,
                expected,
            )
    print(engine["name"], len(labs), "pairs passed", flush=True)
