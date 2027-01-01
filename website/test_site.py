"""Run link, layout and playground checks against a project-page style subpath."""

import functools
import json
import os
import re
import threading
import zipfile
from html.parser import HTMLParser
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from xml.etree import ElementTree as ET
from urllib.parse import parse_qs, unquote, urljoin, urlparse

from playwright.sync_api import expect, sync_playwright

from inside import exercises
from studies import ENGINES, extra_study, puzzle_study, revisions

HERE = Path(__file__).resolve().parent
OUT = HERE / "dist"
DESKTOP = json.loads((HERE.parent / "implementations/engines.json").read_text())


class Links(HTMLParser):
    def __init__(self, f):
        super().__init__()
        self.refs = []
        self.metadata = {}
        self.ids = set()
        self.samples = set()
        self.in_samples = False
        self.feed(f.read_text(encoding="utf8"))

    def handle_starttag(self, tag, attrs):
        attributes = dict(attrs)
        if tag == "link" and attributes.get("rel") == "canonical":
            self.metadata["canonical"] = attributes["href"]
        if tag == "meta":
            self.metadata[attributes.get("property", attributes.get("name"))] = attributes.get("content")
        self.in_samples = tag == "script" and dict(attrs).get("id") == "samples"
        for k, v in attrs:
            if k == "id":
                assert v not in self.ids, v
                self.ids.add(v)
            if k in ("href", "src"):
                self.refs.append(v)

    def handle_data(self, data):
        if self.in_samples:
            self.samples.update(item["name"] for item in json.loads(data))
            self.in_samples = False


def check_downloads():
    # A saved guide must resolve independently of the URL it came from.
    originals = {
        OUT / "interpreter-architecture.md": HERE.parent / "reference/interpreter/ARCHITECTURE.md",
        **{OUT / name: HERE.parent / "language" / name for name in ("writing.md", "formatting.md")},
        **{file: HERE.parent / "benchmarks" / file.relative_to(OUT) for file in (OUT / "results").rglob("*.md")},
    }
    link = re.compile(r"\]\(([^)\s]+)\)")
    revision = os.getenv("SANTA_SOURCE_REVISION") or os.getenv("GITHUB_SHA") or "main"
    for file, original in originals.items():
        rendered, source = file.read_text(), original.read_text()
        assert link.sub("](url)", rendered) == link.sub("](url)", source), file
        for url, ref in zip(link.findall(rendered), link.findall(source), strict=True):
            if ref.startswith("#") or urlparse(ref).scheme:
                assert url == ref
                continue
            target, sep, fragment = ref.partition("#")
            path = (original.parent / target).resolve(strict=True)
            kind = "tree" if path.is_dir() else "blob"
            expected = f"https://github.com/eddmann/santa-lang/{kind}/{revision}/"
            assert url == expected + path.relative_to(HERE.parent).as_posix() + sep + fragment, (file, ref)


def links():
    check_downloads()
    parsed = {p: Links(p) for p in OUT.rglob("*.html")}
    measured = revisions()
    assert json.loads((OUT / "results/revisions.json").read_text()) == measured
    for page in ["benchmarks", "implementations", *(f"implementations/{key}" for key in ENGINES)]:
        refs = parsed[OUT / page / "index.html"].refs
        assert any(url.endswith("/results/revisions.json") for url in refs), page
        assert measured["santa"][:8] in (OUT / page / "index.html").read_text(), page
        assert f"https://github.com/eddmann/advent-of-code/tree/{measured['advent-of-code']}" in refs, page
    overview = parsed[OUT / "implementations/index.html"]
    for name in DESKTOP:
        assert name + "/" in overview.refs, name
    assert (OUT / "social.png").read_bytes().startswith(b"\x89PNG")
    index = json.loads((OUT / "search.json").read_text())
    parsed[OUT / "index.html"].refs.extend(row[2] for row in index)
    site = os.getenv("SANTA_SITE_URL", "https://eddmann.com/santa-lang").rstrip("/")
    mapped = {loc.text for loc in ET.parse(OUT / "sitemap.xml").findall(".//{*}loc")}
    assert len(mapped) == len(parsed) - 1
    for path, doc in parsed.items():
        if path.name == "404.html":
            assert doc.metadata["robots"] == "noindex" and "canonical" not in doc.metadata
        else:
            canonical = site + "/" + path.relative_to(OUT).as_posix().removesuffix("index.html")
            assert doc.metadata["canonical"] == doc.metadata["og:url"] == canonical
            assert canonical in mapped
        assert doc.metadata["og:image"] == site + "/social.png"
        for ref in doc.refs:
            url = urlparse(urljoin(path.as_uri(), ref))
            if url.scheme != "file":
                continue
            other = Path(unquote(url.path))
            if other.is_dir():
                other /= "index.html"
            assert other.is_relative_to(OUT) and other.is_file(), (path, ref)
            if other == OUT / "playground/index.html" and url.fragment.startswith(
                "code="
            ):
                assert parse_qs(url.fragment)["code"][0].strip()
            elif other == OUT / "playground/index.html" and url.fragment.startswith(
                "example="
            ):
                name = parse_qs(url.fragment)["example"][0]
                assert name in parsed[other].samples, (path, ref)
            elif other == OUT / "playground/index.html" and url.fragment == "project=imports":
                continue
            elif url.fragment:
                assert url.fragment in parsed[other].ids, (path, ref, url.fragment)
    projects = list((OUT / "inside/interpreter").glob("*/project.json"))
    assert len(projects) == 15
    report = json.loads((OUT / "results/candidate.json").read_text())
    assert set(report["engines"]) == set(DESKTOP) and not report.get("partial")
    assert "candidate" in parsed[OUT / "benchmarks/index.html"].ids
    for page in ["benchmarks", *(f"implementations/{key}" for key in DESKTOP)]:
        assert report["santa"][:8] in (OUT / page / "index.html").read_text(), page
    shared = HERE.parent / "shared/santa"
    modules = {p.relative_to(HERE.parent).as_posix(): p.read_text()
               for p in shared.rglob("*.santa")}
    for name, source in modules.items():
        assert (OUT / name).read_text() == source, name
    compiler = json.loads((OUT / "compiler.json").read_text())
    assert compiler["entry"] in compiler["files"]
    for name, source in compiler["files"].items():
        assert (HERE.parent / name).read_text() == source, name
    assert modules.items() <= compiler["files"].items()
    complete = 0
    for file in projects:
        project = json.loads(file.read_text())
        assert project["entry"] in project["files"]
        if "reference/interpreter/interpreter.santa" in project["files"]:
            complete += 1
            for name, source in modules.items():
                assert project["files"][name] == source, (file, name)
        with zipfile.ZipFile(file.with_suffix(".zip")) as archive:
            assert set(archive.namelist()) == set(project["files"])
            for name, source in project["files"].items():
                assert archive.read(name) == source.encode(), (file, name)
    assert complete == 3
    print(len(parsed), "pages and", len(index), "search targets checked")


class Quiet(SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


def check_reference(page, url):
    # The live guest, bundled library, Lean recording and direct evaluation
    # should all agree on the same six programs.
    page.goto(url + "inside/")
    page.click('.reference-paths a[href="santa-in-santa/"]')
    editor = page.locator("[data-guest]")
    out = page.locator("[data-result]")
    entries = json.loads(page.locator("#observations").text_content())
    assert len(entries) == 6
    page.fill("[data-guest]", "2 + 3 * 4")
    page.click("[data-action=tokens]")
    expect(out).to_have_text('["2", "+", "3", "*", "4"]')
    page.click("[data-action=tree]")
    expect(out).to_contain_text('["binary", "*"')
    editor.press("Control+Enter")
    expect(out).to_have_text("14")
    page.fill("[data-guest]", '"hello"\n"quotation: \\"yes\\""')
    page.click("[data-action=run]")
    expect(out).to_have_text('"quotation: \\"yes\\""')
    page.fill("[data-guest]", "1 +")
    page.click("[data-action=run]")
    expect(page.locator("output.failed")).to_be_visible()
    page.click("[data-restore]")
    expect(out).to_have_text("Ready to run")
    for i, sample in enumerate(entries):
        page.select_option("[data-case]", str(i))
        expect(editor).to_have_value(sample["source"])
        for action in ("run", "library"):
            page.click(f"[data-action={action}]")
            expect(out).to_have_text(sample["value"], timeout=55000)
    page.click("[data-action=library]")
    editor.fill("6 * 7")
    expect(out).to_have_text("Ready to run")
    page.click("[data-open-guest]")
    expect(page.locator("textarea")).to_have_value("6 * 7")
    page.goto(url + "inside/lean/")
    for i, sample in enumerate(entries):
        page.select_option("[data-case]", str(i))
        expect(page.locator("[data-pulls]")).to_have_text(str(sample["pulls"]))
        expect(page.locator("[data-value]")).to_have_text(sample["value"])
        page.click("[data-action=compare]")
        expect(out).to_have_text(f'Dancer returned {sample["value"]} · matches Lean')
    print("Santa in Santa, Lean observations and live comparisons passed")


def check_compiler(page, url):
    page.goto(url + "inside/compiler/")
    text = page.locator("[data-tour-artifact]")
    output = page.locator(".tour-result output")
    editor = page.locator("#tour-input")
    for key, instruction in [("values", "(call $binary"), ("branches", "(call $truth"),
                             ("closures", "(call $make_closure"), ("bootstrap", "(call $lookup")]:
        if key != "values":
            page.click(f'.tour-steps a[href="#{key}"]')
        expect(page.locator(f"#{key}")).to_be_visible()
        expect(text).to_contain_text(instruction, timeout=35000)
        expect(output).to_have_text("Compiled to WebAssembly text.")
        if key == "closures":
            assert text.text_content().count("(func $uF") == 3
    expect(editor).to_have_value((HERE.parent / "reference/compiler/compiler/wat.santa").read_text())
    page.click("[data-tour-tabs] button:last-child")
    expect(text).to_contain_text("(func $init_program")
    editor.fill("let =")
    editor.press("Control+Enter")
    expect(output).to_contain_text("at line 1", timeout=35000)
    editor.fill("42")
    page.click(".run")
    expect(text).to_contain_text("(i32.const 42)", timeout=35000)
    page.click('[data-tour-next]')
    page.click('.tour-steps a[href="#bootstrap"]')
    expect(editor).to_have_value("42")
    expect(output).to_have_text("Ready to run")
    page.click("[data-tour-reset]")
    expect(text).to_contain_text("(call $lookup", timeout=35000)
    print("Compiling Santa lessons, compiler module, WAT, drafts and diagnostics passed")


def check_course(page, url):
    course = url + "inside/interpreter/"
    page.goto(url + "implementations/")
    page.click('.engine-list a[href$="reference/interpreter/"]')
    page.click("article .next")
    expect(page).to_have_url(course)
    paths = page.locator(".syllabus section a").evaluate_all("links => links.map(a => a.href)")
    assert len(set(paths)) == 15
    for path in paths:
        page.goto(path)
        lab = json.loads(page.text_content("#interpreter-lab"))
        project = page.locator(".project")
        page.click("#project-run")
        expect(page.locator("#project-result")).to_have_text(project.get_attribute("data-answer"), timeout=60000)
        target = page.locator("#result")
        expect(page.locator("#excerpt")).to_have_value(lab["excerpt"])
        page.click("#model-run")
        small = page.locator("#model-result")
        expect(small).to_have_text(lab["small_answer"])
        page.click("[data-stage-run=tokens]")
        expect(page.locator("#diagram > code").first).to_be_visible()
        page.click("[data-stage-run=tree]")
        expect(page.locator("#diagram .ast")).to_be_visible()
        if path.endswith("precedence/"):
            expect(page.locator(".ast summary").filter(has_text="binary").first).to_contain_text("+")
        page.click("[data-stage-run=run]")
        expect(target).to_have_text(lab["answer"], timeout=60000)
        page.click("#suggestion")
        expect(page.locator("#suggestion")).to_be_disabled()
        if path.endswith("precedence/"):
            page.click("[data-stage-run=tree]")
            expect(page.locator(".ast summary").filter(has_text="binary").first).to_contain_text("*")
        page.click("#rerun")
        if path.endswith("recursion/"):
            expect(target).to_contain_text(lab["changed"])
        else:
            expect(target).to_have_text(lab["changed"], timeout=60000)
        page.click("#reset")
        expect(page.locator("#excerpt")).to_have_value(lab["excerpt"])
        expect(target).to_have_text("Ready to run")
        expect(page.locator("#suggestion")).to_be_enabled()
    page.goto(course + "calculator/")
    editor = page.locator("#project-code")
    expect(editor).to_be_enabled()
    initial = editor.input_value()
    editor.fill(initial.replace('"+": +', '"+": *'))
    page.click("#project-run")
    expect(page.locator("#project-result")).to_have_text("42")
    page.goto(course + "tokens/")
    page.click("#project-run")
    expect(page.locator("#project-result")).to_have_text('[["16", "+", "7"], 112]')
    page.select_option("#project-file", "01-calculator.santa")
    page.click("#project-reset")
    expect(editor).to_have_value(initial)
    page.click("#project-switch")
    expect(editor).to_have_value(re.compile(r"^let .*import"))
    page.goto(course + "trees/")
    page.fill("#guest", '[true, "true", nil, "nil", 9007199254740993]')
    page.click("[data-stage-run=tree]")
    for spelling in ["true", '"true"', "nil", '"nil"', "9007199254740993"]:
        expect(page.locator(".ast").get_by_text("value " + spelling, exact=True)).to_be_visible()
    page.goto(course + "calculator/")
    page.fill("#guest", '1 + 2')
    page.fill("#excerpt", 'let operators = #{"+": -}')
    page.press("#excerpt", "Control+Enter")
    expect(page.locator("#result")).to_have_text("-1")
    page.fill("#guest", '1.. |> sum')
    page.click('[data-stage-run=run]')
    page.fill("#guest", '6 + 7')
    expect(page.locator("#result")).to_contain_text("Edited")
    print("15 Interpreting Santa lessons, diagrams, edits, self-interpretation and resets passed")


def check_inside(page, url):
    labs, _ = exercises()
    engines = list(DESKTOP)
    for key, engine in DESKTOP.items():
        guide = (OUT / "implementations" / key / "index.html").read_text()
        assert f"IMPL={key}" in guide
        assert f'implementations/{key}/{engine["binary"]} --version' in guide
        assert len(list((OUT / "inside" / key).rglob("index.html"))) == len(labs) == 12
    page.goto(url + "inside/")
    page.click(".program-out a")
    expect(page.locator("textarea")).to_have_value(labs[0]["samples"][0][1])
    page.go_back()
    for key in ["interpreter", *engines]:
        page.click(f'[data-engine="{key}"]')
        slider = page.locator(".controls input")
        slider.press("Home")
        page.click("[data-forward]")
        two_pass = key in ("dancer", "prancer", "interpreter", "comet", "vixen", "dasher", "blitzen")
        expect(page.locator("[data-total]")).to_have_text(
            "Sum = 0" if two_pass else "Sum = 2"
        )
        slider.press("End")
        expect(page.locator("[data-total]")).to_have_text("Sum = 42")
        expect(page.locator("[data-forward]")).to_be_disabled()
        for button in page.locator("[data-needle]:visible").all():
            button.click()
            expect(page.locator(".artifact:visible .hit").first).to_contain_text(
                button.get_attribute("data-needle")
            )
    page.reload()
    last_engine = engines[-1]
    expect(page.locator(f'[data-inspector="{last_engine}"]')).to_be_visible()
    page.click(f'[data-inspector="{last_engine}"] .inside-link')
    for key in engines:
        page.click(f'.switch a[href$="inside/{key}/execution/"]')
        page.click('[data-x="6"]')
        expect(page.locator("[data-frame]:visible")).to_contain_text("12")
    page.click('.rail a[href$="collections/"]')
    for key in engines:
        page.click(f'.switch a[href$="inside/{key}/collections/"]')
        page.locator(".arguments button").last.click()
        expect(page.locator("[data-frame]:visible .changed")).to_have_count(1)
    page.click('.rail a[href$="sequences/"]')
    page.select_option("select", label="take.santa")
    page.fill("textarea", "1..=5 |> map(_ * 2) |> sum")
    page.click(".run")
    expect(page.locator("output")).to_have_text("30")
    page.click("[data-bytecode]")
    expect(page.locator("output")).to_contain_text("prototype")
    page.click("[data-reset]")
    assert "take(3, xs)" in page.input_value("textarea")
    page.click(".exercise summary")
    expect(page.locator(".exercise details p")).to_be_visible()
    page.click(".pager a:last-child")
    expect(page.locator("body")).to_have_attribute("data-page", f"inside/{last_engine}/memory")


def check_artwork(page, url):
    page.goto(url)
    assert page.locator("#nav a").all_text_contents() == [
        "Learn", "Examples", "Library", "Inside Santa", "Spec", "Playground"
    ]
    tree = (HERE.parent / "examples/ascii/tree.santa").read_text().rstrip()
    expect(page.locator("textarea")).to_have_value(tree)
    output = page.locator(".editor output")
    assert output.text_content().count("\n") == 5
    pine = page.locator("#pine")
    initial = pine.evaluate("c=>c.toDataURL()")
    page.click("[data-more]")
    expect(output).to_contain_text("*" * 13)
    assert output.text_content().count("\n") == 6
    assert initial != pine.evaluate("c=>c.toDataURL()")
    page.click("[data-continue]")
    expect(page.locator("textarea")).to_have_value(tree.replace("height = 6", "height = 7"))
    expect(output).to_contain_text("*" * 13)
    page.go_back()
    page.fill("textarea", tree.replace('"*"', '"#"'))
    page.click(".run")
    expect(output).to_contain_text("#" * 11)
    expect(page.locator("[data-controls]")).to_be_hidden()

    result = page.locator(".flow-result samp")
    expect(result).to_have_text("45000")
    page.fill("#totals", "2 5 1 9")
    for i, expected in enumerate(["[2, 5, 1, 9]", "[9, 5, 2, 1]", "[9, 5, 2]", "16"]):
        page.locator("[data-stage]").nth(i).click()
        expect(result).to_have_text(expected)
    page.click("[data-open-stage]")
    page.click(".run")
    expect(output).to_have_text("16")

    page.goto(url + "examples/")
    expect(page.locator("#nav [aria-current]")).to_have_text("Examples")
    drawings = page.locator(".gallery .drawing")
    expect(drawings).to_have_count(8)
    for panel in drawings.all():
        key = panel.get_attribute("data-drawing")
        spec = json.loads(panel.locator("script").text_content())
        assert spec["source"] == (HERE.parent / f"examples/ascii/{key}.santa").read_text().rstrip()
        art = panel.locator(".sketch pre")
        original = art.text_content()
        assert original == spec["value"]
        panel.locator("[data-more]").click()
        expect(art).to_have_attribute("aria-busy", "false")
        assert original != art.text_content()
        assert panel.locator("details code").text_content().startswith(
            f"let {spec['param']} = {spec['size']+1}\n"
        )
        assert not panel.locator("pre.error").count()
        panel.locator("[data-less]").click()
        expect(art).to_have_attribute("aria-busy", "false")
        assert art.text_content() == original
    page.click("#gift [data-less]")
    page.click("#gift a")
    gift = (HERE.parent / "examples/ascii/gift.santa").read_text().rstrip()
    shared = gift.replace("width = 5", "width = 4")
    expect(page.locator("textarea")).to_have_value(shared)
    expect(output).to_contain_text("+----------+")
    page.fill("textarea", gift)
    page.click(".run")
    expect(output).to_contain_text("+------------+")
    page.click("[data-reset]")
    expect(page.locator("textarea")).to_have_value(shared)
    expect(output).to_contain_text("+----------+")
    page.goto(url + "start/")
    expect(output).to_have_text("Ready to run")
    page.click(".run")
    expect(output).to_have_text("42")
    original = page.input_value("textarea")
    page.fill("textarea", original.replace("1..=6", "1..=3"))
    page.click(".run")
    expect(output).to_have_text("12")
    page.click("[data-reset]")
    expect(page.locator("textarea")).to_have_value(original)
    page.goto(url + "learn/")
    expect(page.locator(".drawing")).to_have_count(0)
    page.click("article a.try")
    expect(page.locator("select option:checked")).to_have_text("double.santa")
    page.click(".run")
    expect(output).to_have_text("42")
    page.goto(url + "inside/")
    page.click(".trace-link a")
    page.click(".run")
    expect(output).to_contain_text("[6, 12, 42]")
    print("Eight drawings, shared sizes, pipeline stages and Inside Santa trace passed")


def check_guides(page, url):
    for guide in ("formatting", "writing"):
        page.goto(url + guide + "/")
        assert page.locator("article a.try").count() > 0
    page.click("article .guide-links a[href$='tinsel/']")
    sample = "[6, 4, 11, 24, 10]\n  |> sort(>)\n  |> take(3)\n  |> sum\n"
    expect(page.locator("#formatted")).to_have_text(sample)
    assert page.text_content("#formatted") == sample
    page.select_option("#preset", label="Calorie Counting")
    expect(page.locator("#formatted")).to_contain_text("|> ints")
    page.select_option("#preset", label="Incomplete source")
    expect(page.locator("#formatted")).to_contain_text("1:14: The program ends too early.")
    expect(page.locator("#try-formatted")).to_be_hidden()
    page.select_option("#preset", label="Short pipeline")
    expect(page.locator("#formatted")).to_have_text("[3, -1, 5] |> map(abs) |> sum")
    page.click("#try-formatted")
    expect(page.locator("textarea")).to_have_value("[3, -1, 5] |> map(abs) |> sum\n")
    page.click(".run")
    expect(page.locator("output")).to_have_text("9")

    page.fill("textarea", "1/0")
    page.click("[data-format]")
    expect(page.locator("output")).to_have_text("Formatted with Tinsel.")
    expect(page.locator("textarea")).to_have_value("1 / 0\n")
    page.press("textarea", "Alt+Shift+f")
    expect(page.locator("output")).to_have_text("Already formatted.")
    page.click("[data-undo]")
    expect(page.locator("textarea")).to_have_value("1/0")
    page.fill("textarea", "let =")
    page.click("[data-format]")
    expect(page.locator("output")).to_contain_text("1:5: Did not expect `=` here.")
    expect(page.locator("textarea")).to_have_value("let =")
    expect(page.locator("[data-undo]")).to_be_hidden()

    page.click("[data-check]")
    expect(page.locator("[data-diagnostics] button")).to_contain_text("1:5")
    expect(page.locator("textarea")).to_have_value("let =")
    page.click("[data-diagnostics] button")
    assert page.eval_on_selector("textarea", "el => el.selectionStart") == 4
    program = 'let double = |Integer(x)| x * 2\nputs(double(21))'
    page.fill("textarea", program)
    expect(page.locator("[data-analysis]")).to_be_hidden()
    page.press("textarea", "Control+Shift+Enter")
    expect(page.locator("output")).to_have_text("No diagnostics.")
    expect(page.locator("[data-types]")).to_contain_text("double")
    expect(page.locator("textarea")).to_have_value(program)
    page.fill("textarea", '"🎄" + missing')
    page.click("[data-check]")
    page.locator("[data-diagnostics] button").first.click()
    assert page.eval_on_selector("textarea", "el => el.value.slice(el.selectionStart, el.selectionEnd)") == "missing"

    puzzles = json.loads((HERE / "src/puzzles.json").read_text())
    assert len(puzzles) == 9
    for item in puzzles:
        key = item["name"]
        page.goto(url + "advent-of-code/" + key + "/")
        path = "advent-of-code/" + key + ".santa"
        assert (OUT / path).read_bytes() == (HERE.parent / "examples" / path).read_bytes()
        assert page.locator("[data-solution] code").text_content() == (OUT / path).read_text().strip()
        assert page.locator('article a[href*="#example="]').count() == (key != "monkeys")
        assert page.locator("article .pair").count() == 0
    page.goto(url + "advent-of-code/calories/")
    page.click('article a[href*="#example="]')
    source = page.input_value("textarea")
    page.fill("textarea", "   " + source)
    page.click("[data-format]")
    expect(page.locator("textarea")).to_have_value(source + "\n")
    page.click("[data-test]")
    expect(page.locator("output")).to_contain_text("Test 1 passed")
    page.click("[data-reset]")
    expect(page.locator("[data-undo]")).to_be_hidden()

    page.goto(url + "benchmarks/")
    expect(page.locator("#candidate tbody tr")).to_have_count(len(DESKTOP))
    viewport = page.viewport_size
    page.set_viewport_size({"width": 320, "height": 800})
    assert page.locator("#candidate tbody a").evaluate_all(
        "(names) => names.every(a => a.getClientRects().length === 1)")
    page.set_viewport_size(viewport)
    expect(page.locator(".engine-results tbody tr")).to_have_count(len(ENGINES))
    series = page.locator("[data-series] b")
    expect(series).to_have_count(len(ENGINES) + 1)
    for key in ENGINES:
        engine = ENGINES[key]
        link = page.locator(f'[data-series="{key}"] a')
        expect(link).to_have_text(engine["name"])
        expect(link).to_have_attribute("href", f"../implementations/{key}/")
    expect(page.locator('[data-series="rudolph_native"] a')).to_have_attribute(
        "href", "../implementations/rudolph/"
    )
    expect(page.locator("#task")).to_contain_text("64008000")
    first_readings = series.all_text_contents()
    page.goto(url + "implementations/")
    for key, reading in zip(ENGINES, first_readings[:-1], strict=True):
        row = page.locator(f'article table tbody tr:has(a[href="{key}/"])').last
        expect(row.locator("td").nth(1)).to_have_text(reading + " ms")
    page.goto(url + "benchmarks/")
    page.click("#readings summary")
    for i in range(5):
        page.select_option("#workload", index=i)
        for size in (0, 1):
            page.select_option("#size", index=size)
            for metric in ("wall", "cpu", "peak"):
                page.select_option("#metric", value=metric)
                expect(page.locator("#chart [data-unit]")).to_have_text("MiB" if metric == "peak" else "ms")
                runs = page.locator("#readings tbody tr")
                expect(runs).to_have_count(len(ENGINES) + 1)
                for j, row in enumerate(runs.all()):
                    trials = row.locator("td").all_text_contents()[1:]
                    assert len(trials) == 3
                    ordered = sorted(trials, key=lambda x: float(x.replace(",", "")))
                    assert series.nth(j).text_content() == ordered[1]
    expect(page.locator("#task")).to_contain_text("Memory Game")
    study = puzzle_study(ENGINES)
    peaks = page.locator(".engine-results tbody tr td:nth-of-type(4)")
    assert peaks.all_text_contents() == [f"{study['summary'][key]['memory']:.1f} MiB" for key in ENGINES]
    page.click("#extra-trials summary")
    rows = page.locator("#extra-trials tbody tr")
    expect(rows).to_have_count(2 * len(ENGINES))
    assert rows.locator("td:nth-of-type(2)").all_text_contents() == [
        case["readings"][engine]["result"] for case in extra_study(ENGINES) for engine in ENGINES
    ]
    expect(page.locator("#outside")).to_contain_text("static review only")
    page.click("#extra-trials summary")
    page.click("#puzzle-browser summary")
    puzzles = page.locator(".puzzle-scroll tbody tr")
    cases = study["cases"]
    expect(puzzles).to_have_count(len(cases))
    columns = 8 if study["has_retries"] else 7
    expect(page.locator(".puzzle-scroll thead th")).to_have_count(columns)
    expect(puzzles.first.locator("th,td")).to_have_count(columns)
    base = f"https://github.com/eddmann/advent-of-code/blob/{revisions()['advent-of-code']}/"
    paths = (OUT / "results/programs.txt").read_text().splitlines()
    assert puzzles.locator("th a").evaluate_all("links => links.map(link => link.href)") == [
        f"{base}{case[3:7]}/santa-lang/{case}.santa" for case in paths
    ]
    for option, missed in [
        ("silver", [p for p in cases if not p["silver"]]),
        ("gold", [p for p in cases if not p["gold"]]),
        ("neither", [p for p in cases if not (p["silver"] or p["gold"])]),
    ]:
        page.select_option("#selection", value=option)
        assert puzzles.locator("th").all_text_contents() == [p["day"] for p in missed]
    for key, summary in zip(ENGINES, page.locator(".engine-results tbody tr").all(), strict=True):
        page.select_option("#puzzle-engine", value=key)
        page.select_option("#selection", value="slow")
        passing, total = map(int, summary.locator("td").last.inner_text().split("/"))
        expect(puzzles).to_have_count(total - passing)
        page.select_option("#selection", value="open")
        missing = [p for p in cases if not p["values"][key]["verified"]]
        expect(page.locator("#puzzle-count")).to_contain_text(f"{len(missing)} of {len(cases)}")
        assert puzzles.locator("th").all_text_contents() == [p["day"] for p in missing]
        for i, case in enumerate(missing):
            values = case["values"][key]
            expect(puzzles.nth(i)).to_contain_text(f"{values['passes']} / 3")
            label = {"wrong": "Wrong answer", "error": "Execution error", "timeout": "Timeout"}
            expect(puzzles.nth(i)).to_contain_text(label[values["outcome"]])
        for status in ("timeout", "error", "wrong"):
            page.select_option("#selection", value=status)
            expected = [p["day"] for p in cases if p["values"][key]["outcome"] == status]
            assert puzzles.locator("th").all_text_contents() == expected
    page.click(".trials:has(#measured) summary")
    measured = page.text_content("#measured")
    page.click("#try-measured")
    expect(page.locator("textarea")).to_have_value(measured)
    page.click(".run")
    expect(page.locator("output")).to_have_text("151")
    for key in ENGINES:
        page.goto(url + "implementations/" + key + "/")
        page.locator("article a[href*='benchmarks/?engine=']").click()
        expect(page.locator("#puzzle-engine")).to_have_value(key)
        expect(page.locator(".puzzle-scroll")).to_be_visible()
    print("Tinsel, playground formatting, nine puzzles and benchmark controls passed")


def check_discovery(page, url):
    page.goto(url + "implementations/")
    page.evaluate("document.fonts.ready")
    names = page.locator(".engine-profiles td:first-child a")
    expect(names).to_have_count(len(DESKTOP))
    for width in (320, 360, 390, 1280):
        page.set_viewport_size({"width": width, "height": 860})
        assert page.evaluate("document.documentElement.scrollWidth<=innerWidth")
        assert names.evaluate_all("(items) => items.every(a => a.getClientRects().length === 1)"), width
    page.keyboard.press("/")
    search = page.get_by_role("searchbox")
    expect(search).to_be_focused()
    for query, target in (("install", "start/"), ("stdlib", "library/"),
                          ("module", "learn/#share-code-between-files"),
                          ("imports", "specification/#section-3-3-file-imports"),
                          ("import", "playground/#project=imports")):
        search.fill(query)
        expect(page.locator(f'#matches a[href$="{target}"]')).to_have_count(1)
    page.keyboard.press("ArrowDown")
    expect(page.locator("#matches a").first).to_be_focused()
    page.keyboard.press("ArrowUp")
    expect(search).to_be_focused()
    page.keyboard.press("Escape")
    expect(page.locator("#finder")).to_be_hidden()
    page.goto(url + "playground/#project=imports")
    tabs = page.get_by_role("group", name="Project files")
    tabs.get_by_role("button", name="main.santa").focus()
    page.keyboard.press("ArrowRight")
    expect(tabs.get_by_role("button", name="math.santa")).to_be_focused()
    page.keyboard.press("Enter")
    expect(page.get_by_role("textbox", name="Santa source code · math.santa")).to_be_focused()
    page.keyboard.press("Control+Enter")
    expect(page.get_by_role("status", name="Santa output")).to_have_text("42")
    page.goto(url + "inside/interpreter/calculator/")
    expect(page.locator("#project-run")).to_be_enabled()
    page.locator("#project-run").press("Enter")
    expect(page.get_by_role("status", name="Project output")).to_have_text("13")


def browser_test(url):
    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=os.getenv("CHROMIUM"))
        page = browser.new_page()
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.set_default_timeout(60000)
        expect.set_options(timeout=15000)
        check_discovery(page, url)
        for width in [375, 1280]:
            page.set_viewport_size({"width": width, "height": 900})
            for document in sorted(OUT.rglob("*.html")):
                path = document.relative_to(OUT).as_posix().removesuffix("index.html")
                page.goto(url + path)
                page.evaluate("document.fonts.ready")
                assert page.locator("main h1").count() == 1, path
                assert page.locator("a.skip").get_attribute("href") == "#main", path
                assert page.evaluate(
                    "document.documentElement.scrollWidth<=innerWidth"
                ), (width, path)
            if width == 375:
                page.goto(url + "playground/#example=double.santa")
                page.click("[data-bytecode]")
                expect(page.locator("[data-bytecode-help]")).to_be_visible()
                assert page.locator(".run").bounding_box()["height"] < 50
                assert page.locator(".readout").bounding_box()["width"] > 270
                page.goto(url + "specification/")
                page.locator(".jump-menu summary").press("Enter")
                page.locator('.jump-menu a[href="#s10"]').press("Enter")
                expect(page.locator(".jump-menu nav")).to_be_hidden()
                expect(page.locator("#s10")).to_be_in_viewport()
        page.goto(url + "library/#fn-first")
        page.select_option("#function-kind", value="Service")
        expect(page.locator(".fn:visible")).to_have_count(11)
        page.fill("#filter", "flat_map")
        expect(page.locator("#function-count")).to_have_text("No matching functions.")
        page.fill("#filter", "")
        page.select_option("#function-kind", value="Santa")
        expect(page.locator(".fn:visible")).to_have_count(72)
        expect(page.locator("[data-definition]")).to_have_count(72)
        page.locator('#fn-first a[href="#fn-take"]').press("Enter")
        expect(page.locator("#fn-take")).to_have_attribute("open", "")
        expect(page.locator("#function-kind")).to_have_value("")
        page.set_viewport_size({"width": 360, "height": 800})
        page.goto(url + "library/#fn-into")
        expect(page.locator("#fn-into [data-definition]")).to_be_visible()
        assert page.locator("#fn-into pre").evaluate_all(
            "(blocks) => blocks.every(b => b.scrollWidth <= b.clientWidth)"
        )
        page.set_viewport_size({"width": 1366, "height": 900})
        page.goto(url + "playground/#code=21%20%2A%202")
        expect(page.locator("option:checked")).to_have_text("Custom snippet")
        expect(page.locator("output")).to_have_text("Ready to run")
        page.fill("textarea", "0")
        page.click("[data-reset]")
        expect(page.locator("textarea")).to_have_value("21 * 2")
        page.press("textarea", "Control+Enter")
        expect(page.locator("output")).to_have_text("42")
        expect(page.locator("optgroup")).to_have_count(3)
        check_artwork(page, url)
        check_guides(page, url)
        check_reference(page, url)
        check_compiler(page, url)
        check_course(page, url)
        check_inside(page, url)
        page.goto(url)
        page.fill("textarea", "6 * 7")
        page.click(".run")
        expect(page.locator("output")).to_have_text("42")
        page.click("#theme")
        page.click("#search")
        page.fill("#finder input", "flat_map")
        page.press("#finder input", "Enter")
        expect(page.locator("#fn-flat_map")).to_have_attribute("open", "")
        expect(page.locator("html")).to_have_attribute("data-theme", "dark")
        assert page.locator(".fn").count() == 83
        page.fill("#filter", "memoize")
        expect(page.locator(".fn:visible")).to_have_count(1)
        page.click("#fn-memoize summary")
        page.click("#fn-memoize .try")
        expect(page.locator("textarea")).to_have_value(
            "let f = memoize(|x| x+1); f(4)  // 5"
        )
        page.click(".run")
        expect(page.locator("output")).to_have_text("5")
        page.click("[data-bytecode]")
        expect(page.locator("output")).to_contain_text("prototype 0")
        expect(page.locator("[data-bytecode-help]")).to_be_visible()
        page.select_option("select", label="floors.santa")
        page.click("[data-test]")
        expect(page.locator("output")).to_have_text("Test 1 passed")
        page.fill("textarea", "42 / 0")
        page.press("textarea", "Control+Enter")
        expect(page.locator("output")).to_contain_text("ZeroDivision")
        page.click("[data-reset]")
        expect(page.locator("textarea")).to_have_value(
            (HERE.parent / "examples/advent-of-code/floors.santa").read_text().strip()
        )
        page.goto(url + "advent-of-code/")
        links = page.locator('.puzzles a').evaluate_all("(links) => links.map(link => link.href)")
        assert len(links) == 9
        for puzzle in links:
            page.goto(puzzle)
            run = page.locator('article a[href*="#example="]')
            if not run.count():
                assert puzzle.endswith("/monkeys/")
                continue
            run.click()
            name = parse_qs(urlparse(page.url).fragment)["example"][0]
            source = (HERE.parent / "examples/advent-of-code" / name).read_text()
            expect(page.locator("textarea")).to_have_value(source.strip())
            page.click("[data-test]")
            expected = " ".join(
                f"Test {i + 1} passed" for i in range(source.count("test: {"))
            )
            expect(page.locator("output")).to_have_text(expected, timeout=10000)
        # Run all published examples through the browser VM, including generated ones.
        page.goto(url + "library/")
        # Examples are listed in reading order. The library renders each
        # conformance answer in a comment, alongside the Santa definitions.
        expected_outputs = {
            "start/": [],
            "learn/": [
                "42", "18", "42", "[2, 5]", '["é·🇬🇧·!", [[3, 1], [2]]]',
                '[["Ada", 14], ["Jo", 6]]', "220", "[0, 1, 1, 2, 3, 5, 8, 13]",
                "21", "34",
            ],
            "advent-of-code/": ["-1"],
            "philosophy/": ["0", "[1, 4, [9]]"],
            **{f"implementations/{name}/": ["42"] for name in DESKTOP},
            "implementations/vixen/": ["42", "42"],
        }
        selector = "article pre:has(+ a.try) code"
        definitions = page.locator(selector + "[data-definition]").all_text_contents()
        examples = page.locator(selector + ":not([data-definition])").all_text_contents()
        assert len(definitions) == 72 and len(examples) == 83
        cases = [(source, "<Function>") for source in definitions]
        for source in examples:
            _, sep, expected = source.rstrip().rpartition("  // ")
            assert sep and expected, source
            cases.append((source, expected))
        for path, answers in expected_outputs.items():
            page.goto(url + path)
            sources = page.locator(selector).all_text_contents()
            assert len(sources) == len(answers), (path, len(sources), len(answers))
            cases.extend(zip(sources, answers))
        labs, overrides = exercises()
        labs.extend(lab for topics in overrides.values() for lab in topics.values())
        for lab in labs:
            cases.extend((src, expected) for _, src, expected in lab["samples"])
        for rel, answer in json.loads((HERE.parent / "examples/answers.json").read_text()).items():
            if isinstance(answer, str):
                cases.append(((HERE.parent / "examples" / rel).read_text(), answer))
        failed = page.evaluate(
            """async sources => {
          const {instance:{exports:vm}}=await WebAssembly.instantiate(await (await fetch(document.body.dataset.root+'dancer.wasm')).arrayBuffer(),{santa:{print(){}}});
          const failed=[];
          for(const [src, expected] of sources){
            const bytes=new TextEncoder().encode(src), p=vm.alloc(bytes.length);
            new Uint8Array(vm.memory.buffer,p,bytes.length).set(bytes);
            const r=vm.evaluate(p,bytes.length,0);
            const result=JSON.parse(new TextDecoder().decode(new Uint8Array(vm.memory.buffer,r,vm.result_len())));
            if(!result.ok || result.output.trimEnd()!==expected)failed.push([src,result.output,expected]);
          }
          return failed;
        }""",
            cases,
        )
        assert not failed, failed
        assert not errors, errors
        print(
            "Layout, search, theme, execution, bytecode, diagnostics, Runner and",
            len(cases),
            "examples passed",
        )
        browser.close()


if __name__ == "__main__":
    links()
    handler = functools.partial(Quiet, directory=str(HERE))
    with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            browser_test(f"http://127.0.0.1:{server.server_port}/dist/")
        finally:
            server.shutdown()
