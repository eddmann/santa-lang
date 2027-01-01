"""Regenerate Santa's compact Unicode 15.1 tables from an unpacked UCD."""
from collections import defaultdict
from pathlib import Path
import sys

root = Path(sys.argv[1])
props = defaultdict(list)
lower, upper = {}, {}


def records(file):
    for line in (root / file).read_text(encoding="utf-8").splitlines():
        line = line.partition("#")[0].strip()
        if line:
            yield [field.strip() for field in line.split(";")]


for file, selected in (
    ("auxiliary/GraphemeBreakProperty.txt", None),
    ("DerivedCoreProperties.txt", ["InCB", "Cased", "Case_Ignorable", "Alphabetic"]),
    ("emoji/emoji-data.txt", ["Extended_Pictographic"]),
    ("PropList.txt", ["White_Space", "Join_Control"]),
):
    for span, prop, *extra in records(file):
        if selected is not None and prop not in selected:
            continue
        codes = [int(x, 16) for x in span.split("..")]
        props["_".join([prop] + extra)].append((codes[0], codes[-1]))

for row in records("UnicodeData.txt"):
    n, category = int(row[0], 16), row[2]
    if category in ("Mn", "Mc", "Me", "Pc", "Nd"):
        props[category].append((n, n))
    for table, code in [(upper, row[12]), (lower, row[13])]:
        if code:
            table[n] = [int(code, 16)]

for code, lo, _, up, condition, *_ in records("SpecialCasing.txt"):
    if not condition:
        for table, target in [(upper, up), (lower, lo)]:
            table[int(code, 16)] = [int(x, 16) for x in target.split()]

print(";; Derived from Unicode 15.1.0. See UNICODE-LICENSE.txt and tools/unicode.py.")
print("(")
for key, pairs in sorted(props.items()):
    ends = []
    for start, last in sorted(pairs):
        if ends and start == ends[-1]:
            ends[-1] = last + 1
        else:
            ends += [start, last + 1]
    print(f"({key} . #({' '.join(map(str, ends))}))")
print(")")
for table in [lower, upper]:
    print("#hasheqv(")
    for n, values in sorted(table.items()):
        print(f"({n} . ({' '.join(map(str, values))}))")
    print(")")
