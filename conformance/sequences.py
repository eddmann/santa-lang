"""Small exhaustive Core examples with expectations computed on finite Python lists."""

from itertools import product


def display(items):
    return "[" + ", ".join(items) + "]"


def positions():
    """Check missing slots, exact cardinality and rest placement independently of traversal."""
    for n, left, right, exact in product(
        range(7), range(4), range(-1, 4), (False, True)
    ):
        prefix = [f"a{i}" for i in range(left)]
        suffix = [f"z{i}" for i in range(right)]
        rest = right >= 0
        pat = display(prefix + (["..tail"] if rest else []) + suffix)
        result = display(prefix + (["list(tail)"] if rest else []) + suffix)
        accepts = n >= left + right if rest else n == left
        data = ["nil", "false", "0", '""', "1", "2"][:n]
        sources = {
            "stream": (f"unfold({display(data)}, uncons, {n + 4})", data),
            "up": (f"0..{n}", list(map(str, range(n)))),
            "down": (f"{n}..0", list(map(str, range(n, 0, -1)))),
        }
        for kind, (xs, values) in sources.items():
            if exact:
                source = f"match {xs} {{ {pat} {{ {result} }} _ {{ false }} }}"
            else:
                source = f"let {pat} = {xs}; {result}"
            # Allocate from the front first. Then take from the back of the
            # unused portion, padding on the left of the suffix if necessary.
            fields = (values + ["nil"] * left)[:left]
            if rest:
                unused = values[left:]
                stop = max(0, len(unused) - right)
                fields.append(display(unused[:stop]))
                fields.extend(["nil"] * max(0, right - len(unused)) + unused[stop:])
            expected = display(fields) if not exact or accepts else "false"
            mode = "match" if exact else "bind"
            end = str(right) if rest else "none"
            yield {
                "id": f"positions.{kind}_{mode}_{n}_{left}_{end}",
                "source": source,
                "expect": {"value": expected},
            }


def ceilings():
    """Compare the propagated bound and actual size after filtering."""
    for n, step, cutoff in product(range(8), range(1, 5), range(4)):
        length = max(0, n - cutoff)
        prefix = f"let xs = seq(0..{n}) |> filter(_ >= {cutoff}); "
        for name, expr, measure in (
            ("select", "xs", lambda k: k),
            ("map", "map(id,xs)", lambda k: k),
            ("by", f"by({step},xs)", lambda k: len(range(0, k, step))),
            ("chunk", f"chunk({step},xs)", lambda k: len(range(0, k, step))),
            ("skip", f"skip({step},xs)", lambda k: max(0, k - step)),
            ("scan", "scan(0,+,xs)", lambda k: k + 1),
            ("zip", f"zip(0..,xs,0..{step})", lambda k: min(k, step)),
        ):
            if step != 1 and name in {"select", "map", "scan"}:
                continue
            cap, actual = measure(n), measure(length)
            yield {
                "id": f"ceilings.{name}_{n}_{step}_{cutoff}",
                "source": prefix
                + f"let ys = {expr}; [bound(ys), size(ys), size(list(ys))]",
                "expect": {"value": f"[{cap}, {actual}, {actual}]"},
            }
