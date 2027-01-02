"""Build a profile for each engine from the common trace, its own prose and real source."""

import json
import re
from pathlib import Path
from textwrap import dedent
from urllib.parse import urlencode

SRC = Path(__file__).resolve().parent / "src/inside"
IMPL = SRC.parents[2] / "implementations"


def chapters(key, md, capture):
    sections = re.split(r"^## ", (SRC / f"{key}.md").read_text(), flags=re.MULTILINE)[
        1:
    ]
    for section in sections:
        title, _, content = section.partition("\n")
        body, _, location = content.rpartition("\n@source ")
        for excerpt in re.findall(r"```llvm\n(.*?)\n```", body, re.DOTALL):
            if excerpt not in "\n".join(line.strip() for line in capture.splitlines()):
                raise ValueError(f"{key}: refresh the LLVM excerpt in {title}")
        path, _, rest = location.strip().partition("|")
        anchor, _, length = rest.rpartition("|")
        base = IMPL / key
        if key == "dasher" and path.startswith("shared/wasm/"):
            base = IMPL.parent / "shared/wasm"
        source = (base / path.removeprefix("shared/wasm/")).resolve()
        if not source.is_relative_to(base):
            raise ValueError(path)
        lines = source.read_text().splitlines()
        matches = [i for i, line in enumerate(lines) if anchor in line]
        if len(matches) != 1:
            raise ValueError(
                f"{key}/{path}: expected one match for {anchor!r}, found {matches}"
            )
        start = matches[0]
        stop = start + int(length)
        if stop > len(lines):
            raise ValueError(location)
        yield {
            "heading": title,
            "body": md.render(body.strip()),
            "file": path,
            "repo_file": source.relative_to(IMPL.parent).as_posix(),
            "end": stop,
            "line": start + 1,
            "snippet": dedent("\n".join(lines[start:stop])).rstrip(),
        }


def exercises():
    labs = json.loads((SRC / "labs.json").read_text())
    overrides = json.loads((SRC / "exercises.json").read_text())
    double = (IMPL.parent / "examples/fundamentals/double.santa").read_text().strip()
    for lab in labs:
        for sample in lab["samples"]:
            if sample[1] == "@double.santa":
                sample[1] = double
    return labs, overrides


def build_inside(engines, md, render, search, trace):
    labs, overrides = exercises()
    guides = json.loads((SRC / "guides.json").read_text())
    captures = json.loads((SRC / "captures.json").read_text())
    assert overrides.keys() == {e["id"] for e in engines}
    assert all(set(topics) <= {lab["slug"] for lab in labs} for topics in overrides.values())
    paths = [*engines, {"id": "interpreter", "name": "Interpreting Santa", "model": "Hosted interpreter", "host": "Santa"}]
    for engine in paths:
        key = engine["id"]
        guide = guides[key]
        lines = captures[key].splitlines()
        for _, needle, _ in guide["focus"]:
            if not any(needle in line for line in lines):
                raise ValueError(f"{key}: missing instruction {needle}")
        guide["lines"] = lines
        if key == "interpreter":
            continue
        page = f"inside/{key}/"
        title = engine["name"]
        search.append((title, "Inside Santa", page))
        topics = []
        for chapter, lab in zip(chapters(key, md, captures[key]), labs, strict=True):
            slug = lab["slug"]
            search.append((f"{title} · {lab['name']}", "Inside Santa", page + "#" + slug))
            samples = overrides[key].get(slug, {}).get("samples", lab["samples"])
            topics.append({
                **chapter,
                "slug": slug,
                "name": lab["name"],
                "examples": [(n, urlencode({"code": s})) for n, s, _ in samples],
            })
        render(
            page.rstrip("/"),
            title,
            "chapter",
            engine=engine,
            guide=guide,
            topics=topics,
            program=labs[0]["samples"][0][1],
            needs=md.renderInline(engine["needs"]),
            trade=md.renderInline(engine["trade"]),
            description=engine["rationale"],
        )
    search.append(("Inside Santa", "Interactive guide", "inside/"))
    sample = labs[0]["samples"][0][1]
    if len(trace) != 6 or str(trace[-1][2]) != labs[0]["samples"][0][2]:
        raise ValueError("Execution diagram disagrees with double.santa")
    render(
        "inside",
        "Inside Santa",
        "inside",
        guides=guides,
        engines=paths,
        program=sample,
        trace=trace,
        trace_link=urlencode({"code": (SRC / "trace.santa").read_text()}),
        description="Follow one Santa program through an interpreter, a register VM, LLVM, the JVM, the BEAM, Common Lisp and an ESP32-S3 VM. Explore the reference interpreter and proofs.",
    )
