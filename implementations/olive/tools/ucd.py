"""Build the bundled UCD table. Requires the unmodified Unicode 15.1.0 UCD.zip."""
import hashlib
import json
from pathlib import Path
import sys
import zipfile
import zlib

archive = Path(sys.argv[1])
digest = "cb1c663d053926500cd501229736045752713a066bd75802098598b7a7056177"
if hashlib.sha256(archive.read_bytes()).hexdigest() != digest:
    raise SystemExit("Expected https://www.unicode.org/Public/zipped/15.1.0/UCD.zip")
ucd = zipfile.ZipFile(archive)
gcb = "Other CR LF Control Extend ZWJ Regional_Indicator Prepend SpacingMark L V T LV LVT".split()
units = bytearray(0x110000)
flags = bytearray(0x110000)
upper, lower = {}, {}


def records(filename):
    for row in ucd.read(filename + ".txt").decode().splitlines():
        raw = row.split("#", 1)[0].strip()
        if raw:
            yield [field.strip() for field in raw.split(";")]


def points(span):
    p = [int(n, 16) for n in span.split("..")]
    return range(p[0], p[-1] + 1)


for span, name in records("auxiliary/GraphemeBreakProperty"):
    for code in points(span):
        units[code] = gcb.index(name)
for span, name in records("emoji/emoji-data"):
    if name == "Extended_Pictographic":
        for code in points(span):
            units[code] |= 0x40
for span, name, *extra in records("DerivedCoreProperties"):
    for code in points(span):
        if name == "InCB":
            units[code] |= {"Consonant": 16, "Extend": 32, "Linker": 48}[extra[0]]
        flags[code] |= {"Alphabetic": 1, "Cased": 8, "Case_Ignorable": 16}.get(name, 0)
for span, name in records("PropList"):
    for code in points(span):
        flags[code] |= {"White_Space": 2, "Join_Control": 1}.get(name, 0)
for span, cat in records("extracted/DerivedGeneralCategory"):
    if cat.startswith("M") or cat in ("Nd", "Pc"):
        for code in points(span):
            flags[code] |= 5 if cat == "Nd" else 1


def mapping(table, code, dest):
    if dest:
        table[chr(int(code, 16))] = "".join(chr(int(c, 16)) for c in dest.split())


for row in records("UnicodeData"):
    mapping(upper, row[0], row[12])
    mapping(lower, row[0], row[13])
for row in records("SpecialCasing"):
    if not row[4]:  # Final_Sigma is handled by santa_unicode:lower/1.
        mapping(upper, row[0], row[3])
        mapping(lower, row[0], row[1])
cases = json.dumps([upper, lower], ensure_ascii=False, sort_keys=True).encode()
Path("priv/ucd.dat").write_bytes(zlib.compress(units + flags + cases, 9))
