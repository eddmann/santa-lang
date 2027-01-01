"""Regenerate the portable Unicode tables from the Unicode 15.1 UCD.

Download these files from https://www.unicode.org/Public/15.1.0/ucd/ into
a local folder (flat, with the basenames below), then pass its name as argv[1].
GraphemeBreakProperty is under auxiliary/ and emoji-data is under emoji/.
"""

from pathlib import Path
import hashlib
import json
import sys
from collections import defaultdict

HASHES = {
    "DerivedCoreProperties": "f55d0db69123431a7317868725b1fcbf1eab6b265d756d1bd7f0f6d9f9ee108b",
    "GraphemeBreakProperty": "a7e52eee647e52dc210b8719b4d7037276f4b353810293d69377fc46374cec3f",
    "PropList": "05672956317b6296bc2ec3d6cef1f6452b57ff4f2efc6dc55b0a19277d5fcfd1",
    "SpecialCasing": "55a477efd933a52cd27e6a9bf70265bb2d8814af31aab07767abc8eb421f27ef",
    "UnicodeData": "2fc713e6a31a87c4850a37fe2caffa4218180fadb5de86b43a143ddb4581fb86",
    "emoji-data": "d7aef489c8fe4c14f09ea5695200277c6b93ac82ac60845cdd2161b0d6835cc1",
}


def rows(name):
    data = (Path(sys.argv[1]) / (name + ".txt")).read_bytes()
    if hashlib.sha256(data).hexdigest() != HASHES[name]:
        raise ValueError("unexpected UCD file: " + name)
    for line in data.decode().splitlines():
        s = line.split("#")[0].strip()
        if s:
            yield [v.strip() for v in s.split(";")]


def ranges(points):
    """Delta-code starts and inclusive widths of nonoverlapping intervals."""
    first = prev = None
    base = 0
    for cp in sorted(points):
        if first is not None and cp != prev+1:
            yield first-base
            yield prev-first
            base = prev+1
            first = None
        if first is None:
            first = cp
        prev = cp
    if first is not None:
        yield first-base
        yield prev-first


def mapping(table):
    """Delta-code keys and single-character mapping offsets."""
    previous = 0
    for k, seq in sorted(table.items()):
        if seq != [k]:
            yield k-previous
            yield seq[0]-k if len(seq)==1 else seq
            previous=k


properties = defaultdict(set)
for source in ["GraphemeBreakProperty", "DerivedCoreProperties", "emoji-data", "PropList"]:
    for bounds, name, *rest in rows(source):
        a, b = [int(v, 16) for v in (bounds.split("..")[0], bounds.split("..")[-1])]
        if name == "InCB":
            name += rest[0]
        elif name in ("LV", "LVT"):
            continue  # Hangul composition is arithmetic.
        elif source != "GraphemeBreakProperty" and name not in (
            "Cased", "Case_Ignorable", "Extended_Pictographic", "Alphabetic", "Join_Control", "White_Space"
        ):
            continue
        properties[name].update(range(a, b+1))

upper, lower = {}, {}
for row in rows("UnicodeData"):
    cp = int(row[0], 16)
    if row[2] == "Nd":
        properties["Digit"].add(cp)
    if row[2] in ("Nd", "Pc") or row[2].startswith("M"):
        properties["Word"].add(cp)
    for table, key in [(upper, 12), (lower, 13)]:
        if row[key]:
            table[cp] = [int(row[key], 16)]
for row in rows("SpecialCasing"):
    if not row[4]:
        for table, key in [(upper, 3), (lower, 1)]:
            table[int(row[0], 16)] = [int(v, 16) for v in row[key].split()]
for name in ("Alphabetic", "Join_Control"):
    properties["Word"].update(properties.pop(name))

tables = {name:list(ranges(cps)) for name,cps in properties.items()}
tables.update(upper=list(mapping(upper)), lower=list(mapping(lower)))
output = Path(__file__).resolve().with_name("ucd.json")
output.write_text(json.dumps(tables, separators=(",", ":"), sort_keys=True) + "\n")
