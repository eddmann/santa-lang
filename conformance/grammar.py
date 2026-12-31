"""Structural release check against the published EBNF, independent of engines.

The scanner handles the line styles used by the distributed sources. The
recognizer checks for a complete derivation. Tree choice, binding restrictions
and evaluation still belong to the implementation under test.
"""

import re
from collections import defaultdict
from functools import lru_cache


def productions(ebnf):
    """Lower nested alternatives, options and repetitions to plain rules."""
    tokens = iter(re.findall(r'"[^"]*"|\w+|[^\s]', ebnf))
    rules = defaultdict(list)

    def group(name, end):
        rhs = []
        for t in tokens:
            if t == end or t == "|":
                rules[name].append(tuple(rhs))
                if t == end:
                    return
                rhs = []
            elif t in ("(", "[", "{"):
                child = len(rules)
                rules[child] = []
                group(child, {"(": ")", "[": "]", "{": "}"}[t])
                if t == "{":
                    rules[child] = [seq + (child,) for seq in rules[child]]
                if t != "(":
                    rules[child].append(())
                rhs.append(child)
            else:
                rhs.append(t)
        raise ValueError(f"unterminated EBNF group {name}")

    for name in tokens:
        if next(tokens, None) != "=":
            raise ValueError(f"expected EBNF assignment for {name}")
        group(name, ".")
    return dict(rules)


DIGITS = r"[0-9](?:_?[0-9])*"
TOKEN = re.compile(
    r"(?P<trivia>[ \t]+|//[^\r\n]*)|(?P<line>\r\n?|\n)|(?P<Sep>;)"
    r'|(?P<String>"(?:[^"\\]|\\["\\nrtbf])*")|(?P<Grave>\x60)'
    r"|(?P<Name>[A-Za-z](?:[A-Za-z0-9_]|[?](?![?]))*)"
    rf"|(?P<Decimal>{DIGITS}\.{DIGITS})|(?P<Integer>{DIGITS})"
    r"|(?P<op>\.\.=|\.\.|#[\[{]|\?\?|\|\||&&|\|>|>>|==|!=|<=|>=|[-+*/%<>(){}\[\]|_=!,:@])"
)
KEYWORDS = {
    "import",
    "let",
    "mut",
    "if",
    "else",
    "match",
    "return",
    "break",
    "true",
    "false",
    "nil",
}


def scan(source):
    text = source.removeprefix("\ufeff")
    pos = 0
    sep = False
    previous = None
    incomplete = False
    nesting = []
    # Unopened blocks of if and match, by nesting depth.
    blocks = []
    # Nesting depth of a let that still needs its equals sign.
    binding = None
    while pos < len(text):
        m = TOKEN.match(text, pos)
        if not m:
            raise ValueError(f"unrecognized token at scalar {pos + 1}")
        pos = m.end()
        value = m.group()
        kind = m.lastgroup
        if kind == "trivia":
            continue
        if kind == "line":
            if (
                (not nesting or nesting[-1] == "body")
                and not incomplete
                and previous not in (None, "{", ",", "=", ":", "|>", ">>", "??", "else")
            ):
                sep = True
            continue
        if kind == "Sep":
            if previous is not None or m.start() == 0:
                yield "Sep", m.start()
            previous = None
            sep = False
            continue
        opens = value == "{" and blocks and blocks[-1][0] == len(nesting)
        if value == "=" and binding == len(nesting):
            binding = None
            sep = False
        if sep and not opens and value not in ("}", "else", "|>", ">>", "??"):
            if previous is not None or m.start() == 0:
                yield "Sep", m.start()
        if (kind in ("Integer", "Decimal") or value == "_") and re.match(
            r"(?!\?\?)[A-Za-z_0-9?]", text[pos : pos + 2]
        ):
            raise ValueError(f"invalid token continuation at scalar {pos + 1}")
        if value == "let":
            binding = len(nesting)
        if value in ("if", "match"):
            blocks.append((len(nesting), "arms" if value == "match" else "body"))
        if value == "{":
            nesting.append(blocks.pop()[1] if opens else "body")
        elif value in ("[", "(", "#[", "#{"):
            nesting.append("list")
        elif value in ("]", ")", "}") and nesting:
            nesting.pop()
        # An operator after a completed operand still needs its RHS.
        incomplete = (
            value
            in {
                "+",
                "-",
                "*",
                "/",
                "%",
                "<",
                "<=",
                ">",
                ">=",
                "==",
                "!=",
                "&&",
                "||",
                "..=",
            }
            and previous not in (None, "(", "{", "[", "#[", "=", ",", ":")
            and not sep
        )
        previous = value
        sep = False
        yield (f'"{value}"' if kind == "op" or value in KEYWORDS else kind), m.start()


class Grammar:
    def __init__(self, ebnf):
        self.rules = productions(ebnf)

        self.failure = lru_cache(maxsize=4096)(self._failure)

    def _failure(self, tokens):
        """Earley recognition. Each item stores its remaining symbols and origin."""
        chart = [defaultdict(set) for _ in range(len(tokens) + 1)]
        agenda = [("$", ("Program",), 0)]
        for i in range(len(chart)):
            pending = agenda
            agenda = []
            seen = set()
            nullable = set()
            while pending:
                item = pending.pop()
                if item in seen:
                    continue
                seen.add(item)
                lhs, rest, start = item
                if not rest:
                    if start == i:
                        nullable.add(lhs)
                    pending.extend(chart[start][lhs])
                    continue
                head = rest[0]
                advanced = (lhs, rest[1:], start)
                if head in self.rules:
                    waiting = chart[i][head]
                    if not waiting:
                        rules = self.rules[head]
                        # §3.2 commits to the block form before parsing a Suite.
                        if head == "Suite" and i < len(tokens) and tokens[i] == '"{"':
                            rules = [("Block",)]
                        pending.extend((head, rule, i) for rule in rules)
                    waiting.add(advanced)
                    if head in nullable:
                        pending.append(advanced)
                elif i < len(tokens) and tokens[i] == head:
                    agenda.append(advanced)
            if not agenda:
                if i == len(tokens) and ("$", (), 0) in seen:
                    return None
                return i
        return len(tokens)

    def check(self, source, label):
        pairs = list(scan(source))
        at = self.failure(tuple(t for t, _ in pairs))
        if at is not None:
            offset = pairs[at][1] if at < len(pairs) else len(source)
            line = source.count("\n", 0, offset) + 1
            raise ValueError(
                f"{label}:{line} no complete parse near {source[offset : offset + 28]!r}"
            )
