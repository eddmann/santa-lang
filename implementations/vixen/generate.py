"""Embed the distributed source and generate diagnostic metadata."""
import sys
from pathlib import Path

root = Path(sys.argv[1])
standard = (root / "standard.santa").read_text(encoding="utf8")
assert ')santa"' not in standard
print('static constexpr char standard[] = R"santa(' + standard + ')santa";')
print("struct Contract { const char* name; const char* types[4]; };")
print("static constexpr Contract contracts[] = {")
for row in (root / "arguments.txt").read_text(encoding="utf8").splitlines():
    name, *args = row.split()
    print('{"' + name + '", {' + ','.join(f'"{t}"' for t in args) + '}},')
print('{"puts", {"..Value"}}, {"read", {"String"}}};')
