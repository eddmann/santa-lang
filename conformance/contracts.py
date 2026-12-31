"""Every library parameter rejects every tag that its heading leaves out (§9).

The catalog supplies the accepted types, so a new function is covered as soon as
its heading exists. Other arguments are valid and collections are empty, which
shows that the check happens when the call saturates and not when a callback runs.
"""

import json
from pathlib import Path

import messages

VALUES = {
    "Nil": "nil",
    "Boolean": "true",
    "Integer": "1",
    "Decimal": "1.5",
    "String": '"a"',
    "List": "[1]",
    "Set": "#[1]",
    "Dictionary": "#{1: 2}",
    "BoundedRange": "1..2",
    "UnboundedRange": "1..",
    "LazySequence": "seq([1])",
    "Function": "id",
}
RANGE = {"BoundedRange", "UnboundedRange"}
SEQUENCE = {"List", "Set", "String", "LazySequence", *RANGE}
UNIONS = {
    "Value": set(VALUES),
    "Number": {"Integer", "Decimal"},
    "Range": RANGE,
    "Lazy": {"LazySequence"},
    "Sequence": SEQUENCE,
    "Iterable": {*SEQUENCE, "Dictionary"},
}
VALID = {"List": "[]", "Dictionary": "#{}", "Integer": "1", "Function": "id"}


def accepted(parameter):
    return set().union(*(UNIONS.get(t, {t}) for t in parameter["accept"]))


def valid(name, parameter):
    if (name, parameter["name"]) == ("require", "code"):
        return '"Type"'
    tags = accepted(parameter)
    return next((VALID[t] for t in VALID if t in tags), VALUES[min(tags)])


def cases():
    catalog = json.loads(
        (Path(__file__).resolve().parent.parent / "stdlib/catalog.json").read_text("utf-8")
    )
    for name, entry in catalog.items():
        parameters = entry["parameters"] + ([entry["rest"]] if "rest" in entry else [])
        for i, parameter in enumerate(parameters):
            for tag in sorted(set(VALUES) - accepted(parameter)):
                args = [
                    VALUES[tag] if j == i else valid(name, p)
                    for j, p in enumerate(parameters)
                ]
                yield {
                    "id": f"types.{name}_{parameter['name']}_{tag}",
                    "source": f"{name}({', '.join(args)})",
                    "expect": {"error": "Type"},
                    "location": [1, 1],
                    "message": messages.argument(name, parameter, tag),
                    "frames": ["<top-level>"],
                }
