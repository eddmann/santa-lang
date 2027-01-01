#!/usr/bin/env python3
"""Assemble the fixed WAT runtime. No compiler input or user program is read."""

import argparse
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2] / "shared/wasm"))
import assemble


def template(*, source_library=False):
    backend = [HERE / "compiled.wat", HERE / "data.wat"]
    wat = assemble.assemble(backend, ";;PROGRAM;;", optimized=not source_library)
    if re.search(r"\(func \$(eval\w*|body|parse|emit|compile)\b", wat):
        raise ValueError("The runtime includes an evaluator or compiler")
    return wat


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-library", action="store_true",
                        help="disable all standard-library accelerators by default")
    args = parser.parse_args()
    sys.stdout.write(template(source_library=args.source_library))
