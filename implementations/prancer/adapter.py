#!/usr/bin/env python3
"""Run the Santa-in-Santa Core entry point via an existing Santa CLI on Linux."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

import bundle

HERE = Path(__file__).resolve().parent


def evidence(host):
    """Identify the executable and shared inputs without recording local paths."""
    root = HERE.parents[1]
    location = Path(shutil.which(host) or host)
    revision = None
    if shutil.which("git"):
        head = subprocess.run(["git", "rev-parse", "--verify", "HEAD"], cwd=root,
                              capture_output=True, text=True)
        if head.returncode == 0:
            revision = head.stdout.strip()
            if subprocess.run(["git", "diff", "--quiet", "HEAD", "--"], cwd=root).returncode:
                revision += "-dirty"
    return dict(revision=revision,
                host_sha256=hashlib.sha256(location.read_bytes()).hexdigest(),
                library_sha256=hashlib.sha256((root / "stdlib/standard.santa").read_bytes()).hexdigest(),
                interpreter_sha256=hashlib.sha256(bundle.interpreter().encode()).hexdigest())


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


def place(line, column, path="", entry=""):
    """Outside the entry, name the file relative to the entry's directory."""
    point = dict(line=line, column=column)
    if path and path != entry:
        point["file"] = os.path.relpath(path, os.path.dirname(entry) or ".")
    return point


def failure(code, message, location, stack=()):
    return dict(type="error", code=code, message=message, location=location, stack=list(stack))


def invalid_utf8(program, path="", entry=""):
    """Count scalar columns before the first bad byte, ignoring the initial BOM."""
    try:
        program.decode("utf-8")
    except UnicodeDecodeError as error:
        text = program[:error.start].decode().removeprefix("\ufeff")
        lines = text.replace("\r\n", "\n").replace("\r", "\n").split("\n")
        message = "The program is not valid UTF-8."
        return failure("Syntax", message, place(len(lines), len(lines[-1])+1, path, entry))


def module_error(file, entry):
    # Only an attempted read can distinguish invalid UTF-8 from a missing file.
    # The linker already resolved its path relative to the importing module.
    path = Path(file)
    try:
        if path.is_file():
            return invalid_utf8(path.read_bytes(), file, entry)
    except (OSError, ValueError):
        pass


def guest_error(host, messages, files=False):
    # Each trace event is constant size, even for a recursive guest. Track
    # the caller at entry so no host evaluator frames appear in diagnostics.
    callers = []
    pulls = []
    name, line, col, path = "<top-level>", 1, 1, ""
    code, message = host["code"], host["message"]
    static = False
    entry = None
    failed_read = None
    # The frames that a break has left. They matter only if nothing catches it.
    broken = None
    for event in messages:
        if event[0] in {"site", "enter", "leave"}:
            broken = None
        match event:
            case ["failed_read", file]:
                failed_read = file
            case ["file", file]:
                # The linker announces the entry before any dependency.
                path = file
                entry = file if entry is None else entry
            case ["site", row, column, file]:
                line, col, path = row, column, file
            case ["pull", origin]:
                pulls.append((len(callers), origin))
            case ["pulled"]:
                pulls.pop()
            case ["enter", title]:
                callers.append((name, line, col, path))
                name = title
            case ["leave"]:
                name, line, col, path = callers.pop()
            case ["break"]:
                broken = broken or (name, path, callers[:])
                name, line, col, path = callers.pop()
            case [kind, detail, row, column]:
                code, message, line, col = kind, detail, row, column
                static = kind in {"Syntax", "Section", "Import", "Numeric"}
    # A host contract can fail while forcing an earlier library constructor.
    # Inside a guest callback preserve its own site and the consumer frame.
    if pulls and pulls[-1][0] == len(callers):
        line, col, path = pulls[-1][1]
    if broken and code == "Control":
        name, path, callers = broken
    if files and failed_read is not None and code == "Import":
        if error := module_error(failed_read, entry or ""):
            return error
    where = place(line, col, path, entry)
    frames = [] if static else [(name, line, col, path), *reversed(callers)]
    return failure(code, message, where, [dict(function=title, **place(row, column, file, entry))
                                          for title, row, column, file in frames])


def result(output, status, files=False, emit=None):
    # The host's JSONL stream preserves the interpreter's last diagnostic
    # even on a terminal error. Guests have no console binding in Core.
    state = {}
    messages = []
    for line in output.splitlines():
        doc = json.loads(line)
        if isinstance(doc, dict):
            state = doc
        else:
            for op in doc:
                if op["path"] == "/console/-":
                    event = json.loads(op["value"]["message"], strict=False)
                    if emit and event[0] == "guest":
                        emit(event[1])
                    else:
                        messages.append(event)
                elif op["path"].count("/") == 1:
                    state[op["path"][1:]] = op["value"]
    if status == 0 and state.get("status") == "complete":
        state["console"] = []
        return state
    if status != 2 or "error" not in state:
        raise RuntimeError(f"host exited {status} without a language result")
    return guest_error(state["error"], messages, files)


def execute(host, script, program, timeout=None, *, files=False):
    env = os.environ.copy()
    env.pop("SANTA_CONFORMANCE_LIBRARY", None)
    env.pop("SANTA_CLI_SESSION_TOKEN", None)
    if error := invalid_utf8(program):
        return error
    child = subprocess.run([host, "-o", "jsonl", "-e", script], input=program, env=env,
                           stdout=subprocess.PIPE, timeout=timeout)
    return result(child.stdout, child.returncode, files)


def traced(script):
    return script.replace("\nset_diagnostics(", '\nprancer_diagnostics["set_frames"](puts)\nset_diagnostics(', 1)


def with_files(script, entry, files=None):
    # Native hosts can read local source. A test fixture supplies a closed
    # dictionary instead, so an absent fixture never falls through to disk.
    reader = "read"
    if files is not None:
        items = ", ".join(f"{bundle.quote(name)}: {bundle.quote(content)}" for name, content in files.items())
        reader = "|path| (#{" + items + "})[path]"
    setup = f"use_files({bundle.quote(str(entry))}, {reader})"
    if files is None:
        setup += '\nprancer_diagnostics["set_files"](puts)'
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
