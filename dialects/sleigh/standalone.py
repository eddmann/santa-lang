"""Emit a self-contained Sleigh script interpreter as a single Santa file."""
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "shared/santa"))
import santa_bundle as bundle


def standalone():
    # Keep the library as source. The bundled interpreter reads and evaluates
    # it before the program, with no dependency on a checkout at runtime.
    standard = bundle.quote((HERE / "stdlib/standard.sleigh").read_text(encoding="utf8"))
    return """// Sleigh in Sleigh. Read one self-contained expression or script on stdin.
// The generated interpreter and source library are embedded below.
// Run with a Santa 2.0 CLI on Linux. The result is the final value.
// No module fetcher or Runner services are installed.
""" + bundle.package(HERE / "src/sleighapi.santa") + """
let #{boot, set_diagnostics} = interpreter_sleighapi
set_diagnostics(|kind, message, line, column| puts([kind, message, line, column]))
let #{interpret} = boot(""" + standard + """)
interpret(#{}, read("/dev/stdin"))
"""


if __name__ == "__main__":
    sys.stdout.buffer.write(standalone().encode("utf8"))
