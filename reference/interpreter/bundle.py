"""Package Interpreting Santa or the generated Sleigh modules in a single Santa file.

The shared linker resolves guest imports separately at run time.
An isolated block per file retains private bindings and exported cell identity.
"""
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SHARED = ROOT / "shared/santa"
sys.path.insert(0, str(SHARED))
import santa_bundle
from santa_bundle import quote


def package(entry="interpreter"):
    if entry.startswith("sleigh"):
        directory = ROOT / "dialects/sleigh/src"
    elif entry == "parser":
        directory = SHARED / "frontend"
    elif entry == "runner":
        directory = SHARED
    else:
        directory = HERE
    return santa_bundle.package(directory / (entry + ".santa"))


def interpreter():
    return package() + """
let #{
  interpret_core, interpret_with, interpret_source, bootstrap, runner_api,
  parse, parse_as, tokenize, use_files, use_preparation, set_diagnostics, set_trace, native,
} = interpreter_interpreter
let interpret = interpret_core
"""


def runner():
    return package("runner") + """
let #{run_sections, runner_json, report_sections} = interpreter_runner
"""


if __name__ == "__main__":
    print(interpreter())
