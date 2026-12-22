"""Small, deterministic Santa programs with independently computed answers."""

from collections.abc import Callable
from dataclasses import dataclass


@dataclass(frozen=True)
class Workload:
    name: str
    base: int
    body: str
    answer: Callable[[int], int]

    def source(self, n):
        return f"let n = {n}\n{self.body.strip()}\n"


def identity(n):
    return n


def doubled_sum(n):
    return n * (n + 1)


def triangular(n):
    return n * (n + 1) // 2


WORKLOADS = [
    Workload("range-map", 2000, "1..=n |> map(_ * 2) |> sum", doubled_sum),
    Workload(
        "callback-map",
        2000,
        """
let double = |x| x * 2
1..=n |> map(|x| double(x)) |> sum
""",
        doubled_sum,
    ),
    Workload("fold", 2000, "1..=n |> fold(0, |a, x| a + 2 * x)", doubled_sum),
    Workload("count", 2500, "1..=n |> count(|i| i % 3 == 0)", lambda n: n // 3),
    Workload("list-build", 1000, "0..n |> list |> size", identity),
    Workload(
        "list-walk",
        1000,
        """
let xs = [1] * n
let walk = |rest, acc| if let [head, tail] = uncons(rest) {
  walk(tail, acc + head)
} else { acc }
walk(xs, 0)
""",
        identity,
    ),
    Workload(
        "set-lookup",
        500,
        """
let mut seen = {}
0..n |> each |i| {
  if !includes?(seen, i) { seen = seen + {i} }
}
size(seen)
""",
        identity,
    ),
    Workload(
        "dictionary",
        400,
        """
let mut d = #{}
0..n |> each |i| { d = assoc(i, i + 1, d) }
0..n |> fold(0, |a, i| a + d[i])
""",
        triangular,
    ),
    Workload(
        "dictionary-walk",
        300,
        """
let d = 0..n |> map(|i| [i, i + 1]) |> dict
seq(d) |> fold(0, |a, pair| a + pair[1])
""",
        triangular,
    ),
    Workload(
        "stored-size",
        100,
        """
let entries = set(0..n)
0..n |> fold(0, |a, _| a + size(entries))
""",
        lambda n: n * n,
    ),
    Workload(
        "text-walk",
        500,
        """
let s = "ab" * n
s |> count(_ == "b")
""",
        identity,
    ),
    Workload(
        "text-window",
        300,
        """
let s = "abcd" * n
0..n |> count(|i| s[4*i..4*i+4] == "abcd")
""",
        identity,
    ),
    Workload(
        "grapheme-window",
        300,
        """
let s = "e\u0301" * n
0..n |> count(|i| s[i..i+1] == "e\u0301")
""",
        identity,
    ),
    Workload(
        "lazy-prefix",
        500,
        """
1.. |> filter(|i| i % 2 == 0) |> flat_map(|i| [i, i]) |> limit(2*n) |> sum
""",
        lambda n: 2 * doubled_sum(n),
    ),
    Workload(
        "zip-shortest",
        500,
        """
zip(1.., 0..n) |> fold(0, |a, pair| a + pair[0])
""",
        triangular,
    ),
    Workload(
        "big-integers",
        1000,
        """
let big = 18446744073709551616
1..=n |> fold(big, |a, i| a + i)
""",
        lambda n: 2**64 + triangular(n),
    ),
]
