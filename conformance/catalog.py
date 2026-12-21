"""Build the bootstrap signature table from the normative library headings."""

import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SERVICES = {
    "int",
    "type",
    "memoize",
    "split",
    "upper",
    "lower",
    "md5",
    "regex_match",
    "regex_match_all",
}
# Additional constraints in §9 prose. Other constraints are in the bodies.
NARROW = {
    ("int", "x"): "Integer | Boolean | Decimal | String",
    ("zip", "more"): "Sequence",
}
IMPLICIT = {"f": "Function", "n": "Integer"}


def build(text):
    catalog = {}
    for name, params, result in re.findall(
        r"^#### `(\w+\??)\(([^)]*)\)` → (.+)$", text, re.MULTILINE
    ):
        entry = {
            "implementation": "service" if name in SERVICES else "santa",
            "parameters": [],
            "result": result,
        }
        for param in params.split(", "):
            key, _, tags = param.partition(": ")
            rest = key.startswith("..")
            key = key.removeprefix("..")
            tags = tags or NARROW.get((name, key), IMPLICIT.get(key, "Value"))
            field = {"name": key, "accept": tags.split(" | ")}
            if rest:
                entry["rest"] = field
            else:
                entry["parameters"].append(field)
        catalog[name] = entry
    return catalog


def check(text):
    expected = build(text)
    actual = json.loads((ROOT / "stdlib/catalog.json").read_text(encoding="utf8"))
    if expected != actual:
        raise ValueError("stale library signatures, run python3 conformance/catalog.py")
    source = (ROOT / "stdlib/standard.santa").read_text(encoding="utf8")
    bindings = re.findall(r"^let (\w+\??) = \|([^|]*)\|", source, re.MULTILINE)
    if len(dict(bindings)) != len(bindings):
        raise ValueError("duplicate reference binding")
    definitions = dict(bindings)
    for name, entry in expected.items():
        if name in SERVICES:
            if name in definitions:
                raise ValueError(f"shadowed service {name}")
            continue
        args = [p["name"] for p in entry["parameters"]]
        if "rest" in entry:
            args.append(".." + entry["rest"]["name"])
        if definitions.get(name, "").replace(" ", "") != ",".join(args):
            raise ValueError(f"missing reference definition or wrong shape for {name}")
    docs = (ROOT / "stdlib/README.md").read_text(encoding="utf8")
    for helper in set(re.findall(r"\brt[A-Z]\w*", source)):
        if f"`{helper}(" not in docs and f"`{helper}`" not in docs:
            raise ValueError(f"undocumented private operation {helper}")
    return expected


if __name__ == "__main__":
    spec = (ROOT / "docs/lang.txt").read_text(encoding="utf8")
    table = build(spec)
    (ROOT / "stdlib/catalog.json").write_text(
        "{\n"
        + ",\n".join(f'  "{k}": {json.dumps(v)}' for k, v in table.items())
        + "\n}\n",
        encoding="utf8",
    )
    check(spec)
