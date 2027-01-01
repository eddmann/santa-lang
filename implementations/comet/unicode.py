"""Regenerate unicode.dat with Python 3 and an unmodified Unicode 15.1 UCD.zip.

Source: https://www.unicode.org/Public/zipped/15.1.0/UCD.zip
License and attribution: UNICODE-LICENSE.txt
"""
import hashlib
import itertools
import sys
import zipfile
from pathlib import Path

path = Path(sys.argv[1])
if hashlib.sha256(path.read_bytes()).hexdigest() != "cb1c663d053926500cd501229736045752713a066bd75802098598b7a7056177":
    raise SystemExit("Expected Unicode 15.1.0 UCD.zip")
zip_data = zipfile.ZipFile(path)


def records(name):
    for line in zip_data.read(name + ".txt").decode().splitlines():
        body = line.partition("#")[0].strip()
        if body:
            yield [v.strip() for v in body.split(";")]


props = [0] * 0x110000
case = {}
gcb = "Other CR LF Control Extend ZWJ Regional_Indicator Prepend SpacingMark L V T LV LVT".split()
flags = {name: i for i, name in enumerate(gcb)}
flags.update({key: 1 << i for i, key in enumerate(
    ["Extended_Pictographic", "InCB_Consonant", "InCB_Linker", "InCB_Extend",
     "Alphabetic", "White_Space", "Decimal", "Cased", "Case_Ignorable"], 4)})
for filename in ("auxiliary/GraphemeBreakProperty", "DerivedCoreProperties", "emoji/emoji-data", "PropList"):
    for interval, key, *args in records(filename):
        if key == "InCB":
            key += "_" + args[0]
        if key in flags:
            bounds = interval.split("..")
            for c in range(int(bounds[0], 16), int(bounds[-1], 16) + 1):
                props[c] |= flags[key]
for row in records("UnicodeData"):
    c, category = int(row[0], 16), row[2]
    if category.startswith("M") or category in {"Nd", "Pc"} or c in {0x200C, 0x200D}:
        props[c] |= flags["Alphabetic"]
    if category == "Nd":
        props[c] |= flags["Decimal"]
    if row[12] or row[13]:
        case[c] = ([int(row[12], 16)] if row[12] else [c], [int(row[13], 16)] if row[13] else [c])
for code, lower, _, upper, condition, *_ in records("SpecialCasing"):
    if not condition:
        case[int(code, 16)] = tuple([int(v, 16) for v in field.split()] for field in (upper, lower))

with Path(__file__).with_name("unicode.dat").open("w", encoding="ascii") as out:
    i = 0
    for mask, group in itertools.groupby(props):
        j = i + sum(1 for _ in group)
        if mask:
            print(i, j, mask, file=out)
        i = j
    print("-1", file=out)
    for c, maps in sorted(case.items()):
        print(c, *(f"({' '.join(map(str, m))})" for m in maps), file=out)
