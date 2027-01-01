"""Small, deterministic Santa programs with independently computed answers."""

from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

import puzzles


def program(path):
    return (Path(__file__).parent / path).read_text(encoding="utf-8")


@dataclass(frozen=True)
class Workload:
    name: str
    base: int
    body: str
    answer: Callable[[int], int]
    stress: tuple[int, int] | None = None
    suite: str = "micro"

    def sizes(self, scale, stress):
        if stress:
            return [self.stress[0]] if self.stress else []
        return [self.base * scale, self.base * scale * 4]

    def expected(self, n):
        # Avoid constructing a second 30-million-turn table in the harness.
        if self.stress and self.stress[0] == n:
            return self.stress[1]
        return self.answer(n)

    def source(self, n):
        return f"let n = {n}\n{self.body.strip()}\n"


def identity(n):
    return n


def doubled_sum(n):
    return n * (n + 1)


def triangular(n):
    return n * (n + 1) // 2


def page_checksum(n):
    pages = n // 1024
    return n + pages + 1024 * triangular(pages - 1)


def histogram(n):
    full, extra = divmod(n, 97)
    return (97 - extra) * full**2 + extra * (full + 1)**2


def byte_sum(n):
    return (n // 256) * triangular(255) + triangular(n % 256 - 1)


WORKLOADS = [
    Workload("range-map", 2000, program("micro/range-map.santa"), doubled_sum),
    Workload("startup", 1, program("micro/startup.santa"), identity),
    Workload(
        "shared-key",
        2048,
        program("micro/shared-key.santa"),
        byte_sum,
    ),
    Workload("shadow-loop", 2048, program("micro/shadow-loop.santa"), identity),
    Workload("structural-key", 2048, program("micro/structural-key.santa"), byte_sum),
    Workload("numeric-loop", 10000, program("micro/numeric-loop.santa"), triangular),
    Workload(
        "constant-fill",
        65536,
        program("workloads/constant-fill.santa"),
        page_checksum,
        (8388608, 34363940864),
    ),
    Workload(
        "callback-map",
        2000,
        program("micro/callback-map.santa"),
        doubled_sum,
    ),
    Workload("fold", 2000, program("micro/fold.santa"), doubled_sum),
    Workload("count", 2500, program("micro/count.santa"), lambda n: n // 3),
    Workload("list-build", 1000, program("micro/list-build.santa"), identity),
    Workload(
        "list-walk",
        1000,
        program("workloads/list-walk.santa"),
        identity,
    ),
    Workload(
        "set-lookup",
        500,
        program("micro/set-lookup.santa"),
        identity,
    ),
    Workload(
        "dictionary",
        400,
        program("workloads/dictionary.santa"),
        triangular,
    ),
    Workload(
        "dictionary-walk",
        300,
        program("workloads/dictionary-walk.santa"),
        triangular,
    ),
    Workload(
        "stored-size",
        100,
        program("micro/stored-size.santa"),
        lambda n: n * n,
    ),
    Workload(
        "text-walk",
        500,
        program("workloads/text-walk.santa"),
        identity,
    ),
    Workload(
        "text-window",
        300,
        program("workloads/text-window.santa"),
        identity,
    ),
    Workload(
        "grapheme-window",
        300,
        program("workloads/grapheme-window.santa"),
        identity,
    ),
    Workload(
        "lazy-prefix",
        500,
        program("workloads/lazy-prefix.santa"),
        lambda n: 2 * doubled_sum(n),
        suite="stdlib",
    ),
    Workload(
        "zip-shortest",
        500,
        program("workloads/zip-shortest.santa"),
        triangular,
        suite="stdlib",
    ),
    Workload(
        "big-integers",
        1000,
        program("micro/big-integers.santa"),
        lambda n: 2**64 + triangular(n),
    ),
    Workload("parse-records", 150, program("stdlib/parse-records.santa"),
             lambda n: 16 * n, suite="stdlib"),
    Workload("histogram", 1500, program("stdlib/histogram.santa"), histogram, suite="stdlib"),
    Workload("ranked", 500, program("stdlib/ranked.santa"),
             lambda n: sum(sorted((i * 37) % 101 for i in range(n))[-20:]), suite="stdlib"),
    Workload("scan-prefix", 1000, program("stdlib/scan-prefix.santa"),
             lambda n: (n - 1) * n * (2 * n - 1) // 6, suite="stdlib"),
    Workload("chunk-join", 400, program("stdlib/chunk-join.santa"),
             lambda n: 2 * n + n // 2 - 1, suite="stdlib"),
    Workload("overlap", 600, program("stdlib/overlap.santa"),
             lambda n: 6 * triangular((n - 1) // 3), suite="stdlib"),
    Workload("aoc-2021-01", 2000, program("advent-of-code/aoc-2021-01.santa"),
             puzzles.sonar, suite="aoc"),
    Workload(
        "aoc-2018-14",
        2000,
        program("advent-of-code/aoc-2018-14.santa"),
        puzzles.recipes,
        (258555, 1491758710),
        suite="aoc",
    ),
    Workload(
        "aoc-2020-15",
        2000,
        program("advent-of-code/aoc-2020-15.santa"),
        puzzles.memory_game,
        (30000000, 175594),
        suite="aoc",
    ),
    Workload(
        "aoc-2020-23",
        2000,
        program("advent-of-code/aoc-2020-23.santa"),
        puzzles.cups,
        (10000000, 149245887792),
        suite="aoc",
    ),
]

SUITES = ("micro", "stdlib", "aoc")


def select(suites, cases, stress):
    selected = [w for w in WORKLOADS if not suites or w.suite in suites]
    if cases:
        selected = [w for w in selected if w.name in cases]
        missing = set(cases) - {w.name for w in selected}
        if missing:
            raise ValueError("cases outside selected suites: " + ", ".join(sorted(missing)))
    if stress:
        selected = [w for w in selected if w.stress]
    if not selected:
        raise ValueError("no matching workloads")
    return selected
