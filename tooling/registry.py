"""The command-line engine groups share one ordered desktop registry."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ENGINES = json.loads((ROOT / "implementations/engines.json").read_text())
STANDARD = [name for name, entry in ENGINES.items() if not entry.get("preview")]
SELECTORS = [*ENGINES, "standard", "all"]


def select(name):
    if name == "standard":
        return list(STANDARD)
    if name == "all":
        return list(ENGINES)
    if name not in ENGINES:
        raise ValueError(f"Unknown desktop implementation {name}")
    return [name]
