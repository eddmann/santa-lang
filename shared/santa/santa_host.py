"""Run a Santa driver and recover its guest diagnostics from the host JSONL stream."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def evidence(host, *, interpreter):
    """Identify the executable and shared inputs without recording local paths."""
    root = Path(__file__).resolve().parents[2]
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
                interpreter_sha256=hashlib.sha256(interpreter.encode()).hexdigest())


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
    # A bundled evaluator plus the prepared library can exceed Linux's
    # per-argument limit. Keep guest source on stdin in both paths.
    command = [host, "-o", "jsonl"]
    options = dict(input=program, env=env, stdout=subprocess.PIPE, timeout=timeout)
    data = script.encode()
    if len(data) >= 128 * 1024:
        with tempfile.NamedTemporaryFile(suffix=".santa") as driver_file:
            driver_file.write(data)
            driver_file.flush()
            child = subprocess.run([*command, driver_file.name], **options)
    else:
        child = subprocess.run([*command, "-e", script], **options)
    return result(child.stdout, child.returncode, files)
