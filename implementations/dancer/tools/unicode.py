"""Generate the checked-in UCD 15.1.0 tables. Run from repository root."""
from pathlib import Path
from urllib.request import urlopen
import struct

root = Path("unicode")
cache = root / "cache"
cache.mkdir(exist_ok=True)

def rows(name):
    file = cache / Path(name).name
    if not file.exists():
        file.write_bytes(urlopen(f"https://www.unicode.org/Public/15.1.0/ucd/{name}").read())
    for line in file.read_text().splitlines():
        fields = line.partition("#")[0].strip()
        if fields:
            yield [s.strip() for s in fields.split(";")]

props = [0] * 0x110000
maps = {}
for row in rows("UnicodeData.txt"):
    cp = int(row[0],16)
    if row[2] == "Nd":
        props[cp] |= 128 | 256
    elif row[2].startswith("M") or row[2]=="Pc":
        props[cp] |= 256
    if row[12] or row[13]:
        maps[cp] = [row[12], row[13]]

for cp, low, _, up, cond, *_ in rows("SpecialCasing.txt"):
    if not cond:
        maps[int(cp,16)] = [up,low]

for f,flags in [
    ("auxiliary/GraphemeBreakProperty.txt", {name:i+1 for i,name in enumerate(
        "CR LF Control Extend ZWJ Regional_Indicator Prepend SpacingMark L V T LV LVT".split())}),
    ("DerivedCoreProperties.txt", {"Alphabetic":256, "Cased":1024, "Case_Ignorable":2048, "InCB;Consonant":32, "InCB;Linker":64,"InCB;Extend":96}),
    ("PropList.txt", {"Join_Control":256,"White_Space":512}),
    ("emoji/emoji-data.txt", {"Extended_Pictographic":16})
]:
    for interval, *names in rows(f):
        bit=flags.get(";".join(names))
        if bit:
            endpoints = [int(x,16) for x in interval.split("..")]
            for cp in range(endpoints[0],endpoints[-1]+1):
                props[cp] |= bit

with (root/"properties.bin").open("wb") as out:
    for cp,v in enumerate(props):
        if not cp or v != props[cp-1]:
            out.write(struct.pack("<IH",cp,v))
with (root/"case.bin").open("wb") as out:
    for cp, mapping in sorted(maps.items()):
        out.write(struct.pack("<I",cp))
        for chars in mapping:
            scalars = [int(x,16) for x in chars.split()] or [cp]
            out.write(struct.pack("<III",*(scalars+[0]*(3-len(scalars)))))
