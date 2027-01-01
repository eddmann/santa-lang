"""Regenerate Unicode_data. Run with the 15.1.0 UCD directory as sole argument."""
import sys
from pathlib import Path

root = Path(sys.argv[1])
props = [0] * 0x110000
gcb = "Other CR LF Control Extend ZWJ Regional_Indicator Prepend SpacingMark L V T LV LVT".split()
flags = {name: i for i, name in enumerate(gcb)}
flags.update(Extended_Pictographic=16, Alphabetic=32, Join_Control=32, White_Space=64,
             Cased=256, Case_Ignorable=512, Consonant=1024, Linker=2048)
for name in ("auxiliary/GraphemeBreakProperty", "emoji/emoji-data", "PropList", "DerivedCoreProperties"):
    path = root / (name + ".txt")
    if not path.exists():
        path = root / path.name
    for row in path.read_text(encoding="utf8").splitlines():
        parts = [p.strip() for p in row.partition("#")[0].split(";")]
        if not parts[0]:
            continue
        bit = ({"Consonant":1024,"Linker":2048,"Extend":4096}[parts[2]]
               if parts[1] == "InCB" else flags.get(parts[1], 0))
        if bit:
            bounds = [int(x,16) for x in parts[0].split("..")]
            for cp in range(bounds[0], bounds[-1]+1):
                props[cp] |= bit

upper,lower = {},{}
for row in (root / "UnicodeData.txt").read_text(encoding="utf8").splitlines():
    f = row.split(";")
    cp = int(f[0], 16)
    if f[2] in ("Mn","Mc","Me","Pc","Nd"):
        props[cp] |= 32
    if f[2] == "Nd":
        props[cp] |= 128
    if f[12]:
        upper[cp] = chr(int(f[12],16))
    if f[13]:
        lower[cp] = chr(int(f[13],16))

for row in (root / "SpecialCasing.txt").read_text(encoding="utf8").splitlines():
    f = [p.strip() for p in row.partition("#")[0].split(";")]
    if not f[0] or f[4]:
        continue
    for table, seq in [(lower,f[1]),(upper,f[3])]:
        table[int(f[0],16)] = "".join(chr(int(c,16)) for c in seq.split())

with open("unicode_data.ml","w",encoding="utf8") as out:
    def table(name, items):
        print("let", name, "= [|", file=out)
        for k, v in items:
            print(f"  0x{k:x}, {v};", file=out)
        print("|]",file=out)
    print("(* Generated from Unicode 15.1.0 by tools/unicode.py. See UNICODE-LICENSE.txt. *)",file=out)
    table("props", ((k,v) for k,v in enumerate(props) if not k or props[k-1]!=v))
    for name, data in [("upper", upper), ("lower",lower)]:
        table(name, ((k, '"'+v+'"') for k,v in sorted(data.items()) if chr(k)!=v))
