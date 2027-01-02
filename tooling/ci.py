"""Select Santa checks for a pull request. Deployment always uses the full plan."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
ENGINES = json.loads((ROOT / "implementations/engines.json").read_text())
SUITES = ("spec", "tinsel", "interpreter", "compiler", "lean", "website")


def quoted():
    """Engine files that Inside Santa excerpts. The site build fails if an excerpt moves."""
    return {
        path if path.startswith("shared/wasm/") else f"implementations/{guide.stem}/{path}"
        for guide in (ROOT / "website/src/inside").glob("*.md")
        for path in re.findall(r"^@source ([^|\n]+)\|", guide.read_text(), re.MULTILINE)
    }


QUOTED = quoted()
QUOTED_ENGINES = {path.split("/")[1] for path in QUOTED if path.startswith("implementations/")}
# Exercises and captures that every engine has to reproduce.
RECORDED = {"website/capture.py", "website/check_labs.py", *(
    "website/src/inside/" + name for name in ("captures.json", "exercises.json", "labs.json"))}


CAPTURE_TOOLS = {
    "website/src/inside/show_tree.ml": "cupid",
    "website/src/inside/show_forms.rkt": "blitzen",
    "website/src/inside/show_forms.lisp": "comet",
    "website/src/inside/show_code.cpp": "vixen",
}


def plan(paths=None):
    """None means full verification. Combine requirements across all changed files."""
    suites = set()
    verify = set()
    captures = set()
    firmware = paths is None
    examples = dispatch = sleigh = False
    if paths is None:
        suites.update(SUITES)
        verify.update(ENGINES)

    for path in paths or ():
        area, _, rest = path.partition("/")
        engine = rest.partition("/")[0]
        if area == "website" or path in (
            "reference/interpreter/ARCHITECTURE.md",
            "implementations/dancer/tests/web.mjs",
            "tooling/tinsel/tests/parity.mjs",
        ):
            suites.add("website")
            examples = examples or path in RECORDED
            if path in CAPTURE_TOOLS:
                captures.add(CAPTURE_TOOLS[path])
        elif area in ("benchmarks", "conformance", "tooling") and rest.startswith("test_") and rest.endswith(".py"):
            suites.add("spec")
        elif path in ("language/writing.md", "language/formatting.md"):
            suites.update(("spec", "tinsel", "website"))
        elif path == "language/philosophy.md":
            suites.add("website")
        elif path.startswith("benchmarks/"):
            suites.update(("spec", "website"))
            if path == "benchmarks/site_results.py":
                verify.update(ENGINES)
        elif path in ("language/specification.md", "language/decisions.md"):
            return plan()
        elif path in ("README.md", "conformance/README.md", "conformance/host-coverage.md",
                      "reference/README.md", "reference/lean/README.md"):
            # conformance/test_spec.py checks published inventory counts.
            suites.add("spec")
            if not (ROOT / path).is_file():
                suites.add("website")
        elif path.endswith(".md") or path in (".gitignore", "LICENSE"):
            # Published guides link here. The site build rejects a missing target.
            if not (ROOT / path).is_file():
                suites.add("website")
        elif path.startswith("shared/wasm/"):
            suites.update(("compiler", "website"))
            verify.add("dasher")
        elif path.startswith("reference/compiler/"):
            suites.update(("compiler", "website"))
        elif path.startswith("shared/santa/"):
            # Both hosted readers, the portable compiler and Lean use these modules.
            suites.update(("interpreter", "compiler", "lean", "website"))
            sleigh = True
        elif path.startswith("dialects/sleigh/"):
            # The playground and articles embed the seed, compiler and puzzle examples.
            suites.update(("interpreter", "website"))
            sleigh = True
        elif path == "santa":
            suites.add("interpreter")
            sleigh = True
        elif path.startswith("tooling/tinsel/"):
            suites.update(("tinsel", "interpreter", "website"))
            dispatch = True
        elif path.startswith("examples/"):
            suites.update(("tinsel", "website"))
            examples = True
            if path.startswith(("examples/fundamentals/", "examples/algorithms/")):
                suites.add("interpreter")
        elif path.startswith("reference/lean/"):
            suites.update(("lean", "website"))
        elif path.startswith("reference/interpreter/"):
            # The website embeds the interpreter. Lean imports the shared parser directly.
            suites.update(("interpreter", "website"))
        elif path.startswith("implementations/vixen/firmware/"):
            firmware = True
            if path in QUOTED:
                suites.add("website")
        elif area == "implementations" and engine in ENGINES:
            verify.add(engine)
            if rest.startswith(f"{engine}/tests/") and path not in QUOTED:
                continue
            # The serial host shares the VM and generated library with the
            # desktop. Its CMake build has no desktop CLI or curl dependency.
            if engine == "vixen" and rest not in ("vixen/cli.cpp", "vixen/Makefile"):
                firmware = True
            if engine in QUOTED_ENGINES or engine == "dasher":
                suites.add("website")
            if engine == "dasher":
                suites.add("compiler")
            if engine == "dancer":
                suites.update(("interpreter", "compiler", "lean", "website"))
            if engine in ("cupid", "rudolph"):
                suites.add("tinsel")  # independent formatter tree comparisons
        else:
            # Shared language, library, fixtures, build/CI files and unknown inputs.
            return plan()

    matrix = [
        dict(engine=name, verify=name in verify, examples=examples or name in verify or name in captures,
             dispatch=dispatch or name in verify, sleigh=sleigh or name in verify,
             capture=examples or name in verify or name in captures)
        for name in ENGINES if examples or dispatch or sleigh or name in verify or name in captures
    ]
    evidence = verify == set(ENGINES)
    return {
        **{name: name in suites for name in SUITES},
        "engines": matrix,
        "evidence": evidence,
        "firmware": firmware,
        "full": firmware and evidence and suites == set(SUITES),
    }


def select(event, payload):
    if event != "pull_request":
        return plan()
    pr = payload["pull_request"]
    # Use the complete PR diff, including both sides of renames and deleted paths.
    # A missing merge base must never silently skip verification.
    try:
        paths = subprocess.check_output(
            ["git", "diff", "--no-renames", "--name-only", "-z",
             pr["base"]["sha"] + "..." + pr["head"]["sha"], "--"], cwd=ROOT
        )
    except subprocess.CalledProcessError:
        print("Cannot compare revisions, running all checks", file=sys.stderr)
        return plan()
    return plan(os.fsdecode(path) for path in paths.split(b"\0") if path)


if __name__ == "__main__":
    payload = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    result = select(os.environ["GITHUB_EVENT_NAME"], payload)
    print(json.dumps(result, indent=2))
    with open(os.environ["GITHUB_OUTPUT"], "a") as out:
        for name, value in result.items():
            print(f"{name}={json.dumps(value)}", file=out)
