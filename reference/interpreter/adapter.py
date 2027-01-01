#!/usr/bin/env python3
"""Run the Santa-in-Santa Core entry point via an existing Santa CLI on Linux."""
import argparse
import json
import os
from pathlib import Path
import sys

import bundle
from santa_host import evidence, execute

HERE = Path(__file__).resolve().parent


def driver(interpreter, standard=None, action=None):
    action = action or 'interpret_core(program)'
    if standard is not None:
        # This is a trusted local library path. Pass all guest text as data.
        action = f'interpret_source(read({bundle.quote(str(standard))}), program)'
    return interpreter + """
set_diagnostics(|kind, detail, line, column| puts([kind, detail, line, column]))
let program = read("/dev/stdin")
""" + action


def prepared(host, interpreter, standard):
    """Parse a trusted standard.santa once, initialize all cells per invocation."""
    parser = interpreter + '\nparse(read("/dev/stdin"))'
    doc = execute(host, parser, standard.read_bytes(), timeout=60)
    if doc["type"] != "script":
        raise ValueError(doc)
    # Display of the operator-free data tree is also Santa literal syntax.
    # This only embeds the trusted library AST. User input remains data.
    code = interpreter + """
let prepared_core = |program| {
  let definitions = """ + doc["value"] + """
  bootstrap(definitions, program)
}
"""
    return driver(code, action="prepared_core(program)")


def runner_driver(interpreter, testing=False, slow=False):
    sources = interpreter + "\n" + bundle.runner()
    action = ("runner_json(run_sections(runner_api,program,"
              f"{str(testing).lower()},{str(slow).lower()}))")
    return driver(sources, action=action)


def runner_result(doc):
    if doc["type"] == "error":
        return doc, 2
    # The inner transport uses Santa Display, which emits unnamed C0
    # characters literally. Convert it back to data before strict JSON output.
    record = json.loads(json.loads(doc["value"], strict=False), strict=False)
    return record, 3 if record.get("success") is False else 0


def traced(script):
    return script.replace("\nset_diagnostics(", '\ninterpreter_diagnostics["set_frames"](puts)\nset_diagnostics(', 1)


def with_files(script, entry, files=None):
    # Native hosts can read local source. A test fixture supplies a closed
    # dictionary instead, so an absent fixture never falls through to disk.
    reader = "read"
    if files is not None:
        items = ", ".join(f"{bundle.quote(name)}: {bundle.quote(content)}" for name, content in files.items())
        reader = "|path| (#{" + items + "})[path]"
    setup = f"use_files({bundle.quote(str(entry))}, {reader})"
    if files is None:
        setup += '\ninterpreter_diagnostics["set_files"](puts)'
    return script.replace("\nlet program = read(", "\n" + setup + "\nlet program = read(", 1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("-o", required=True, choices=["json"])
    parser.add_argument("--trace", action=argparse.BooleanOptionalAction, default=True,
                        help="track guest locations and frames (default on)")
    parser.add_argument("--runner", action="store_true")
    parser.add_argument("-t", action="store_true")
    parser.add_argument("-s", action="store_true")
    parser.add_argument("file", type=Path)
    args = parser.parse_args()
    library = os.environ.get("SANTA_CONFORMANCE_LIBRARY")
    if not args.runner and (args.t or args.s):
        parser.error("test flags require --runner")
    interpreter = bundle.interpreter()
    host = os.getenv("SANTA", "santa")
    if args.runner:
        script = runner_driver(interpreter, args.t, args.s)
    elif library and args.trace:
        # Parse the library without guest coordinates, just as in verify.py.
        script = prepared(host, interpreter, Path(library))
    else:
        script = driver(interpreter, library)
    script = with_files(script, os.path.abspath(args.file))
    if args.trace:
        script = traced(script)
    try:
        program = args.file.read_bytes()
    except OSError as error:
        print(error, file=sys.stderr)
        return 1
    doc = execute(host, script, program, files=True)
    status = 2 if doc["type"] == "error" else 0
    if args.runner:
        doc, status = runner_result(doc)
    print(json.dumps(doc, ensure_ascii=False))
    return status


if __name__ == "__main__":
    sys.exit(main())
