"""Embed a tree of trusted Santa source modules in one script.

Resolve imports relative to their containing file, as the language does.
Guest programs are passed as data and never processed by this packager.
"""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2]
# Implementation modules use plain, relative import literals. Skip strings
# and comments so text such as a guest's import example is left untouched.
EDGE = re.compile(r'//[^\r\n]*|"(?:[^"\\]|\\.)*"|\bimport\s+"(?P<path>\.{1,2}/[a-zA-Z0-9_./-]+\.santa)"', re.S)


def quote(text):
    """Quote Santa data. Unnamed control scalars have no JSON-style escape."""
    escaped = text.replace("\\", "\\\\").replace('"', '\\"')
    return '"' + escaped.replace("\r", "\\r").replace("\n", "\\n") + '"'


def package(entry, *, prefix="interpreter_"):
    """Each module gets one private block, preserving shared cell identity."""
    modules = {}
    visiting = set()
    aliases = {}

    def visit(path):
        path = path.resolve()
        if not path.is_relative_to(ROOT):
            raise ValueError(f"module outside repository: {path}")
        if path in visiting:
            raise ValueError(f"cycle at {path}")
        # Keep the identifiers used by the existing single-file adapters.
        alias = prefix + path.stem
        if aliases.setdefault(alias, path) != path:
            raise ValueError(f"duplicate module name: {path.stem}")
        if path not in modules:
            visiting.add(path)

            def dependency(match):
                if match["path"] is None:
                    return match[0]
                return visit(path.parent / match["path"])

            code = EDGE.sub(dependency, path.read_text())
            modules[path] = f"let {alias} = {{\n{code}}}\n"
            visiting.remove(path)
        return alias

    visit(entry)
    return "\n".join(modules.values())
