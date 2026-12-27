"""Exercise the virtual project, including shared URLs, under a site subpath."""

import functools
import os
import threading
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


class Quiet(SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


def check(page, url):
    page.goto(url + "playground/#project=imports")
    editor = page.locator("textarea")
    output = page.locator("output")
    tabs = page.locator("[data-files]")
    main = tabs.get_by_text("main.santa", exact=True)
    math = tabs.get_by_text("math.santa", exact=True)
    expect(main).to_have_attribute("aria-pressed", "true")
    original = editor.input_value()
    assert 'import "./math.santa"' in original
    page.click(".run")
    expect(output).to_have_text("42")
    page.click("[data-bytecode]")
    expect(output).to_contain_text("Import(")

    math.click()
    editor.fill("let double=|n| n*3\n#{double}")
    page.click("[data-format]")
    expect(output).to_have_text("Formatted with Tinsel.")
    expect(editor).to_have_value("let double = |n| n * 3\n#{double}\n")
    page.click("[data-undo]")
    expect(editor).to_have_value("let double=|n| n*3\n#{double}")
    page.click(".run")
    expect(output).to_have_text("63")
    page.click("[data-check]")
    expect(output).to_have_text("No diagnostics.")
    expect(editor).to_have_value(original)

    page.click("[data-add-file]")
    path = page.locator("#new-file input")
    for bad in ("../outside.santa", "main.santa", "data.txt"):
        path.fill(bad)
        path.press("Enter")
        assert not path.evaluate("el => el.validity.valid")
    path.fill("lib/value.santa")
    path.press("Enter")
    expect(editor).to_have_value("")
    editor.fill('let #{double} = import "../math.santa"\ndouble(14)')
    main.click()
    editor.fill('part_one: import "./lib/value.santa"\ntest: { part_one: 42 }')
    page.click("[data-test]")
    expect(output).to_have_text("Test 1 passed")

    page.click("[data-share]")
    expect(page.locator("[data-share]")).to_have_text("Copied!")
    shared = page.evaluate("navigator.clipboard.readText()")
    assert "#files=" in shared
    page.goto(shared)
    expect(output).to_have_text("Ready to run")
    page.set_viewport_size({"width": 375, "height": 850})
    tabs.get_by_text("lib/value.santa", exact=True).click()
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    page.once("dialog", lambda dialog: dialog.accept())
    page.click("[data-remove-file]")
    page.click(".run")
    expect(output).to_contain_text("Import")
    page.click("[data-check]")
    expect(page.locator("[data-diagnostics]")).to_contain_text("value.santa")
    page.click("[data-reset]")
    page.click("[data-test]")
    expect(output).to_have_text("Test 1 passed")
    page.select_option("select", label="File imports")
    expect(editor).to_have_value(original)
    expect(tabs.locator("button")).to_have_count(2)
    page.click(".run")
    expect(output).to_have_text("42")


def main():
    folder = Path(os.getenv("SANTA_SITE_DIST", Path(__file__).parent / "dist")).resolve()
    handler = functools.partial(Quiet, directory=str(folder.parent))
    with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server, sync_playwright() as pw:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"))
            page = browser.new_page(permissions=["clipboard-read", "clipboard-write"])
            errors = []
            page.on("pageerror", lambda e: errors.append(str(e)))
            expect.set_options(timeout=15000)
            check(page, f"http://127.0.0.1:{server.server_port}/{folder.name}/")
            assert not errors, errors
            browser.close()
        finally:
            server.shutdown()
    print("Playground files, imports, Tinsel, Runner, shared links and reset passed")


if __name__ == "__main__":
    main()
