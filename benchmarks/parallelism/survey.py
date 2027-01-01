"""Inventory likely pipelines and emitted Rudolph range calls without running solutions."""
import argparse
import json
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
SANTA = HERE.parents[1] / "santa"
MAPS = {"map", "filter", "filter_map", "flat_map"}
ENDS = {"sum", "min", "max", "count"}
ARITY = {**dict.fromkeys(MAPS | {"count", "reduce", "any?", "all?", "find"}, 2),
         **dict.fromkeys({"sum", "min", "max", "size", "first"}, 1), "fold": 3}


def tag(node):
    if isinstance(node, list) and node and isinstance(node[0], str):
        return node[0]


def pipeline(node, env, seen=()):
    kind = tag(node)
    if kind == "name":
        name = node[1]
        if name in env and name not in seen:
            return pipeline(env[name], env, (*seen, name))
        return [name]
    if kind == "binary" and node[1] in ("|>", ">>"):
        return pipeline(node[2], env, seen) + pipeline(node[3], env, seen)
    if kind == "call":
        stages = pipeline(node[1], env, seen)
        if stages[-1] in ARITY and len(node[2]) >= ARITY[stages[-1]]:
            return pipeline(node[2][-1], env, seen) + stages
        return stages
    if kind == "body" and node[1]:
        return pipeline(node[1][-1], env, seen)
    return [None]


def signatures(node, env, scope="global", nested=False):
    if not isinstance(node, list):
        return
    kind = tag(node)
    if kind == "section":
        if node[1] in ("part_one", "part_two"):
            yield from signatures(node[3], env, node[1], nested)
    elif kind == "body":
        env = env.copy()
        for item in node[1]:
            yield from signatures(item, env, scope, nested)
            if tag(item) == "let" and tag(item[1]) == "name":
                env[item[1][1]] = item[3]
    elif kind == "lambda":
        env = env.copy()
        for param in node[1]:
            if tag(param) == "name":
                env.pop(param[1], None)
        yield from signatures(node[2], env, scope, True)
    else:
        if kind in ("binary", "call"):
            stages = pipeline(node, env)
            i = len(stages) - 1
            while i and stages[i - 1] in MAPS:
                i -= 1
            if i < len(stages) - 1 and stages[-1] in ARITY.keys() - MAPS:
                yield scope, nested, tuple(stages[i:])
        for child in node:
            yield from signatures(child, env, scope, nested)


def parse(path):
    # Santa's Display for these trees is JSON-like. Replace only unquoted nil.
    result = subprocess.run([SANTA, "--impl", "dancer", HERE / "tree.santa"],
                            input=path.read_bytes(), capture_output=True, check=True, timeout=30)
    data = re.sub(r'"(?:\\.|[^"\\])*"|\bnil\b',
                  lambda m: "null" if m[0] == "nil" else m[0], result.stdout.decode())
    tree = json.loads(data)
    if tag(tree) != "body":
        raise ValueError(f"Unable to parse {path}")
    return tree


def outlines(*args):
    with TemporaryDirectory() as folder:
        ir = Path(folder) / "module.ll"
        subprocess.run([SANTA, "--impl", "rudolph", "--emit-llvm", ir, *args],
                       capture_output=True, check=True, timeout=30)
        return ir.read_bytes().count(b"call i64 @st_parallel_range(")


def survey(paths):
    if outlines("-e", "1..=1000000 |> filter(_ % 3 != 0) |> map(_ * 2) |> sum") != 1:
        raise ValueError("Rudolph range control failed")
    hits = set()
    calls = []
    for path in paths:
        hits.update((path, *hit) for hit in signatures(parse(path), {}))
        calls.append(outlines(path))
    print(f"{len(paths)} files, {sum(calls)} range calls in {sum(map(bool, calls))} files")
    for label, subset in (("all", hits), ("direct in parts", [
            h for h in hits if h[1] != "global" and not h[2]])):
        for name, group in (("any", subset), ("sum/min/max/count", [
                h for h in subset if h[3][-1] in ENDS])):
            print(label, name, len({h[0] for h in group}), "files,", len(group), "signatures")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sources", type=Path, nargs="+")
    survey({path.resolve() for path in parser.parse_args().sources})
