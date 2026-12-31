"""Select Santa checks for a pull request. Deployment always uses the full plan."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
ENGINES = tuple(json.loads((ROOT / "implementations/engines.json").read_text()))
SUITES = ("spec", "tinsel", "prancer", "lean", "website")


def quoted():
    """Engine files that Inside Santa excerpts. The site build fails if an excerpt moves."""
    return {
        f"implementations/{guide.stem}/{path}"
        for guide in (ROOT / "website/src/inside").glob("*.md")
        for path in re.findall(r"^@source ([^|\n]+)\|", guide.read_text(), re.MULTILINE)
    }


QUOTED = quoted()
QUOTED_ENGINES = {path.split("/")[1] for path in QUOTED}
# Exercises and captures that every engine has to reproduce.
RECORDED = {"website/capture.py", "website/check_labs.py", *(
    "website/src/inside/" + name for name in ("captures.json", "exercises.json", "labs.json", "show_tree.ml"))}


def plan(paths=None):
    """None means full verification. Combine requirements across all changed files."""
    suites = set()
    verify = set()
    examples = dispatch = False
    if paths is None:
        suites.update(SUITES)
        verify.update(ENGINES)

    for path in paths or ():
        area, _, rest = path.partition("/")
        engine = rest.partition("/")[0]
        if area == "website" or path in (
            "implementations/prancer/ARCHITECTURE.md",
            "implementations/dancer/tests/web.mjs",
            "tooling/tinsel/tests/parity.mjs",
        ):
            suites.add("website")
            examples = examples or path in RECORDED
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
        elif path.startswith("tooling/tinsel/"):
            suites.update(("tinsel", "website"))
            dispatch = True
        elif path.startswith("examples/"):
            suites.update(("tinsel", "website"))
            examples = True
            if path.startswith(("examples/fundamentals/", "examples/algorithms/")):
                suites.add("prancer")
        elif path.startswith("reference/lean/"):
            suites.update(("lean", "website"))
        elif path.startswith("implementations/prancer/") or path == "reference/santa-in-santa":
            # Lean uses Prancer's parser. The course embeds the interpreter.
            suites.update(("prancer", "lean", "website"))
        elif area == "implementations" and engine in ENGINES:
            verify.add(engine)
            if rest.startswith(f"{engine}/tests/") and path not in QUOTED:
                continue
            if engine in QUOTED_ENGINES:
                suites.add("website")
            if engine == "dancer":
                suites.update(("prancer", "lean", "website"))
            if engine in ("cupid", "rudolph"):
                suites.add("tinsel")  # independent formatter tree comparisons
        else:
            # Shared language, library, fixtures, build/CI files and unknown inputs.
            return plan()

    matrix = [
        dict(engine=name, verify=name in verify, examples=examples or name in verify,
             dispatch=dispatch or name in verify)
        for name in ENGINES if examples or dispatch or name in verify
    ]
    evidence = verify == set(ENGINES)
    return {
        **{name: name in suites for name in SUITES},
        "engines": matrix,
        "evidence": evidence,
        "full": evidence and suites == set(SUITES),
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
