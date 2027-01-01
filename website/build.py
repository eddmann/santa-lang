"""Compile a static site with relative links for a domain root or GitHub Pages."""

from decimal import Decimal, ROUND_HALF_UP
from html import unescape
import json
import os
import re
import shutil
import subprocess
from pathlib import Path
from urllib.parse import urlsplit
from xml.etree import ElementTree as ET

from jinja2 import Environment, FileSystemLoader, StrictUndefined
from markdown_it import MarkdownIt

from art import landscape
from inside import build_inside
import interpreter
import compiler
import reference
import sleigh
import studies
from src.icons import icon

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
SRC = HERE / "src"
OUT = HERE / "dist"
REPO = "https://github.com/eddmann/santa-lang"
REVISION = os.getenv("SANTA_SOURCE_REVISION") or os.getenv("GITHUB_SHA") or "main"
if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", REVISION):
    raise ValueError("Choose a Santa commit, release tag or branch without slashes")
SITE_URL = os.getenv("SANTA_SITE_URL", "https://eddmann.com/santa-lang").rstrip("/")
if urlsplit(SITE_URL).scheme not in ("https", "http") or not urlsplit(SITE_URL).netloc:
    raise ValueError("SANTA_SITE_URL needs to be an absolute HTTP(S) URL")

env = Environment(
    loader=FileSystemLoader(SRC),
    autoescape=lambda name: name.endswith(".html"),
    undefined=StrictUndefined,
)
md = MarkdownIt("commonmark", {"html": False}).enable("table")


def reading(value):
    """Use the same rounding as the benchmark chart's Intl.NumberFormat."""
    return format(Decimal(str(value)).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP), ",.2f")


env.filters["reading"] = reading


def read(p):
    return p.read_text(encoding="utf8")


def data(p):
    return json.loads(read(p))


spec = read(ROOT / "language/specification.md")
catalog = data(ROOT / "stdlib/catalog.json")
registry = studies.ENGINES
registered = data(ROOT / "implementations/engines.json")
profiles = data(SRC / "engines.json")
if registered.keys() != profiles.keys():
    raise ValueError("The website must describe every desktop Santa implementation")
engines = [dict(id=key, **entry, **profiles[key]) for key, entry in registered.items()]
nav = [
    ("learn", "Learn"),
    ("examples", "Examples"),
    ("library", "Library"),
    ("inside", "Inside Santa"),
    ("specification", "Spec"),
    ("playground", "Playground"),
]
side = [
    (
        "Learn",
        [
            ("start", "Getting started"),
            ("learn", "Learn Santa"),
            ("learn/sleigh", "Learn Sleigh"),
            ("writing", "Writing Santa"),
            ("formatting", "Formatting Santa"),
            ("tinsel", "Tinsel"),
            ("philosophy", "Philosophy"),
        ],
    ),
    (
        "Examples",
        [
            ("examples", "Examples"),
            ("advent-of-code", "Advent of Code"),
        ],
    ),
    (
        "Reference",
        [
            ("library", "Standard library"),
            ("specification", "Specification"),
            ("playground", "Playground"),
        ],
    ),
    (
        "Inside Santa",
        [("implementations", "Compare engines"), ("benchmarks", "Benchmarks"),
         ("inside/compiler", "Compiling Santa"),
         ("reference/interpreter", "Interpreter guide"), ("inside/santa-in-santa", "Run the interpreter"),
         ("inside/lean", "Santa in Lean"), ("inside/sleigh", "Sleigh in Sleigh")]
        + [("implementations/" + e["id"], e["name"]) for e in engines],
    ),
]
footer = [
    ("start", "Get started"),
    ("examples", "Examples"),
    ("writing", "Writing Santa"),
    ("tinsel", "Tinsel"),
    ("implementations", "Engines"),
    ("inside/interpreter", "Interpreting Santa"),
    ("inside/compiler", "Compiling Santa"),
    ("inside/lean", "Santa in Lean"),
    ("benchmarks", "Benchmarks"),
]
pages = [(url, label, cat) for cat, links in side for url, label in links]
# The course has its own renderer and navigation.
dict(side)["Inside Santa"].insert(2, (interpreter.ROUTE, "Interpreting Santa"))
search = [(label, cat, url + "/") for url, label, cat in pages]
examples = []
for rel, value in data(ROOT / "examples/answers.json").items():
    # The 10,000-round simulation can exceed the playground worker deadline.
    if rel == "advent-of-code/monkeys.santa":
        continue
    path = ROOT / "examples" / rel
    examples.append(
        {
            "name": path.name,
            "group": "Advent of Code" if isinstance(value, list) else "Language patterns",
            "source": read(path).strip(),
            "value": value
            if isinstance(value, str)
            else f"Part 1: {value[0]}\nPart 2: {value[1]}",
        }
    )


def live_samples():
    # The leading numeric binding is the knob exposed by each illustration.
    designs = [
        ("tree", "Pine tree", 3, 9, "Repeat spaces and stars to centre each row."),
        ("snowflake", "Snowflake", 2, 5, "Match coordinates along the axes and diagonals."),
        ("gift", "Gift box", 2, 8, "Build a ribbon once and reuse it for every layer."),
        ("peaks", "Twin peaks", 3, 6, "Repeat a padded triangle to make a mountain range."),
        ("bauble", "Bauble", 2, 5, "Use distance from the centre to mirror the two halves."),
        ("hat", "Pipeline Hat", 3, 7, "Centre the pipe between two sloping sides."),
        ("santa", "Santa", 3, 6, "Grow a beard with a shrinking row of stitches."),
        ("knit", "Knitted scarf", 3, 9, "Alternate two stitches on odd and even rows."),
    ]
    sources = {key: read(ROOT / "examples/ascii" / (key + ".santa")).rstrip() for key, *_ in designs}
    logo = read(ROOT / "examples/branding/logo.santa")
    sources["logo"] = logo
    sources["favicon"] = logo.replace("svg(hat)", "svg(tiny)")
    sources["mascot"] = logo.replace("svg(hat)", "svg(friend)")
    sources["trace"] = read(SRC / "inside/trace.santa")
    run = subprocess.run(
        ["node", HERE / "render-samples.mjs"],
        input=json.dumps(sources), text=True, stdout=subprocess.PIPE, check=True,
    )
    drawings = json.loads(run.stdout)
    if drawings["logo"] != read(OUT / "hat.svg").strip():
        raise ValueError("Regenerate website/public/hat.svg from examples/branding/logo.santa")
    (OUT / "favicon.svg").write_text(drawings["favicon"])
    (OUT / "mascot.svg").write_text(drawings["mascot"])
    (OUT / "logo.santa").write_text(logo)
    art = {}
    for key, label, low, high, prompt in designs:
        source = sources[key]
        control = re.fullmatch(r"let ([a-z]+) = ([0-9]+)", source.splitlines()[0])
        if not control or not low <= int(control[2]) <= high:
            raise ValueError(f"Invalid drawing control for {key}")
        if not re.fullmatch(r"[ -~\n]+", drawings[key]):
            raise ValueError(f"{key} must return an ASCII string")
        art[key] = {
            "name": key + ".santa", "label": label, "source": source,
            "group": "Creative coding", "art": key, "value": drawings[key], "prompt": prompt,
            "param": control[1], "size": int(control[2]), "min": low, "max": high,
        }
        search.append((label + " · " + key + ".santa", "Creative coding", "examples/#" + key))
    return art, drawings["trace"]


def slug(name):
    return "fn-" + name.replace("?", "-predicate")


def library():
    cases = {
        c["id"][8:]: c
        for c in map(
            json.loads, read(ROOT / "conformance/stdlib/library.jsonl").splitlines()
        )
    }
    source = read(ROOT / "stdlib/standard.santa")
    functions = {
        m[1]: m[0].strip()
        for m in re.finditer(
            r"^let (\w+\??) = .*?(?=^let |^//|\Z)", source, re.MULTILINE | re.DOTALL
        )
    }
    assert functions.keys() == {
        n for n, info in catalog.items() if info["implementation"] == "santa"
    }
    groups = {}
    for m in re.finditer(
        r"^### 9\.\d+ (.+?)\n(.*?)(?=^###? |\Z)", spec, re.MULTILINE | re.DOTALL
    ):
        group = groups[m[1]] = []
        for f in re.finditer(
            r"^#### `(\w+\??)(\(.*?\))` (.*?)\n(.*?)(?=^#### |\Z)",
            m[2],
            re.MULTILINE | re.DOTALL,
        ):
            name = f[1]
            c = cases[name]
            search.append((name, m[1], "library/#" + slug(name)))
            group.append(
                {
                    "name": name,
                    "slug": slug(name),
                    "signature": name + f[2] + " " + f[3],
                    "kind": "Santa" if name in functions else "Service",
                    "body": md.render(f[4]),
                    "source": functions.get(name),
                    "example": md.render(
                        "```santa\n"
                        + c["source"]
                        + "  // "
                        + c["expect"]["value"]
                        + "\n```"
                    ),
                }
            )
        if not group:
            del groups[m[1]]
    assert (
        {f["name"] for group in groups.values() for f in group}
        == catalog.keys()
        == cases.keys()
    )
    return groups


def guide(page):
    # Keep the canonical documents in language/. Only adapt local links.
    text = read(ROOT / "language" / (page + ".md")).split("\n", 1)[1]
    links = {
        "grammar.ebnf": "../grammar.ebnf",
        "specification.md#10-advent-of-code-runner": "../specification/#s10",
        "specification.md": "../specification/",
        "writing.md": "../writing/",
        "formatting.md": "../formatting/",
        "philosophy.md": "../philosophy/",
        "../examples/advent-of-code/": "../advent-of-code/",
        "../examples/advent-of-code/dish.santa": "../advent-of-code/dish/",
    }
    for source, dest in links.items():
        text = text.replace("](" + source + ")", "](" + dest + ")")
        text = text.replace("](" + source + "#", "](" + dest + "#")
    return text


def worked_puzzles():
    (OUT / "advent-of-code").mkdir(exist_ok=True)
    puzzles = data(SRC / "puzzles.json")
    for puzzle in puzzles:
        key = puzzle["name"]
        name = key + ".santa"
        path = ROOT / "examples/advent-of-code" / name
        src = read(path).strip()
        assert puzzle["functions"] and set(puzzle["functions"]) <= catalog.keys()
        assert "\ntest:" in src
        puzzle.update(
            source=src,
            browser=any(e["name"] == name for e in examples),
            related=[(fn, slug(fn)) for fn in puzzle["functions"]],
        )
        search.append((puzzle["title"], "Advent of Code", f"advent-of-code/{key}/"))
        shutil.copyfile(path, OUT / "advent-of-code" / name)
    return puzzles


def markdown(text, page, title):
    tokens = md.parse(text)
    toc = []
    files = {sample["source"]: sample["name"] for sample in examples}
    comparison = page == "implementations"
    for i, t in enumerate(tokens):
        if t.type == "table_open" and comparison:
            t.attrSet("class", "engine-profiles")
            comparison = False
        if t.type == "fence" and t.info == "santa" and t.content.rstrip() in files:
            t.attrSet("data-example", files[t.content.rstrip()])
        if t.type != "heading_open":
            continue
        name = tokens[i + 1].content
        if t.tag == "h2":
            key = re.sub("[^a-z0-9]+", "-", name.lower()).strip("-")
            if page == "specification":
                key = "s" + name.split(".")[0]
            if page == "library":
                key = "group-" + str(len(toc) + 1)
            toc.append((key, name))
            search.append((name, title, page + "/#" + key))
            t.attrSet("id", key)
        elif t.tag == "h3" and page == "specification":
            key = "section-" + re.sub("[^a-z0-9]+", "-", name.lower()).strip("-")
            t.attrSet("id", key)
            if name.endswith(" File imports"):
                search.append((name, title, page + "/#" + key))
        elif t.tag == "h4" and name.startswith("`"):
            t.attrSet("id", slug(name[1:].split("(")[0]))
    return md.renderer.render(tokens, md.options, {}), toc


def render(page, title, template="article", **kwargs):
    folder = OUT if page == "404" else OUT / page
    folder.mkdir(parents=True, exist_ok=True)
    root = "./" if page == "404" else "../" * len(Path(page).parts) or "./"
    active = {
        "Learn": "learn", "Examples": "examples", "Inside Santa": "inside",
    }.get(kwargs.get("category"), page.split("/")[0])
    context = {
        "root": root,
        "page": page,
        "title": title,
        "active": active,
        "puzzle": None,
        "icon": icon,
        "repo": REPO,
        "site_url": SITE_URL,
        "site_base": urlsplit(SITE_URL).path + "/",
        "canonical": SITE_URL + "/" + (page + "/" if page else ""),
        "navigation": nav,
        "sidebar": side,
        "engines": engines,
        "footer": footer,
        "examples": examples,
        "description": "Santa is a functional programming language for solving Advent of Code puzzles.",
        "toc": [],
        "body": "",
        "next": None,
    }
    context.update(kwargs)
    if page and "description" not in kwargs:
        summary = unescape(re.sub(r"<[^>]*>", "", context["body"])).strip().split("\n")[0]
        context["description"] = summary[:180].rsplit(" ", 1)[0] + "…" if len(summary) > 180 else (
            summary or f"{title} · Explore the Santa 2.0 language and its implementations.")
    filename = "404.html" if page == "404" else "index.html"
    html = env.get_template(template + ".html").render(**context)
    for kind in ("blob", "tree"):
        html = html.replace(f'{REPO}/{kind}/main/', f'{REPO}/{kind}/{REVISION}/')
    (folder / filename).write_text(html, encoding="utf8")


def download(source, destination):
    """Keep links in a downloaded guide useful outside its original directory."""
    def link(match):
        target, _, anchor = match[1].partition("#")
        if not target or urlsplit(target).scheme:
            return match[0]
        file = (source.parent / target).resolve(strict=True)
        relative = file.relative_to(ROOT).as_posix()
        kind = "tree" if file.is_dir() else "blob"
        suffix = "#" + anchor if anchor else ""
        return f"]({REPO}/{kind}/{REVISION}/{relative}{suffix})"

    # Only rewrite Markdown prose. The formal grammar contains literal ](.
    blocks = re.split(r"(^```.*?^```[ \t]*$)", read(source), flags=re.MULTILINE | re.DOTALL)
    for i in range(0, len(blocks), 2):
        blocks[i] = re.sub(r"\]\(([^)\s]+)\)", link, blocks[i])
    destination.write_text("".join(blocks), encoding="utf8")


def sitemap():
    root = ET.Element("urlset", xmlns="http://www.sitemaps.org/schemas/sitemap/0.9")
    for path in sorted(OUT.rglob("index.html")):
        suffix = path.relative_to(OUT).as_posix().removesuffix("index.html")
        ET.SubElement(ET.SubElement(root, "url"), "loc").text = SITE_URL + "/" + suffix
    ET.ElementTree(root).write(OUT / "sitemap.xml", encoding="utf-8", xml_declaration=True)


def main():
    for module in ("dancer.wasm", "tinsel.wasm"):
        if not (HERE / "public" / module).exists():
            raise SystemExit(f"Missing {module}. Run make web-wasm first.")
    dasher = ROOT / "implementations/dasher"
    if not (dasher / "build/dasher.wasm").is_file():
        raise SystemExit("Missing dasher.wasm. Run make web-wasm first.")
    if OUT.exists():
        shutil.rmtree(OUT)
    shutil.copytree(HERE / "public", OUT)
    shutil.copyfile(dasher / "build/dasher.wasm", OUT / "dasher.wasm")
    shutil.copyfile(dasher / "host/bridge.js", OUT / "dasher.js")
    shutil.copyfile(ROOT / "shared/wasm/UNICODE-LICENSE.txt", OUT / "UNICODE-LICENSE.txt")
    (OUT / "dasher.json").write_text(json.dumps({
        "standard": (ROOT / "stdlib/standard.santa").read_text(),
        "signatures": (ROOT / "stdlib/arguments.txt").read_text(),
    }))
    landscape(OUT / "winter.png")
    sleigh.publish(OUT)
    dialect = sleigh.examples()
    reference_data = reference.context()
    download(reference.INTERPRETER.with_name("ARCHITECTURE.md"), OUT / "interpreter-architecture.md")
    for source in (reference.LEAN / "Laws.lean", reference.LEAN / "Operational.lean", reference.CAPTURE):
        shutil.copyfile(source, OUT / source.name)
    groups = library()
    art, trace = live_samples()
    patterns = data(SRC / "patterns.json")
    assert {Path(ex["name"]).stem for ex in examples if ex["group"] == "Language patterns"} == patterns.keys()
    for key, (name, idea) in patterns.items():
        search.append((name, idea, f"playground/#example={key}.santa"))
    puzzles = worked_puzzles()
    measured = studies.revisions()
    timings = studies.cli_measurements(registry)
    study = studies.puzzle_study(registry)
    checks = studies.conformance(registry)
    candidate = studies.candidate_study(registered)
    search.extend([
        ("Nine desktop engines", "Cold puzzle comparison", "benchmarks/#candidate"),
        ("Silver and Gold", "Puzzle results", "benchmarks/#puzzles"),
        ("CPU, elapsed time and peak memory", "Benchmarks", "benchmarks/#compare"),
    ])
    pipeline = timings["range-map"][8000]["series"]
    render(
        "",
        "Santa 2.0",
        "home",
        examples=list(art.values()) + examples,
        first_puzzle=puzzles[0]["source"],
        flakes=[
            (4, 18, "|>"), (7, 54, "*"), (32, 10, "..="), (42, 33, ">>"),
            (39, 57, "*"), (49, 6, "|n|"), (91, 10, "|>"), (96, 33, "*"),
            (95, 54, ">>"), (34, 68, "_"), (20, 9, "*"),
        ],
    )
    for i, puzzle in enumerate(puzzles):
        onward = ("benchmarks", "See how whole puzzles run")
        if i + 1 < len(puzzles):
            following = puzzles[i + 1]
            onward = ("advent-of-code/" + following["name"], following["title"])
        render("advent-of-code/" + puzzle["name"], puzzle["title"], category="Examples",
               puzzle=puzzle, next=onward, description=puzzle["question"])
    render("404", "Page not found", "missing", santa=art["santa"]["value"])
    descriptions = {
        "start": "Run your first Santa program in the browser, then build Dancer and test a puzzle locally.",
        "examples": "Explore language patterns, edit ASCII drawings and run nine worked Advent of Code solutions.",
        "tinsel": "Format Santa code, check a program and inspect inferred types with Tinsel in the browser or CLI.",
        "writing": "Write idiomatic Santa with small functions, pipelines, destructuring and lazy sequences.",
        "formatting": "See how Tinsel formats expressions, functions, collections, pipelines and puzzle files.",
        "specification": "Read the Santa 2.0 language rules, library contracts, puzzle Runner and CLI specification.",
    }
    for page, label, cat in pages:
        content = SRC / (page + ".md")
        text = read(content) if content.is_file() else ""
        extra = {"description": descriptions[page]} if page in descriptions else {}
        if page == "examples":
            extra.update(designs=art.values(), puzzles=puzzles, patterns=patterns)
        elif page == "advent-of-code":
            extra["puzzles"] = puzzles
        elif page == "start":
            demo = next(sample for sample in examples if sample["name"] == "double.santa")
            extra["examples"] = [dict(demo, value="Ready to run")]
        elif page == "playground":
            extra["examples"] = examples + list(art.values()) + dialect
        elif page == "learn/sleigh":
            samples = {s["name"]: s["source"] for s in examples + dialect}
            search.append(("Dive!", "Sleigh · Advent of Code 2021", "learn/sleigh/#dive"))
            extra.update(samples=samples, description=(
                "Write Santa in Lisp syntax. Compare pipelines, patterns and lazy streams side by side, "
                "then solve an Advent of Code puzzle with Sleigh macros."))
        elif page == "inside/compiler":
            lessons = compiler.publish(OUT)
            extra.update(lessons=lessons, description=(
                "Compile Santa to WebAssembly text in Santa and see how the compiler rebuilds itself."))
            for key, title, _ in lessons:
                search.append((title, label, f"inside/compiler/#{key}"))
        elif page == "inside/sleigh":
            lessons = sleigh.lessons()
            extra.update(lessons=lessons, description=(
                "Edit Sleigh macros, inspect their expansions and watch the compiler compile its own source."))
            for key, title, *_ in lessons:
                search.append((title, label, f"inside/sleigh/#{key}"))
        elif page == "library":
            extra.update(
                groups=groups,
                count=len(catalog),
                definitions=sum(info["implementation"] == "santa" for info in catalog.values()),
                description="Explore the public functions, run their examples and follow calls through the Santa source.",
            )
            text = "\n".join("## " + key for key in groups)
        elif page in ("writing", "formatting", "specification"):
            text = guide(page)
        elif page == "philosophy":
            text = (
                spec.split("Edition 2.0", 1)[1]
                .split("\n", 1)[1]
                .split("## 1. Conformance", 1)[0]
            )
            text = text.replace(
                "### Design principles (informative)", "## Design principles"
            ).replace("```text", "```santa")
            checklist = (
                read(ROOT / "language/philosophy.md")
                .split("## Before adding a feature")[1]
                .split("The [specification]")[0]
            )
            text += "\nSee how [first](../library/#fn-first) combines take and get in the standard library.\n"
            text += "\n## Before adding a feature" + checklist
        elif page == "benchmarks":
            extra.update(engines=[e for e in engines if e["id"] in registry],
                         desktop=engines, candidate=candidate,
                         timings=timings, study=study, measured=measured, checks=checks,
                         unscored=studies.extra_study(registry),
                         description="Compare nine desktop engines on Advent of Code, then explore the seven-engine medal study.")
            text = env.get_template("benchmarks.md").render(
                repo=REPO, checks=checks, reversals=studies.reversals(timings),
                readings=sum(len(sample["cpu"]["trials"]) for sizes in timings.values()
                             for case in sizes.values() for sample in case["series"].values()),
            )
        elif page in ("inside/santa-in-santa", "inside/lean"):
            extra.update(reference_data, description=(
                "Edit a program and run the Santa interpreter written in Santa, one stage at a time."
                if page.endswith("santa-in-santa") else
                "Compare Lean evaluations to the live VM and read the proofs behind Santa's rules."
            ))
        elif page == "implementations":
            text = env.get_template("implementations.md").render(
                pipeline=pipeline, engines=engines, repo=REPO, measured=measured, revision=REVISION,
            )
        elif page == "reference/interpreter":
            text = read(SRC / "interpreter-profile.md")
            extra["description"] = "Explore Interpreting Santa, the Santa 2.0 reference interpreter written in Santa itself."
        elif page.startswith("implementations/"):
            e = next(e for e in engines if page.endswith("/" + e["id"]))
            extra["description"] = e["intro"]
            text = env.get_template("engine.md").render(
                **e, repo=REPO, measured=measured, candidate=candidate, pipeline=pipeline, results=study["summary"].get(e["id"]),
                total=study["scores"]["programs"],
            )
        else:
            assert text, page
        for example in examples:
            text = text.replace(
                "{{" + example["name"] + "}}",
                "```santa\n" + example["source"] + "\n```",
            )
        text = text.replace("{{repo}}", REPO).replace("{{revision}}", REVISION)
        if page in ("start", "learn", "advent-of-code") and "{{" in text:
            raise ValueError(f"Unknown example in {page}")
        body, toc = markdown(text, page, label)
        if page == "inside/lean":
            toc.insert(0, ("a-proof", "An item can be nil"))
            search.append(("An item can be nil", label, page + "/#a-proof"))
        if page == "library":
            toc = [("group-" + str(i), name) for i, name in enumerate(groups, 1)]
        onward = {
            "reference/interpreter": (interpreter.ROUTE, "Build an interpreter in 15 lessons"),
            "inside/santa-in-santa": (interpreter.ROUTE, "Build the interpreter in Santa"),
            "inside/lean": ("specification", "Read the language specification"),
            "benchmarks": ("inside", "See how the engines execute a pipeline"),
            "implementations": ("benchmarks", "Compare performance and memory"),
            "specification": ("library", "Browse the library by function"),
            "start": ("learn", "Learn Santa"),
            "learn": ("writing", "Writing Santa"),
            "learn/sleigh": ("inside/sleigh", "Follow the compiler through Sleigh"),
            "inside/compiler": ("inside/sleigh", "Explore the Sleigh compiler"),
            "inside/sleigh": ("inside/interpreter", "Build a Santa interpreter"),
            "examples": ("advent-of-code", "Solve your first puzzle"),
            "writing": ("advent-of-code/calories", "Run Calorie Counting"),
            "advent-of-code": ("advent-of-code/floors", "Solve Not Quite Lisp"),
            "philosophy": ("library", "Explore the standard library"),
            "formatting": ("tinsel", "Try Tinsel"),
            "tinsel": ("playground", "Open the playground"),
        }
        extra["next"] = onward.get(page)
        render(page, label, category=cat, body=body, toc=toc, **extra)
    for name, path in {
        "writing.md": "language/writing.md",
        "formatting.md": "language/formatting.md",
        "lang.txt": "language/specification.md",
        "standard.santa": "stdlib/standard.santa",
        "grammar.ebnf": "language/grammar.ebnf",
        "catalog.json": "stdlib/catalog.json",
    }.items():
        if name.endswith(".md"):
            download(ROOT / path, OUT / name)
        else:
            shutil.copyfile(ROOT / path, OUT / name)
    results = ROOT / "benchmarks/results"
    shutil.copytree(results, OUT / "results")
    for file in results.rglob("*.md"):
        download(file, OUT / "results" / file.relative_to(results))
    build_inside(engines, md, render, search, trace)
    interpreter.build(md, render, search, OUT)
    search.append(("Interpreting Santa", "Interpreting Santa · 15 lessons", "inside/interpreter/"))
    search.append(("Imports project", "Playground", "playground/#project=imports"))
    aliases = {
        "start/": "install installation setup build locally",
        "start/#looking-for-santa-1-x": "old version v1 archive",
        "library/": "stdlib builtins",
        "learn/sleigh/": "lisp dialect macros advent of code",
        "inside/sleigh/": "self-hosting bootstrap compiler macro expansion hygiene interpreter",
        "learn/#share-code-between-files": "imports modules",
        "playground/#project=imports": "modules multi-file",
        "specification/#section-3-3-file-imports": "modules",
    }
    index = [(*row, aliases[row[2]]) if row[2] in aliases else row for row in search]
    (OUT / "search.json").write_text(json.dumps(index))
    sitemap()
    (OUT / ".nojekyll").touch()
    count = sum(1 for _ in OUT.rglob("*.html"))
    print(f"Built {count} pages and {len(catalog)} functions in {OUT}")


if __name__ == "__main__":
    main()
