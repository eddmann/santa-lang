"""Create a standalone implementer packet from the canonical text and fixtures."""

import html
import json
import os
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

from markdown_it import MarkdownIt
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "spec/dist"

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
p,li {orphans:3;widows:3}
code {font: .89em 'DejaVu Sans Mono',monospace; color:#923425; overflow-wrap:anywhere}
pre {background:#f0f6f4;padding:.95em;white-space:pre-wrap;line-height:1.35;border-left:3px solid #266960}
pre code {color:#173a39}
a {color:#0a655f; text-underline-offset:.18em}
nav {display:grid;gap:6px;grid-template-columns:repeat(auto-fit,minmax(245px,1fr));font-size:.9em}
nav a {text-decoration:none}
@page {size:A4;margin:18mm 17mm 20mm}
@media print {
 body {padding:0;max-width:none;font:10.4pt/1.43 'DejaVu Sans',sans-serif}
 h1 {font-size:25pt} h2 {font-size:17pt;margin-top:1.2em} h3 {font-size:13pt}
 h4 {font-size:11pt} pre {font-size:9pt} nav {break-before:page; break-inside:avoid; grid-template-columns:1fr 1fr}
 h2#s10, h2#examples {break-before:page}
 pre:not(:has(.language-ebnf)) {break-inside:avoid}
}
"""


def examples():
    data = ROOT / "conformance/cases/library.jsonl"
    cases = [json.loads(s) for s in data.read_text(encoding="utf-8").splitlines()]
    rows = [
        "## Library examples",
        "Informative examples from the conformance suite, in alphabetical order. Each comment gives the expected Core display.",
    ]
    for c in sorted(cases, key=lambda c: c["id"]):
        rows.append(f"```santa\n{c['source']}  // {c['expect']['value']}\n```")
    return "\n\n".join(rows)


def render(markdown):
    parser = MarkdownIt("commonmark", {"html": False})
    tokens = parser.parse(markdown)
    toc = []
    for i, token in enumerate(tokens):
        if token.type != "heading_open":
            continue
        label = tokens[i + 1].content
        if token.tag == "h2":
            key = "s" + label.split(".")[0] if label[0].isdigit() else "examples"
            toc.append(f'<a href="#{key}">{html.escape(label)}</a>')
        elif token.tag == "h4":
            key = "fn-" + label[1:].split("(")[0].replace("?", "-predicate")
        else:
            continue
        token.attrSet("id", key)
    body = parser.renderer.render(tokens, parser.options, {})
    body = body.replace('<h2 id="s1">', "<nav>" + "".join(toc) + '</nav><h2 id="s1">')
    return (
        '<!doctype html><html lang="en"><meta charset="utf-8">'
        '<meta name="viewport" content="width=device-width, initial-scale=1">'
        "<title>santa-lang 2.0 · Release candidate 1 · Revised</title>"
        f"<style>{CSS}</style><body>{body}</body></html>"
    )


def export():
    OUT.mkdir(exist_ok=True)
    text = (ROOT / "docs/lang.txt").read_text(encoding="utf-8")
    for ext in ("txt", "md"):
        (OUT / f"santa-lang-2.0-rc1.{ext}").write_text(text, encoding="utf-8")
    document = render(text + "\n" + examples())
    (OUT / "santa-lang-2.0-rc1.html").write_text(document, encoding="utf-8")
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=os.getenv("CHROMIUM"))
        page = browser.new_page()
        page.set_content(document)
        page.pdf(
            path=OUT / "santa-lang-2.0-rc1.pdf",
            prefer_css_page_size=True,
            print_background=True,
            display_header_footer=True,
            header_template="<span></span>",
            footer_template='<div style="font:9px sans-serif;margin:auto;color:#31544c">santa-lang 2.0 &nbsp;·&nbsp; Release candidate 1 · Revised &nbsp; / &nbsp; <span class="pageNumber"></span></div>',
        )
        browser.close()
    paths = [ROOT / "Makefile", ROOT / "docs/lang.txt"]
    for name in ["conformance", "spec", "stdlib"]:
        paths += [
            p
            for p in (ROOT / name).rglob("*")
            if p.is_file()
            and OUT not in p.parents
            and ROOT / "spec/1.0" not in p.parents
            and "__pycache__" not in p.parts
            and p.suffix in {".txt", ".py", ".jsonl", ".md", ".ebnf", ".santa", ".json"}
        ]
    with ZipFile(OUT / "santa-lang-2.0-rc1.zip", "w", ZIP_DEFLATED) as archive:
        archive.writestr(
            "README.md",
            """# santa-lang 2.0 · Revised RC1

Start with the [implementer guide](spec/README.md). The [standalone specification](docs/lang.txt) is authoritative. The HTML and PDF editions add an index and library examples.

- [Grammar](spec/grammar.ebnf) and [decisions](spec/decisions.md)
- [Reference standard library](stdlib/README.md) and [source](stdlib/standard.santa)
- [Conformance instructions](conformance/README.md)

From this directory, run `python3 conformance/run.py --check` and `python3 -m unittest discover -s conformance` with Python 3.10 or later. To generate the Core fixtures without an engine, run `python3 conformance/run.py --profile core --dump > core.jsonl`. To test an implementation, run `python3 conformance/run.py --profile core -- /path/to/adapter`.

This distribution contains the specification, shared library source and test tools. Supply your own interpreter or compiler.
""",
        )
        for path in sorted(paths):
            archive.write(path, path.relative_to(ROOT))
        for ext in ("md", "html", "pdf", "txt"):
            file = OUT / f"santa-lang-2.0-rc1.{ext}"
            archive.write(file, file.name)
    print("Wrote", OUT)


if __name__ == "__main__":
    export()
