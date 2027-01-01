"""Check the consequences of splitting a synthetic eager map across isolated CLIs."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from functools import cache
import json
from math import comb
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
ENGINES = json.loads((ROOT / "implementations/engines.json").read_text())
# Cluster expensive rows and alternate the parity of the first item in each shard.
SIZES = [6 + i % 8 + 17 * (i // 16) for i in range(64)]


def measure(n):
    @cache
    def ways(slots, k):
        if not k or slots <= 0:
            return
        ways(slots - 1, k)
        ways(slots - 2, k - 1)

    k = n // 3
    ways(n, k)
    # Remove one compulsory empty slot between each pair of consecutive marks.
    return [comb(n - k + 1, k), ways.cache_info().misses]


def invoke(engine, *args, error=None):
    proc = subprocess.run([ROOT / "santa", "--impl", engine, "-o", "json", *args],
                          capture_output=True, text=True, timeout=30)
    if proc.returncode != (2 if error else 0):
        raise RuntimeError(f"{engine} exited {proc.returncode}: {proc.stderr} {proc.stdout}")
    doc = json.loads(proc.stdout)
    if error:
        if doc.get("type") != "error" or doc.get("code") != error:
            raise ValueError(f"{engine} expected {error}, got {doc}")
    elif doc.get("type") == "script" and doc["status"] == "complete" and not doc["console"]:
        return doc["value"]
    else:
        raise ValueError(f"{engine} unexpected output: {doc}")


def run(engine, sizes):
    text = "".join(f"{n} 2 + 3 *\n" for n in sizes)
    with TemporaryDirectory() as directory:
        script = Path(directory) / "rows.santa"
        shutil.copyfile(HERE / script.name, script)
        script.with_name("rows.txt").write_text(text, encoding="utf-8")
        actual = invoke(engine, script)
    measures = [measure(n) for n in sizes]
    values = [(n + 2) * 3 for n in sizes]
    expected = [measures, values, sum(m[0] for m in measures), sum(values),
                list(range(1, len(sizes) + 1)), [1 + sizes[0] % 2] * len(sizes)]
    if actual != json.dumps(expected):
        raise ValueError(f"{engine} wrong row results for {sizes}: {actual}")
    return json.loads(actual)


def busiest(costs, workers, grain):
    """Simulate next-free chunk claims, using cache misses as the only cost."""
    loads = [0] * workers
    for start in range(0, len(costs), grain):
        loads[loads.index(min(loads))] += sum(costs[start:start + grain])
    return max(loads)


def probe(engine):
    whole = run(engine, SIZES)
    with ThreadPoolExecutor(max_workers=2) as pool:
        shards = list(pool.map(lambda sizes: run(engine, sizes),
                               [SIZES[i:i + 16] for i in range(0, 64, 16)]))
    joined = [sum(column) if isinstance(column[0], int) else sum(column, [])
              for column in zip(*shards)]
    if whole[:4] != joined[:4]:
        raise ValueError(f"{engine} independent rows changed")
    changed = [sum(a != b for a, b in zip(x, y, strict=True))
               for x, y in zip(whole[4:], joined[4:], strict=True)]
    if changed != [48, 32]:
        raise ValueError(f"{engine} missing negative control: {changed}")

    callback = "let f = |i| if i == 0 { nil } else { 1 / 0 }; "
    invoke(engine, "-e", callback + "[0, 1] |> map(f) |> sum", error="ZeroDivision")
    invoke(engine, "-e", callback + "0..2 |> map(f) |> sum", error="Type")
    if invoke(engine, "-e", "[9007199254740992, 1, -9007199254740992, 0.0] |> sum") != "0.0":
        raise ValueError(f"{engine} changed late Decimal order")

    costs = [m[1] for m in whole[0]]
    print(f"{engine} verified {len(costs)} rows, changed positions/heads {changed}, "
          f"memo misses {sum(costs)} (range {min(costs)}..{max(costs)})")
    for workers in (1, 2, 4, 8):
        grain = max(1, len(costs) // (8 * workers))
        print(f"  {workers} lanes, maximum modelled misses: "
              f"equal blocks {busiest(costs, workers, len(costs) // workers)}, "
              f"dynamic {busiest(costs, workers, grain)} (grain {grain})")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("engine", nargs="+", choices=ENGINES)
    for engine in parser.parse_args().engine:
        probe(engine)
