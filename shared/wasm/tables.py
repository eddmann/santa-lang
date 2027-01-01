"""Pack pinned Unicode properties and full case mappings into Wasm data."""

import json
from pathlib import Path
import struct


def pack(base):
    db = json.loads(Path(__file__).with_name("ucd.json").read_text())
    props = [0] * 0x110000
    flags = dict(
        CR=1,
        LF=2,
        Control=3,
        Extend=4,
        ZWJ=5,
        SpacingMark=6,
        Prepend=7,
        L=8,
        V=9,
        T=10,
        Regional_Indicator=11,
        InCBConsonant=16,
        InCBExtend=32,
        InCBLinker=48,
        Extended_Pictographic=64,
        Cased=128,
        Case_Ignorable=256,
        Word=512,
        Digit=1024,
        White_Space=2048,
    )
    for name, flag in flags.items():
        cp = 0
        rows = iter(db[name])
        for delta in rows:
            cp += delta
            end = cp + next(rows) + 1
            for i in range(cp, end):
                props[i] |= flag
            cp = end
    for c in range(0xAC00, 0xD7A4):
        props[c] |= 12 if (c - 0xAC00) % 28 == 0 else 13

    # Deduplicate blocks of 256 code points. Each lookup then needs two loads.
    pages = {}
    data = bytearray()
    for start in range(0, len(props), 256):
        block = struct.pack("<256H", *props[start : start + 256])
        data.extend(struct.pack("<H", pages.setdefault(block, len(pages))))
    addresses = {"property_pages": base, "property_values": base + len(data)}
    for block in pages:
        data.extend(block)
    for name in ("upper", "lower"):
        rows = iter(db[name])
        cp = 0
        addresses[name + "_base"] = base + len(data)
        for delta in rows:
            cp += delta
            target = next(rows)
            values = target if isinstance(target, list) else [cp + target]
            assert 0 < len(values) <= 3
            data.extend(struct.pack("<4I", cp, *values, *([0] * (3 - len(values)))))
        addresses[name + "_count"] = (
            base + len(data) - addresses[name + "_base"]
        ) // 16
    constants = "\n".join(
        f"(global ${key} i32 (i32.const {v}))" for key, v in addresses.items()
    )
    return data, constants
