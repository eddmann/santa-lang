"""Create a standalone implementer packet from the canonical text and fixtures."""

import html
import json
import os
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

from markdown_it import MarkdownIt
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "language/dist"

CSS = """
* {box-sizing:border-box}
body {margin:auto; max-width: 54rem; padding:2rem; color:#172d32; background:white;
      font: 17px/1.62 system-ui,sans-serif}
h1,h2,h3,h4 {line-height:1.23; break-after:avoid; color:#103b3b}
h1 {font-size:2.5em; letter-spacing:-0.05em; border-top:6px solid #ae3531;padding-top:.65em}
h2 {border-bottom:1px solid #93b7ad; padding-bottom:.35em; margin-top:2em}
h3 {margin-top:1.8em; color:#12605a}
h4 {margin:1.6em 0 .4em}
h4+p {margin-top:.35em}
table {border-collapse:collapse; width:100%; break-inside:avoid}
th,td {padding:.45em .65em; vertical-align:top; text-align:left; border-bottom:1px solid #93b7ad}
th {background:#f0f6f4} td:first-child {width:22%;font-weight:600}
p,li {orphans:3;widows:3}
code {font: .89em 'DejaVu Sans Mono',monospace; color:#923425; overflow-wrap:anywhere}
pre {background:#f0f6f4;padding:.95em;white-space:pre-wrap;line-height:1.35;border-left:3px solid #266960}
pre code {color:#173a39}
a {color:#0a655f; text-underline-offset:.18em}
nav {display:grid;gap:6px;grid-template-columns:repeat(auto-fit,minmax(245px,1fr));font-size:.9em}
nav a {text-decoration:none}
.directory {padding:1rem 0;border-top:1px solid #93b7ad;line-height:1.9}
.directory a {white-space:nowrap;font: .85em monospace}
h2,h3,h4 {scroll-margin:1rem}
@media(max-width:550px){body{padding:1rem}nav{grid-template-columns:1fr}}
@page {size:A4;margin:18mm 17mm 20mm}
@media print {
 body {padding:0;max-width:none;font:10.4pt/1.43 'DejaVu Sans',sans-serif}
 h1 {font-size:25pt} h2 {font-size:17pt;margin-top:1.2em} h3 {font-size:13pt}
 h4 {font-size:11pt} pre {font-size:9pt} nav {break-inside:avoid; grid-template-columns:1fr 1fr}
 h2#s10, h2#examples, h2#source {break-before:page}
 pre:not(:has(.language-ebnf)) {break-inside:avoid}
 #examples ~ pre {padding:.48em;margin:.48em 0}
 #source ~ pre {break-inside:auto;padding:1em}
 nav {margin-top:2em;border-top:1px solid #93b7ad;padding-top:1em}
}
"""


def examples():
    data = ROOT / "conformance/stdlib/library.jsonl"
    cases = [json.loads(s) for s in data.read_text(encoding="utf-8").splitlines()]
    rows = [
        "## Library examples",
        "Informative examples from the conformance suite, in alphabetical order. Each comment gives the expected Core display.",
    ]
    for c in sorted(cases, key=lambda c: c["id"]):
        rows.append(f"```santa\n{c['source']}  // {c['expect']['value']}\n```")
    return "\n\n".join(rows)


def render(markdown):
    parser = MarkdownIt("commonmark", {"html": False}).enable("table")
    tokens = parser.parse(markdown)
    toc = []
    functions = {}
    for i, token in enumerate(tokens):
        if token.type != "heading_open":
            continue
        label = tokens[i + 1].content
        if token.tag == "h2":
            if label[0].isdigit():
                key = "s" + label.split(".")[0]
            else:
                key = "source" if label == "Reference source" else "examples"
            toc.append(f'<a href="#{key}">{html.escape(label)}</a>')
        elif token.tag == "h4" and label.startswith("`"):
            name = label[1:].split("(")[0]
            key = "fn-" + name.replace("?", "-predicate")
            functions[name] = f'<a href="#{key}">{html.escape(name)}</a>'
        else:
            continue
        token.attrSet("id", key)
    catalog = json.loads((ROOT / "stdlib/catalog.json").read_text(encoding="utf-8"))
    if functions.keys() != catalog.keys():
        raise ValueError("published index differs from the standard library catalog")
    body = parser.renderer.render(tokens, parser.options, {})
    body = body.replace('<h2 id="s1">', "<nav>" + "".join(toc) + '</nav><h2 id="s1">')
    directory = " · ".join(functions[n] for n in sorted(functions))
    body = body.replace(
        '<h2 id="s9">9. Standard library</h2>',
        '<h2 id="s9">9. Standard library</h2><div class="directory">'
        + directory
        + "</div>",
    )
    return (
        '<!doctype html><html lang="en"><meta charset="utf-8">'
        '<meta name="viewport" content="width=device-width, initial-scale=1">'
        "<title>santa-lang 2.0 · Conformance suite 2.0.0</title>"
        f"<style>{CSS}</style><body>{body}</body></html>"
    )


def export():
    OUT.mkdir(exist_ok=True)
    text = (ROOT / "language/specification.md").read_text(encoding="utf-8")
    # These standalone editions are one directory above the canonical source.
    text = text.replace("](formatting.md#", "](language/formatting.md#")
    for ext in ("txt", "md"):
        (OUT / f"santa-lang-2.0.{ext}").write_text(text, encoding="utf-8")
    reference = (ROOT / "stdlib/standard.santa").read_text(encoding="utf-8")
    appendix = (
        "## Reference source\n\n"
        "This informative listing is the complete standard.santa from this edition. "
        "Section 8.3 lists the public services it uses. The numbered rules govern conformance.\n\n"
        "```santa\n" + reference + "```\n"
    )
    document = render(text + "\n" + examples() + "\n\n" + appendix)
    (OUT / "santa-lang-2.0.html").write_text(document, encoding="utf-8")
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=os.getenv("CHROMIUM"))
        page = browser.new_page()
        page.set_content(document)
        page.pdf(
            path=OUT / "santa-lang-2.0.pdf",
            prefer_css_page_size=True,
            print_background=True,
            display_header_footer=True,
            header_template="<span></span>",
            footer_template='<div style="font:9px sans-serif;margin:auto;color:#31544c">santa-lang 2.0 &nbsp;·&nbsp; Conformance suite 2.0.0 &nbsp; / &nbsp; <span class="pageNumber"></span></div>',
        )
        browser.close()
    paths = [ROOT / "Makefile", ROOT / "LICENSE", ROOT / "implementations/engines.json"]
    for name in ["conformance", "language", "stdlib", "benchmarks", "examples"]:
        paths += [
            p
            for p in (ROOT / name).rglob("*")
            if p.is_file()
            and OUT not in p.parents
            and "__pycache__" not in p.parts
            and p.suffix in {".txt", ".c", ".py", ".jsonl", ".csv", ".md", ".ebnf", ".santa", ".json"}
        ]
    with ZipFile(OUT / "santa-lang-2.0.zip", "w", ZIP_DEFLATED) as archive:
        archive.writestr(
            "README.md",
            """# santa-lang 2.0 · Conformance suite 2.0.0

Start with the [implementer guide](language/README.md). The [standalone specification](language/specification.md) is authoritative. The HTML and PDF editions add an index, executable examples and the full Santa library listing.

- [Grammar](language/grammar.ebnf) and [design guide](language/decisions.md)
- [Writing Santa](language/writing.md) and [Formatting Santa](language/formatting.md)
- [Worked Advent of Code solutions](examples/advent-of-code/README.md)
- [Reference standard library](stdlib/README.md) and [source](stdlib/standard.santa)
- [Conformance instructions](conformance/README.md)
- [Performance regression suite](benchmarks/README.md)

From this directory, run `python3 conformance/run.py --check` and `python3 -m unittest discover -s conformance` with Python 3.10 or later. To generate the Core fixtures without an engine, run `python3 conformance/run.py --profile core --dump > core.jsonl`. To test an implementation, run `python3 conformance/run.py --profile core -- /path/to/adapter`.

This distribution contains the specification, shared library source and test tools. Supply your own interpreter or compiler.
""",
        )
        for path in sorted(paths):
            archive.write(path, path.relative_to(ROOT))
        for ext in ("md", "html", "pdf", "txt"):
            file = OUT / f"santa-lang-2.0.{ext}"
            archive.write(file, file.name)
    print("Wrote", OUT)


if __name__ == "__main__":
    export()
