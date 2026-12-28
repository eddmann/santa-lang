"""Compare the executable model with shared Core fixtures by value or error code.

This shares the Santa-in-Santa parser. Keep parser rejections and resource
bounds visible. It is a semantic comparison, not a CLI conformance adapter.
"""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import os
import subprocess
import sys
import tempfile

import model

sys.path.insert(0, str(model.ROOT/"implementations/prancer"))
import adapter

# Cases beyond a resource bound of the model, each with the reason. Any other
# inconclusive case fails, and so does a listed case that now completes.
LIMITS = json.loads((model.HERE / "limits.json").read_text())


def evaluated(case, trees, limits=LIMITS):
    """A parser rejection or a listed case marked not to run never reaches Lean."""
    return "ast" in trees[case["id"]] and limits.get(case["id"], {}).get("run", True)


def trees_for(cases, host):
    # Parse independent source strings as data. Split a batch on a static
    # rejection to identify the individual error without reading expectations.
    interpreter = adapter.bundle.interpreter()
    separator = "SantaModelSourceBoundary"
    while any(separator in c["source"] for c in cases):
        separator += "X"
    command = adapter.driver(interpreter, action=f'map(parse, split("{separator}",program))')
    results = {}

    def group(rows):
        src = separator.join(c["source"] for c in rows)
        doc = adapter.execute(host, command, src.encode(), 120)
        if doc["type"] == "error":
            if len(rows) > 1:
                split = len(rows) // 2
                group(rows[:split])
                group(rows[split:])
            else:
                results[rows[0]["id"]] = {"error": doc["code"]}
            return
        raw = model.encode_tree(doc["value"])
        # Retain literal decimals and arbitrary-precision integers verbatim.
        start = 1
        decoder = json.JSONDecoder()
        for case in rows:
            while raw[start] in ", ":
                start += 1
            _, end = decoder.raw_decode(raw, start)
            results[case["id"]] = {"ast": raw[start:end]}
            start = end
        if raw[start:] != "]":
            raise ValueError("parser returned an unexpected number of trees")

    for i in range(0, len(cases), 48):
        group(cases[i:i+48])
    return results


def contains_import(tree):
    """Decide scope independently of the evaluator, including dormant branches."""
    if not isinstance(tree, list):
        return False
    if len(tree) == 2 and tree[0] == "import" and isinstance(tree[1], str):
        return True
    return any(contains_import(child) for child in tree)


def successful(report):
    statuses = {row["status"] for row in report["results"].values()}
    return "pass" in statuses and statuses <= {"pass", "excluded", "limited"}


def compare(cases, trees, docs, depth, scope, limits=LIMITS):
    results = {}
    it = iter(docs)
    for case in cases:
        key = case["id"]
        tree = trees[key]
        phase = "lean" if "ast" in tree else "parser"
        limit = limits.get(key)
        if evaluated(case, trees, limits):
            actual = next(it)
        else:
            actual = {"inconclusive": limit["inconclusive"]} if phase == "lean" else tree
        value = {k: v for k, v in actual.items() if k != "pulls"}
        status = "pass" if value == case["expect"] else "mismatch"
        if (scope == "single-file" and phase == "lean"
                and actual == {"unsupported": "imports", "pulls": 0}
                and contains_import(json.loads(tree["ast"]))):
            status = "excluded"
        elif "inconclusive" in value or "unsupported" in value:
            status = "inconclusive"
        if limit:
            known = value == {"inconclusive": limit["inconclusive"]}
            status = "limited" if known else "stale_limit"
        row = dict(phase=phase, status=status)
        if status == "limited":
            row["reason"] = limit["reason"]
        if status != "pass":
            row.update(actual=value, expected=case["expect"])
        results[key] = row
    if next(it, None) is not None:
        raise ValueError("unexpected extra model result")
    counts = Counter(f"{r['phase']}_{r['status']}" for r in results.values())
    return dict(scope=scope, depth=depth, fixtures=len(results), counts=dict(counts),
                results=results)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", default=os.environ.get("SANTA", "santa"))
    parser.add_argument("--match", default=".")
    parser.add_argument("--scope", choices=["single-file", "all"], default="single-file",
                        help="list imports separately (default) or require every selected case")
    parser.add_argument("--report", required=True, type=Path)
    parser.add_argument("--native", action="store_true",
                        help="compile the evaluator with leanc for a large run")
    parser.add_argument("--depth", type=int, default=2048)
    args = parser.parse_args()
    exported = subprocess.check_output([sys.executable, model.ROOT/"conformance/run.py",
                                      "--dump", "--profile", "core", "--core-api",
                                      "--match", args.match])
    cases = list(map(json.loads, exported.splitlines()))
    if not cases or args.depth < 1:
        parser.error("empty selection or invalid depth")
    if args.match == "." and (unknown := LIMITS.keys() - {c["id"] for c in cases}):
        parser.error(f"limits.json lists unknown cases: {sorted(unknown)}")
    evidence = adapter.evidence(args.host)
    evidence["lean_version"] = subprocess.check_output(
        ["lean", "--version"], cwd=model.HERE, text=True).strip()
    files = [model.HERE / "lean-toolchain", *sorted(model.HERE.glob("*.lean")),
             model.HERE / "model.py", model.HERE / "limits.json", Path(__file__),
             *sorted((model.ROOT / "implementations/dancer/unicode").glob("*.bin"))]
    evidence["model_files_sha256"] = {
        str(path.resolve().relative_to(model.ROOT)): hashlib.sha256(path.read_bytes()).hexdigest()
        for path in files
    }
    trees = trees_for(cases, args.host)
    standard = model.parse(args.host, (model.ROOT/"stdlib/standard.santa").read_bytes())
    sources = [standard] + [trees[c["id"]]["ast"] for c in cases if evaluated(c, trees)]
    with tempfile.TemporaryDirectory() as tmp:
        if args.native:
            docs = model.stream(os.environ, sources, args.depth, model.native_build(Path(tmp)))
        else:
            docs = model.stream(model.build(Path(tmp)), sources, args.depth)
    report = compare(cases, trees, docs, args.depth, args.scope)
    report.update(evidence)
    report["execution"] = "native" if args.native else "lean --run"
    report["fixtures_sha256"] = hashlib.sha256(exported).hexdigest()
    args.report.write_text(json.dumps(report, indent=2) + "\n")
    print(f"{args.scope}  {len(cases)} fixtures  {report['counts']}")
    return int(not successful(report))


if __name__ == "__main__":
    raise SystemExit(main())
