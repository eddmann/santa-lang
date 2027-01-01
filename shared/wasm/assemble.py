#!/usr/bin/env python3
"""Collect hand-written WAT fragments and intern their UTF-32 literals."""

import json
from pathlib import Path
import re
import struct
import subprocess
import sys


HERE = Path(__file__).resolve().parent
COMMON = [HERE / (name + ".wat") for name in (
    "io", "common", "strings", "numbers", "values", "unicode", "md5", "regex",
    "buffers", "functions", "fast", "bits", "fast-sequences", "services", "runner",
)]


def assemble(extra, tail, *, optimized=True):
    """Link shared declarations, backend definitions and a final entry fragment."""
    paths = [*COMMON, *extra]
    literals = HERE / "literals.wat"
    emit = tail
    mode = f"(global $optimized (mut i32) (i32.const {int(optimized)}))"
    strings = {}

    def intern(m):
        value = json.loads(m.group(1))
        index = strings.setdefault(value, len(strings))
        return f"(call $lit (i32.const {index}))"

    text = "\n".join(";; " + path.name + "\n" + path.read_text() for path in paths)
    body = re.sub(r'\(@s\s+("(?:[^"\\]|\\.)*")\s*\)', intern, text)
    emit = re.sub(r'\(@s\s+("(?:[^"\\]|\\.)*")\s*\)', intern, emit)
    base = 32
    offsets = bytearray()
    data = bytearray()
    for s in strings:
        offsets.extend(struct.pack("<I", base + len(strings) * 4 + len(data)))
        data.extend(struct.pack("<I", len(s)))
        data.extend(s.encode("utf-32-le"))
    end = base + len(offsets) + len(data)
    from tables import pack

    binary, constants = pack(end)
    data.extend(binary)
    end += len(binary)
    pool = "".join(f"\\{x:02x}" for x in offsets + data)
    storage = f'''{constants}
(memory (export "memory") {(end + 65535) // 65536 + 1})
(data (i32.const {base}) "{pool}")
(global $heap (export "heap") i32 (i32.const {end}))'''
    storage += "\n" + literals.read_text().replace("@base", str(base)).replace(
        "@count", str(len(strings))
    )
    return "(module\n" + body + "\n" + mode + "\n" + storage + "\n" + emit + "\n)\n"


if __name__ == "__main__":
    out = Path(sys.argv[1])
    script = out.with_suffix(".wat")
    # Dasher numbers call targets backwards from its final function.
    extra = list(map(Path, sys.argv[2:-1]))
    emitter = Path(sys.argv[-1])
    if emitter.name != "emit.wat":
        raise ValueError("emit.wat must be the final fragment")
    script.write_text(assemble(extra, emitter.read_text()))
    subprocess.run(["wasm-tools", "parse", str(script), "-o", str(out)], check=True)
    subprocess.run(["wasm-tools", "validate", str(out)], check=True)
