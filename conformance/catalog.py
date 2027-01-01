"""Build the bootstrap signature table from the normative library headings."""

import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SERVICES = {
    "unfold",
    "breakable",
    "require",
    "int",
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
        minimum = len(entry["parameters"])
        maximum = None if "rest" in entry else minimum
        entry["arity"] = {"min": minimum, "max": maximum}
        if name in ("breakable", "reduce", "fold", "each", "scan", "union"):
            entry["break_handler"] = {
                "scope": {"scan": "eager traversal", "union": "outer fold"}.get(
                    name, "invocation"
                ),
                "result": "Nil" if name == "each" else "payload",
            }
        catalog[name] = entry
    return catalog


# In the reference library a single concrete input tag is expressed directly
# in the parameter. Categories such as Number and Sequence use ordinary names.
TAGS = {
    "Nil", "Boolean", "Integer", "Decimal", "String", "List", "Set",
    "Dictionary", "BoundedRange", "UnboundedRange", "LazySequence", "Function",
}


def reference_parameter(field):
    tags, name = field["accept"], field["name"]
    if len(tags) == 1 and tags[0] in TAGS:
        return f"{tags[0]}({name})"
    return name


def arguments(table):
    """One line per function with the types each argument accepts, for messages."""
    lines = []
    for name, entry in table.items():
        fields = ["|".join(p["accept"]) for p in entry["parameters"]]
        if "rest" in entry:
            fields.append(".." + "|".join(entry["rest"]["accept"]))
        lines.append(" ".join([name, *fields]) + "\n")
    return "".join(lines)


def check(text):
    expected = build(text)
    actual = json.loads((ROOT / "stdlib/catalog.json").read_text(encoding="utf8"))
    if expected != actual:
        raise ValueError("stale library signatures, run python3 conformance/catalog.py")
    if arguments(expected) != (ROOT / "stdlib/arguments.txt").read_text(encoding="utf8"):
        raise ValueError("stale argument types, run python3 conformance/catalog.py")
    source = (ROOT / "stdlib/standard.santa").read_text(encoding="utf8")
    # Derived values have no parameter syntax. Check their defining expressions
    # and shapes as well as the ordinary lambda declarations.
    derived = {
        "list": "into([])",
        "set": "into(#[])",
        "dict": "into(#{})",
        "first": "take(1) >> get(0)",
        "second": "take(2) >> get(1)",
        "rest": "skip(1)",
        "repeat": "iterate(id)",
        "ints": 'regex_match_all("-?[0-9]+") >> map(int)',
    }
    bindings = re.findall(r"^let (\w+\??) = (.+)$", source, re.MULTILINE)
    if len(dict(bindings)) != len(bindings):
        raise ValueError("duplicate reference binding")
    definitions = dict(bindings)
    if set(definitions) != set(expected) - SERVICES:
        raise ValueError("reference must define exactly the public Santa functions")
    if re.search(r"\brt[A-Z]\w*", source):
        raise ValueError("unexpected runtime operation")
    # All computed initializers in this edition compose unary partials of
    # already installed binary functions. Their operands must also be in scope.
    available = set(SERVICES)
    for name, body in bindings:
        entry = expected[name]
        args = [reference_parameter(p) for p in entry["parameters"]]
        if "rest" in entry:
            args.append(".." + entry["rest"]["name"])
        if name in derived:
            if body != derived[name] or len(args) != 1 or "rest" in entry:
                raise ValueError(f"unexpected derived definition for {name}")
            for stage in body.split(" >> "):
                target, argument = stage[:-1].split("(", 1)
                if target not in available or expected[target]["arity"] != {
                    "min": 2,
                    "max": 2,
                }:
                    raise ValueError(
                        f"cannot form a unary partial of {target} for {name}"
                    )
                if argument.isidentifier() and argument not in available:
                    raise ValueError(f"unbound {argument} in initializer of {name}")
        elif not body.startswith("|" + ", ".join(args) + "| "):
            raise ValueError(f"wrong reference shape for {name}")
        available.add(name)
    return expected


if __name__ == "__main__":
    spec = (ROOT / "language/specification.md").read_text(encoding="utf8")
    table = build(spec)
    (ROOT / "stdlib/catalog.json").write_text(
        "{\n"
        + ",\n".join(f'  "{k}": {json.dumps(v)}' for k, v in table.items())
        + "\n}\n",
        encoding="utf8",
    )
    (ROOT / "stdlib/arguments.txt").write_text(arguments(table), encoding="utf8")
    check(spec)
