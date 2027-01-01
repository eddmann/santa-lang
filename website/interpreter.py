"""Build lessons around editable, checked excerpts of the actual interpreter."""

import json
import re
import sys
import zipfile
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import urlencode

from reference import INTERPRETER, ROOT, SHARED

sys.path.insert(0, str(INTERPRETER.parent))
import bundle

SRC = Path(__file__).parent / "src"
ROUTE = "inside/interpreter"


@dataclass(frozen=True)
class Lab:
    slug: str
    section: int
    start: str
    stop: str
    before: str
    after: str
    answer: str
    changed: str
    mode: str = "walk"


# Excerpts use source anchors so adding a line never shifts a lesson.
LABS = [
    Lab("calculator", 5, "let operators =", "// 2. Parse", '"+": +', '"+": *', "13", "42"),
    Lab(
        "tokens",
        2,
        "let tokenize =",
        "let unquote =",
        "[word, start, line, offset]",
        '[if word == "6" { "7" } else { word }, start, line, offset]',
        "42",
        "49",
    ),
    Lab(
        "trees",
        3,
        "let literal =",
        "\n#{",
        '["value", true]',
        '["value", false]',
        "true",
        "false",
    ),
    Lab("precedence", 5, "let power =", "\n#{operators, power}", '"+": 9', '"+": 11', "14", "20"),
    Lab(
        "evaluation",
        5,
        '    ["binary", op, left, right] {\n      let a = visit(left)',
        '    _ { fail("Internal", "unexpected tree',
        "a ?? walk(right, env, tail)",
        "a || visit(right)",
        "false",
        "true",
    ),
    Lab(
        "variables",
        6,
        '    ["assign", name, rhs] {\n      let [_, write',
        '    ["lambda", .._] {',
        "write(visit(rhs))",
        "write(visit(rhs) + 1)",
        "42",
        "43",
    ),
    Lab(
        "closures",
        7,
        "let closure =",
        "let declare =",
        "visible + locals",
        "locals + visible",
        "42",
        "12",
    ),
    Lab(
        "partials",
        7,
        "let callable =",
        "let adapt =",
        "push(input[j], out)",
        "push(input[j] * 2, out)",
        "42",
        "84",
    ),
    Lab("pipelines", 5, "let compose =", "// Mutable cells", "g(f(..args))", "f(g(..args))", "22", "12"),
    Lab(
        "patterns", 6, "let choose =", "let evaluate =", " && evaluate(guard, scope)", "", "7", "99"
    ),
    Lab(
        "laziness",
        8,
        "let lazy_cursor =",
        "let matcher =",
        "[observed[i]]",
        "[observed[i] + 1]",
        "7",
        "8",
    ),
    Lab(
        "recursion",
        6,
        "let frame =",
        "let lookup =",
        "inherited + future",
        "inherited",
        "true",
        "Unknown name `odd`.",
    ),
    Lab(
        "library",
        9,
        "let first =",
        "let last =",
        "take(1) >> get(0)",
        "take(2) >> get(1)",
        "6",
        "7",
        "source",
    ),
    Lab(
        "runner",
        10,
        "let isolated =",
        "\n#{",
        "|undo| undo()",
        "|undo| nil",
        "part_one → 1\npart_two → 0",
        "part_one → 1\npart_two → 1",
        "runner",
    ),
    Lab(
        "self",
        1,
        "let interpret_with =",
        "let bootstrap =",
        "boundary(|| evaluate(tree, base))",
        "boundary(|| evaluate(tree, base)) + 1",
        "42",
        "43",
        "self",
    ),
]


SMALL_ANSWERS = [
    "13",
    '["16", "+", "7", "*", "2"]',
    '[["value", true], ["name", "flag"]]',
    '["+", 2, ["*", 3, 4]]',
    "42",
    "42",
    "42",
    "42",
    "22",
    "7",
    "[7, [8, 9]]",
    "true",
    "6",
    "[1, 0]",
    "42",
]


MODULES = (
    "syntax/operators syntax/lexer syntax/literals syntax/operators evaluator evaluator evaluator calls calls "
    "evaluator patterns environment standard calls interpreter"
).split()


def source_path(module):
    if module == "standard":
        return ROOT / "stdlib/standard.santa"
    directory = SHARED if "/" in module else INTERPRETER.parent
    return directory / (module + ".santa")


def sources():
    """Keep repository paths so every import resolves in downloads and the editor."""
    return sorted([*INTERPRETER.parent.glob("*.santa"), *SHARED.rglob("*.santa")])


def project_sources():
    for path in sources():
        if path.stem not in {"main", "regression", "parcels", "sections"}:
            yield path.relative_to(ROOT).as_posix(), path.read_text()
    yield "standard.santa", bundle.quote((ROOT / "stdlib/standard.santa").read_text()) + "\n"


def lessons(md):
    chapters = (SRC / "interpreter.md").read_text().strip().split("\n---\n")
    for i, (lab, chapter, small_answer) in enumerate(zip(LABS, chapters, SMALL_ANSWERS, strict=True), 1):
        heading, body = chapter.strip().split("\n\n", 1)
        intro, small, note, guest, exercise = re.split(r"```santa\n|\n```(?=\n|$)", body)
        path = source_path(MODULES[i - 1])
        src = path.read_text()
        if src.count(lab.start) != 1:
            raise ValueError(f"{lab.slug}: expected a unique source anchor")
        start = src.index(lab.start)
        excerpt = src[start : src.index(lab.stop, start)].rstrip()
        if excerpt.count(lab.before) != 1:
            raise ValueError(f"{lab.slug}: exercise no longer matches the source")
        line = src.count("\n", 0, start) + 1
        yield {
            "index": i,
            "title": heading.removeprefix("# "),
            "slug": lab.slug,
            "path": f"{ROUTE}/{lab.slug}",
            "section": lab.section,
            "lead": intro.strip(),
            "intro": md.render(intro.strip()),
            "note": md.render(note.strip()),
            "exercise": md.render(exercise.strip()),
            "line": line,
            "link": urlencode({"code": small}),
            "small": small,
            "guest": guest,
            "edit": {
                "mode": lab.mode,
                "small_answer": small_answer,
                "file": path.name,
                "download": path.name if lab.mode == "source" else path.relative_to(ROOT).as_posix(),
                "excerpt": excerpt,
                "before": lab.before,
                "after": lab.after,
                "answer": lab.answer,
                "changed": lab.changed,
            },
        }


def write_project(destination, files):
    destination.mkdir(exist_ok=True, parents=True)
    project = {"entry": "main.santa", "files": files}
    (destination / "project.json").write_text(json.dumps(project, ensure_ascii=False))
    with zipfile.ZipFile(destination / "project.zip", "w") as archive:
        for name, source in files.items():
            archive.writestr(zipfile.ZipInfo(name), source, compress_type=zipfile.ZIP_DEFLATED)


def build(md, render, search, out):
    progression = SRC / "progression"
    steps = json.loads((progression / "steps.json").read_text())
    files = {}
    for path in sources():
        target = out / path.relative_to(ROOT)
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(path.read_bytes())
    (out / "interpreter.santa").write_text(bundle.interpreter())
    (out / "runner.santa").write_text(bundle.runner())
    chapters = list(lessons(md))
    for i, (lesson, step) in enumerate(zip(chapters, steps, strict=True)):
        page = lesson["path"]
        lesson["step"] = step
        files[step["file"]] = (progression / step["file"]).read_text()
        if i == 12:
            files.update(project_sources())
        if i == 14:
            files["bundle.santa"] = bundle.quote(bundle.interpreter()) + "\n"
        write_project(out / page, {"main.santa": step["source"] + "\n", **files})
        search.append((lesson["title"], "Interpreting Santa", page + "/"))
        render(
            page,
            lesson["title"],
            "course",
            category="Inside Santa",
            chapters=chapters,
            lesson=lesson,
            previous=chapters[i - 1] if i else None,
            following=chapters[i + 1] if i + 1 < len(chapters) else None,
            description=lesson["lead"].replace("`", ""),
        )
    render(
        ROUTE,
        "Interpreting Santa",
        "course",
        category="Inside Santa",
        chapters=chapters,
        lesson=None,
        description="Learn Santa by building an interpreter, from a calculator to a self-interpreting language.",
    )
