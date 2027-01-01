"""The wording of diagnostics (§11.5), read from the specification and never from an engine.

Every structured diagnostic must follow a row of the message table for its error
code. Where the program decides the words in a row, they are checked as well.
"""

import re
from pathlib import Path

import catalog
import grammar

SPECIFICATION = (catalog.ROOT / "language/specification.md").read_text(encoding="utf-8")
LIBRARY = catalog.build(SPECIFICATION)
HOST = {"puts": [], "read": [{"name": "path", "accept": ["String"]}]}
TYPES = {
    "Nil": "nil",
    "Boolean": "a Boolean",
    "Integer": "an Integer",
    "Decimal": "a Decimal",
    "String": "a String",
    "List": "a List",
    "Set": "a Set",
    "Dictionary": "a Dictionary",
    "BoundedRange": "a range",
    "UnboundedRange": "a range",
    "LazySequence": "a lazy sequence",
    "Function": "a function",
}
UNIONS = {
    "Number": "a number",
    "Iterable": "a collection or sequence",
    "Sequence": "a sequence",
    "Lazy": "a lazy sequence",
    "Range": "a range",
}
# The names that two kinds of range take only beside each other.
KINDS = {"a bounded range", "an open range"}


def needed(accept):
    """What a library parameter needs, as in "a List, Set or Dictionary"."""
    first, *rest = [TYPES.get(tag) or UNIONS[tag] for tag in accept]
    rest = [phrase.partition(" ")[2] for phrase in rest]
    return " or ".join([", ".join([first, *rest[:-1]]), *rest[-1:]])


def parameters(name):
    entry = LIBRARY.get(name)
    if entry is None:
        return HOST.get(name, [])
    return entry["parameters"] + ([entry["rest"]] if "rest" in entry else [])


def argument(name, parameter, tag):
    """The message for a value of this type as the first argument that does not fit."""
    return f"`{name}` needs {needed(parameter['accept'])}, but got {TYPES[tag]}."


def rows():
    """The table as pairs of an error code and a pattern."""
    section = SPECIFICATION.split("### 11.5 Messages", 1)[1]
    for label, text in re.findall(r"^\| ([A-Z]\w+)[^|]* \| (.+) \|$", section, re.MULTILINE):
        if label == "Error" or text == "Free wording.":
            continue
        pattern = re.escape(text).replace(r"\ ", " ")
        if label == "Arity":
            pattern = pattern.replace("`N`", "(?:`N`|This function)")
            pattern = pattern.replace("2 arguments", r"(?:no arguments|1 argument|\d+ arguments)")
            pattern = pattern.replace("got 3", r"got \d+")
        if "needs" in text:
            pattern = pattern.replace(re.escape("*type*"), "(?P<needs>.+)", 1)
        kinds = {*TYPES.values(), *(KINDS if text.startswith("Expected *type*") else ())}
        phrase = "(?:" + "|".join(sorted(kinds)) + ")"
        pattern = pattern.replace(re.escape("*type*"), phrase)
        pattern = pattern.replace("`N`", "`(?P<name>[^`]+)`").replace("`T`", "`(?P<token>.+)`")
        pattern = re.sub(r"\bT\b", '(?P<path>".*")', pattern)
        yield label, re.compile(pattern, re.DOTALL)
    # The bullets below the table word a failure of require.
    codes = re.search(r"Accept exactly the codes (.+?)\. ", SPECIFICATION)[1]
    for code in re.findall("`(.+?)`", codes):
        yield code, re.compile("A `(?P<name>require)` check failed[.]")


ROWS = list(rows())


def tokens(source):
    """Start and kind of each token up to the first malformed one."""
    found = []
    try:
        for kind, start in grammar.scan(source):
            found.append((start, kind))
    except ValueError:
        pass
    return found


def written(source, line, column):
    """The token at a position, or the scalar there where no token starts (§11.5)."""
    text = source.removeprefix("\ufeff")
    starts = [0, *(m.end() for m in re.finditer(r"\r\n?|\n", text))]
    offset = starts[line - 1] + column - 1
    if offset in {start for start, _ in tokens(text)}:
        return re.split(r"[\r\n]", grammar.TOKEN.match(text, offset).group())[0]
    return text[offset : offset + 1]


def distance(a, b):
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        last, row[0] = row[0], i
        for j, y in enumerate(b, 1):
            last, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, last + (x != y))
    return row[-1]


def unknown(name, source):
    """The message for an unresolved name, with the similar name that it suggests."""
    text = source.removeprefix("\ufeff")
    found = tokens(text)
    known, nesting = [], []
    for (start, kind), (_, after) in zip(found, [*found[1:], (0, "")]):
        if kind in ('"{"', '"["', '"("', '"#["', '"#{"'):
            nesting.append(kind)
        elif kind in ('"}"', '"]"', '")"') and nesting:
            nesting.pop()
        label = after == '":"' and nesting[-1:] != ['"#{"']
        if kind == "Name" and not label:
            known.append(grammar.TOKEN.match(text, start).group())
    limit = 0 if len(name) < 3 else 1 if len(name) < 5 else 2
    near = [(distance(name, other), i, other)
            for i, other in enumerate([*known, *LIBRARY, *HOST]) if other != name]
    best = min(near, default=(limit + 1,))
    hint = f" Did you mean `{best[2]}`?" if best[0] <= limit else ""
    return f"Unknown name `{name}`.{hint}"


def check(case, error):
    """Raise ValueError unless a structured error is worded as §11.5 says."""
    message, code, place = error["message"], error["code"], error["location"]
    sources = {None: case["source"], **case.get("files", {})}
    source = sources[place.get("file")]
    token = written(source, place["line"], place["column"])
    programs = [text for text in sources.values() if isinstance(text, str)]
    if code == "Resource" or case.get("invalid_utf8"):
        return
    matches = [m for row, pattern in ROWS if row == code and (m := pattern.fullmatch(message))]
    if message.startswith("Unknown name "):
        matches = [m for m in [re.fullmatch(re.escape(unknown(token, source)), message)] if m]
    if not matches or not any(fits(m.groupdict(), code, token, programs) for m in matches):
        raise ValueError(f"message at {token!r} is not one of §11.5 for {code}: {message!r}")
    # Several operations share a code. A legal template alone cannot
    # identify the failing call, its argument count or its operand types.
    if "message" in case and message != case["message"]:
        raise ValueError(f"expected {case['message']!r}, got {message!r}")
    # A frame is named after the let that bound its function (§11.3).
    bound = {"<lambda>", "<top-level>"}.union(
        *(re.findall(r"\blet\s+(?:mut\s+)?([A-Za-z][\w?]*)\s*=", text) for text in programs)
    )
    for frame in error["stack"]:
        if frame["function"] not in bound:
            raise ValueError(f"no program function is named {frame['function']!r}")


def fits(words, code, token, programs):
    """Whether the variable words of a message agree with the program."""
    name = words.get("name")
    if words.get("token") is not None and words["token"] != token:
        return False
    if code in ("Name", "Immutable") and name not in (None, token):
        return False
    if words.get("path") and not any(words["path"] in text for text in programs):
        return False
    if name and not any(name in text for text in programs):
        return False
    if words.get("needs"):
        return words["needs"] in {
            needed(p["accept"]) for p in parameters(name) if p["accept"] != ["Value"]
        }
    return True
