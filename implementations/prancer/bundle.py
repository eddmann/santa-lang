"""Make a portable, single-file edition of the Prancer modules for embedding.

Only packages Prancer itself. Guest imports are linked by modules.santa.
An isolated block per file retains private bindings and exported cell identity.
"""
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent
EDGE = re.compile(r'import "\./([a-z]+)\.santa"')


def quote(text):
    """Quote Santa data. Unnamed control scalars have no JSON-style escape."""
    escaped = text.replace("\\", "\\\\").replace('"', '\\"')
    return '"' + escaped.replace("\r", "\\r").replace("\n", "\\n") + '"'


def package(entry="interpreter"):
    modules = {}
    visiting = set()

    def visit(name):
        if name in visiting:
            raise ValueError(f"cycle at {name}")
        alias = "prancer_" + name
        if name not in modules:
            visiting.add(name)
            code = (HERE / (name + ".santa")).read_text()
            code = EDGE.sub(lambda match: visit(match[1]), code)
            modules[name] = f"let {alias} = {{\n{code}}}\n"
            visiting.remove(name)
        return alias

    visit(entry)
    return "\n".join(modules.values())


def interpreter():
    return package() + """
let #{
  interpret_core, interpret_with, interpret_source, bootstrap, runner_api,
  parse, parse_as, tokenize, use_files, use_preparation, set_diagnostics, set_trace, native,
} = prancer_interpreter
let interpret = interpret_core
"""


def runner():
    return package("runner") + """
let #{run_sections, runner_json, report_sections} = prancer_runner
"""


if __name__ == "__main__":
    print(interpreter())
