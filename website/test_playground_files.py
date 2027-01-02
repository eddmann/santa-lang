"""Exercise the playground's files, limits and links under a site subpath."""

import functools
import json
import os
import re
import threading
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlencode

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
    expect(output).to_contain_text("Reset restores the original")
    page.click("[data-reset]")
    expect(editor).to_have_value(original)
    expect(tabs.locator("button")).to_have_count(2)
    page.click(".run")
    expect(output).to_have_text("42")


def stub_worker(page, messages, then=""):
    """Answer like worker.js, to cover engine output that a real run cannot pin down."""
    body = "".join(f"postMessage({json.dumps(m)}); " for m in ({"ready": True}, *messages))
    page.route("**/worker.js", lambda route: route.fulfill(
        content_type="text/javascript", body=f"onmessage = () => {{ {body} {then} }}"))


def link(url, source, **files):
    if files:
        return url + "playground/#" + urlencode({"files": json.dumps({"main.santa": source, **files})})
    return url + "playground/#" + urlencode({"code": source})


def check_wasm(page, url):
    """Compile a linked project without evaluating it and run its downloaded bytes."""
    editor, output = page.locator("textarea"), page.locator("output")
    panel = page.locator("[data-wasm-panel]")
    page.goto(link(url, 'let n = import "./a/b.santa"\nputs("ran")\n[n, read("outside")]',
                   **{"a/b.santa": 'import "../answer.santa"', "answer.santa": "21 * 2",
                      "other.santa": "hidden"}))
    expect(panel).to_be_hidden()
    page.click("[data-wasm]")
    expect(output).to_have_text("Compiled with Dasher. Nothing ran.")
    panel.locator("summary").click()
    expect(panel.locator("[data-linked]")).to_have_text("main.santa, a/b.santa, answer.santa")
    expect(panel.locator("[data-host]")).to_contain_text("io.puts")
    calls = panel.get_by_role("radiogroup")
    expect(calls.get_by_role("radio").first).to_have_accessible_name("call $em_other")
    load = calls.get_by_role("radio", name="call $em_load")
    load.check()
    expect(panel.locator("[data-wasm-detail]")).to_contain_text("linked import")
    load.press("ArrowDown")
    expect(calls.get_by_role("radio", name="call $em_bind")).to_be_checked()
    expect(panel.locator("[data-wasm-detail]")).to_contain_text("let pattern")
    for selector in ("[data-functions]", "[data-entry-size]"):
        assert int(panel.locator(selector).text_content().replace(",", "")) > 0
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    download = panel.locator("[data-download-wasm]")
    with page.expect_download() as event:
        download.click()
    assert event.value.suggested_filename == "main.wasm"
    binary = event.value.path().read_bytes()
    assert binary.startswith(b"\0asm")
    assert int(panel.locator("[data-size]").text_content().replace(",", "").split()[0]) == len(binary)
    # Do not fetch a separate engine to run the compiled program.
    page.route("**/dasher.wasm", lambda route: route.abort())
    panel.locator("[data-start-wasm]").click()
    expect(output).to_have_text("ran\n[42, nil]")
    expect(download).to_be_visible()
    page.unroute("**/dasher.wasm")
    editor.fill('import "../answer.santa"')
    expect(panel).to_be_hidden()
    page.click("[data-wasm]")
    expect(output).to_contain_text("Import error")
    expect(panel).to_be_hidden()


def check_locations(page, url):
    """An error in an imported file names the file and opens it."""
    main = 'let #{f} = import "./lib/a.santa"\nf(0)'
    editor, output = page.locator("textarea"), page.locator("output")
    diagnostics = page.locator("[data-diagnostics] button")
    tabs = page.locator("[data-files]")

    def expect_opened(selected, file="lib/a.santa"):
        diagnostics.click()
        expect(tabs.locator("[aria-pressed=true]")).to_have_text(file)
        assert editor.evaluate("el => el.value.slice(el.selectionStart, el.selectionEnd)") == selected
        expect(diagnostics).to_be_visible()

    page.goto(link(url, main, **{"lib/a.santa": "// halves\n\nlet f = |x| 1 / zero\n#{f}"}))
    page.click("[data-check]")
    expect(diagnostics).to_contain_text("lib/a.santa:3:17")
    expect_opened("zero")
    # Looking at the other file keeps the result. An edit replaces it.
    tabs.get_by_text("main.santa").click()
    expect(diagnostics).to_be_visible()
    editor.press_sequentially(" ")
    expect(diagnostics).to_be_hidden()
    expect(output).to_have_text("Ready to run")

    page.goto(link(url, main, **{"lib/a.santa": "let f: 3\n#{f}"}))
    page.click(".run")
    expect(output).to_contain_text("lib/a.santa")
    expect(diagnostics).to_contain_text("lib/a.santa:1:6")
    expect_opened(":")
    page.goto(link(url, '"🎄"\n 5 / 0'))
    page.click(".run")
    diagnostics.click()
    assert editor.evaluate("el => el.selectionStart") == 8

    for file in ("my file.santa", "my:5:3.santa"):
        page.goto(link(url, f'import "./{file}"', **{"file.santa": "0", file: "\n\n2 + valid?"}))
        for action in ("[data-check]", ".run"):
            page.click(action)
            expect(diagnostics).to_contain_text(f"{file}:3:5")
            expect_opened("valid?", file)

    page.goto(link(url, "missing??0"))
    page.click("[data-check]")
    expect_opened("missing", "main.santa")

    # The last header counts, not what the program printed or the frames below.
    page.goto(link(url, main, **{"lib/a.santa": "\n\nlet f = |x| oops\n#{f}", "a.santa": "1"}))
    source = "\n\n  3 | let f = |x| oops\n                  ^^^^\nUnknown name `oops`.\n"
    header = "Name error in lib/a.santa, line 3, column 13"
    frames = "  in f, lib/a.santa, line 3, column 13\n  in <top-level>, line 2, column 1"
    for message in (header + source + frames, header + "\n\nUnknown name `oops`."):
        stub_worker(page, [{"ok": False, "output": "Type error at line 9, column 9\n\nprinted\n" + message}])
        tabs.get_by_text("main.santa").click()
        page.click(".run")
        expect(output).to_contain_text(message)
        expect(diagnostics).to_contain_text("lib/a.santa:3:13")
        expect_opened("oops")
        page.unroute("**/worker.js")

    # A name that every object inherits is not a file of the project.
    page.goto(link(url, "1.. |> each(|x| x)"))
    stub_worker(page, [{"ok": False, "output": "Type error in toString, line 1, column 1\n\nprinted"}])
    page.click(".run")
    expect(diagnostics).to_contain_text("1:1")
    diagnostics.click()
    expect(tabs.locator("[aria-pressed=true]")).to_have_text("main.santa")
    expect(tabs.locator("button")).to_have_count(1)
    expect(editor).to_have_value("1.. |> each(|x| x)")
    page.unroute("**/worker.js")

    # Formatting can finish or be undone while another file is open.
    page.goto(link(url, "1", **{"b.santa": "2*3"}))
    tabs.get_by_text("b.santa").click()
    page.click("[data-format]")
    expect(editor).to_have_value("2 * 3\n")
    tabs.get_by_text("main.santa").click()
    page.click("[data-undo]")
    expect(tabs.locator("[aria-pressed=true]")).to_have_text("b.santa")
    expect(editor).to_have_value("2*3")


CARET = """el => {
  const node = el.firstChild, [line, marks] = node.data.split("\\n");
  function box(i) {
    const range = document.createRange();
    range.setStart(node, i);
    range.setEnd(node, i + 1);
    return range.getBoundingClientRect();
  }
  const column = marks.indexOf("^");
  const above = box(column), caret = box(line.length + 1 + column), frame = el.getBoundingClientRect();
  return {
    shift: Math.abs(above.left - caret.left), drop: caret.top - above.top, height: caret.height,
    visible: caret.left >= frame.left - 1 && caret.right <= frame.right + 1,
    character: line[column],
  };
}"""


def check_carets(page, url):
    """The caret stays under its character and in view beside a wrapped message."""
    short = '"a" - 1'
    long = 'let words = ["partridge", "pear tree", "turtle dove", "french hen"]; words @ 1'
    for width in (390, 1280):
        page.set_viewport_size({"width": width, "height": 900})
        for path, editor, run, output in (
            ("playground/", "textarea", ".run", "output"),
            ("learn/", "textarea", ".run", "output"),
        ):
            page.goto(url + path)
            for source, character in ((short, "-"), (long, "@")):
                page.locator(editor).fill(source)
                page.locator(run).click()
                excerpt = page.locator(output).locator(".source-line")
                expect(excerpt).to_contain_text(source)
                caret = excerpt.evaluate(CARET)
                where = width, path, caret
                assert caret["character"] == character and caret["shift"] < 0.5, where
                assert 0 < caret["drop"] < 2 * caret["height"] and caret["visible"], where
                assert page.locator(output).evaluate("el => el.scrollHeight - el.clientHeight") < 2, where
                assert page.evaluate("document.documentElement.scrollWidth <= innerWidth"), where

        # The interpreter reports the guest error in its own output panel.
        # Long diagnostics must remain inside this panel on narrow screens.
        page.goto(url + "inside/interpreter/")
        page.fill("[data-guest]", long)
        page.click("[data-action=run]")
        expect(page.locator("[data-result].failed")).to_be_visible()
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")


def check_limits(page, url):
    """Large output, exhausted memory and slow downloads leave a usable page."""
    editor, output = page.locator("textarea"), page.locator("output")
    page.goto(link(url, "1..=300000 |> each(|n| puts(n)); 1 / 0"))
    page.click(".run")
    expect(output).to_contain_text("Output shortened.")
    text = output.text_content()
    assert len(text) < 100000 and text.count("\n") < 2000, len(text)
    assert "\n1\n2\n" in text and "\n299999\n300000\n" in text
    expect(output).to_contain_text("ZeroDivision")
    editor.fill("list(1..200000)")
    page.click(".run")
    expect(output).to_contain_text("199999]")
    assert len(output.text_content()) < 100000

    editor.fill("1.. |> sum")
    page.click(".run")
    expect(output).to_have_text("Resource: browser allocation limit reached. Try a smaller input.")
    # Deep values and runaway recursion stay within the browser's stack.
    editor.fill('size("" + fold([], |t, _| [t], 0..100000))')
    page.click(".run")
    expect(output).to_have_text("200002")
    editor.fill('puts("before"); let f = |n| 1 + f(n + 1); f(0)')
    page.click(".run")
    expect(output).to_contain_text("before\nResource error at line 1, column 33")

    editor.fill('puts("before"); 1.. |> sum')
    page.click(".run")
    expect(output).to_contain_text("before\nResource: browser allocation limit")
    editor.fill('puts("before"); 1.. |> each(|x| x)')
    page.click(".run")
    expect(output).to_have_text("before\nStopped after 8 seconds. Try a smaller input.")

    # A pasted input is not coloured, so typing in it stays quick.
    def paste(text):
        editor.evaluate("(el, text) => { el.value = text; el.dispatchEvent(new Event('input')); }", text)
        return editor.evaluate("el => getComputedStyle(el).webkitTextFillColor")

    layer = page.locator(".source pre")
    assert paste('let text = "' + "12 34\n" * 20000 + '"') == "rgb(242, 245, 249)"
    assert layer.text_content() == ""
    assert paste('let text = "12 34"') == "rgba(0, 0, 0, 0)"
    expect(layer.locator(".string")).to_have_count(1)

    # The first eight seconds of a slow download do not count.
    held = []
    page.route("**/dasher.wasm", lambda route: held.append(route))
    page.clock.install()
    editor.fill('puts("start"); 6 * 7')
    page.click(".run")
    while not held:
        page.wait_for_timeout(20)
    page.clock.fast_forward(60000)
    expect(output).to_have_text("Running…")
    held.pop().continue_()
    expect(output).to_have_text("start\n42")
    page.unroute("**/dasher.wasm")
    page.route("**/dasher.wasm", lambda route: route.abort())
    page.click(".run")
    expect(output).to_contain_text("Could not load dasher.wasm")
    page.unroute("**/dasher.wasm")

    # What a program printed survives a timeout, Stop and a trap.
    for ending, finish, reason in (
        ([], lambda: page.clock.fast_forward(9000), "Stopped after 8 seconds. Try a smaller input."),
        ([], lambda: page.click(".run"), "Stopped"),
        ([{"stopped": "Resource: out of memory."}], lambda: None, "Resource: out of memory."),
    ):
        stub_worker(page, [{"print": "one"}, {"print": "two"}, *ending], "console.log('sent')")
        with page.expect_event("console"):
            page.click(".run")
        page.wait_for_function("() => true")
        finish()
        expect(output).to_have_text(f"one\ntwo\n{reason}")
        page.unroute("**/worker.js")


def check_drafts(page, url):
    """The skip link, a reload and the Back button all keep the program."""
    editor, output = page.locator("textarea"), page.locator("output")
    page.goto(link(url, "6 * 7"))
    editor.fill("6 * 7 + 1")
    page.locator(".skip").focus()
    page.keyboard.press("Enter")
    expect(page.locator("#main")).to_be_focused()
    expect(editor).to_have_value("6 * 7 + 1")
    page.evaluate("location.hash = 'main'")
    expect(editor).to_have_value("6 * 7 + 1")

    page.goto(url + "playground/#example=double.santa")
    original = editor.input_value()
    editor.fill("// mine\n" + original)
    page.click('a[href="#project=imports"]')
    expect(page.locator("[data-files] button")).to_have_count(2)
    page.locator("[data-files]").get_by_text("math.santa").click()
    editor.fill("let double = _ * 3\n#{double}")
    page.go_back()
    expect(editor).to_have_value("// mine\n" + original)
    expect(output).to_contain_text("Reset restores the original")
    page.reload()
    expect(editor).to_have_value("// mine\n" + original)
    page.select_option("select", label="File imports")
    page.click(".run")
    expect(output).to_have_text("63")
    page.click("[data-reset]")
    page.select_option("select", label="double.santa")
    page.click("[data-reset]")
    page.reload()
    expect(editor).to_have_value(original)
    expect(output).not_to_contain_text("Reset")
    page.select_option("select", label="File imports")
    page.click(".run")
    expect(output).to_have_text("42")

    share = page.locator("[data-share]")
    label = share.inner_html()
    share.click()
    expect(share).to_have_text("Copied!")
    share.click()
    page.wait_for_timeout(1500)
    assert share.inner_html() == label

    page.goto(url + "playground/#example=tree.santa&size=7")
    expect(editor).to_have_value(re.compile("^let height = 7"))
    resized = editor.input_value()
    editor.fill("42")
    page.reload()
    expect(editor).to_have_value("42")
    page.click("[data-reset]")
    expect(editor).to_have_value(resized)
    expect(output).to_contain_text("*************")
    page.reload()
    expect(editor).to_have_value(resized)
    expect(output).not_to_contain_text("Reset")
    page.select_option("select", label="double.santa")
    expect(editor).to_have_value(original)

    page.goto(url + "404.html")
    address = page.url
    page.keyboard.press("Tab")
    expect(page.locator(".skip")).to_be_focused()
    page.keyboard.press("Enter")
    expect(page.locator("#main")).to_be_focused()
    assert page.url == address


CONTRAST = """elements => {
  const context = document.createElement("canvas").getContext("2d", {willReadFrequently: true});
  function light(colour) {
    context.fillStyle = colour;
    context.fillRect(0, 0, 1, 1);
    const [r, g, b] = [...context.getImageData(0, 0, 1, 1).data].map(c => c / 255)
      .map(c => c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }
  return elements.map(el => {
    const style = getComputedStyle(el);
    const [low, high] = [light(style.color), light(style.backgroundColor)].sort((a, b) => a - b);
    return (high + 0.05) / (low + 0.05);
  });
}"""


def check_accessibility(page, url):
    for path, selector in (("", ".cta.primary"), ("learn/", ".run")):
        page.goto(url + path)
        for theme in ("light", "dark"):
            page.evaluate("theme => document.documentElement.dataset.theme = theme", theme)
            page.wait_for_timeout(300)
            ratios = page.locator(selector).evaluate_all(CONTRAST)
            assert len(ratios) == 1 and min(ratios) >= 4.5, (theme, ratios)
    expect(page.locator(".prompt")).not_to_have_attribute("aria-label", "Output")
    page.goto(url + "advent-of-code/floors/")
    expect(page.locator("[data-solution] pre")).to_have_attribute("tabindex", "0")


def check_sleigh(page, url):
    """Exercise both compiler passes through the real worker on a subpath."""
    editor, output = page.locator("textarea"), page.locator("output")
    preview = page.locator("[data-generated]")
    santa = page.locator('[data-dialect="santa"]')
    sleigh = page.locator('[data-dialect="sleigh"]')
    page.goto(url + "learn/")
    page.keyboard.press("/")
    page.get_by_role("searchbox").fill("Sleigh")
    expect(page.locator('#matches a[href$="inside/sleigh/"]')).to_have_count(1)
    page.locator('#matches a[href$="learn/sleigh/"]').click()
    page.get_by_role("link", name="Try double.sleigh in playground").click()
    expect(sleigh).to_have_attribute("aria-pressed", "true")
    expect(editor).to_have_accessible_name("Sleigh source code")
    for name, answer in [
        ("double", "42"), ("unpack", "[8, [8, 13]]"), ("pipeline", "42"),
        ("squares", "220"), ("twice", "[3, 2]"), ("once", "[2, 1]"),
        ("hygiene", "42"), ("calories", "Part 1: 24000 Part 2: 45000"),
        ("dive", "Part 1: 150 Part 2: 900"),
    ]:
        page.select_option("select", label=name + ".sleigh")
        editor.press("Control+Enter")
        expect(output).to_have_text(answer)
    page.click("[data-test]")
    expect(output).to_have_text("Test 1 passed")
    expect(preview).to_contain_text("(let dive")
    expect(preview).not_to_contain_text("(macro")
    page.click('[data-view="1"]')
    expect(preview).to_contain_text("let aim =")
    for control in ("[data-format]", "[data-check]", "[data-bytecode]", "[data-wasm]", ".filebar"):
        expect(page.locator(control)).to_be_hidden()
    page.select_option("select", label="double.sleigh")
    original = editor.input_value()
    draft = '; comment\n(macro twice [x] `(+ ,x ,x))\n(twice 17)'
    editor.fill(draft)
    editor.press("Shift+Alt+f")
    editor.press("Control+Shift+Enter")
    expect(output).to_have_text("Ready to run")
    expect(preview).to_be_hidden()
    page.click('[data-view="0"]')
    expect(preview).to_have_text("(+ 17 17)")
    expect(output).to_contain_text("without running")
    santa.press("Enter")
    expect(editor).to_have_value(re.compile("let double"))
    other = '// handwritten\n21 * 2'
    editor.fill(other)
    sleigh.press("Enter")
    expect(editor).to_have_value(draft)
    page.click("[data-translate]")
    expect(santa).to_have_attribute("aria-pressed", "true")
    expect(editor).to_have_value("((17) + (17))")
    page.click(".run")
    expect(output).to_have_text("34")
    page.select_option("select", label="double.santa")
    expect(editor).to_have_value(other)
    page.click("[data-translate]")
    expect(editor).to_have_value("(* 21 2)")
    page.select_option("select", label="double.sleigh")
    expect(editor).to_have_value(draft)
    page.reload()
    expect(editor).to_have_value(draft)
    page.click("[data-share]")
    expect(page.locator("[data-share]")).to_have_text("Copied!")
    shared = page.evaluate("navigator.clipboard.readText()")
    assert "dialect=sleigh" in shared
    page.click("[data-reset]")
    expect(editor).to_have_value(original)
    santa.click()
    expect(editor).to_have_value(other)
    page.goto(shared)
    expect(editor).to_have_value(draft)
    expect(output).to_have_text("Ready to run")
    editor.fill("(+ 1\n 2")
    page.click(".run")
    expect(output).to_contain_text("Syntax at line 2, column 3")
    page.click("[data-diagnostics] button")
    expect(editor).to_be_focused()
    editor.fill("(/ 1 0)")
    page.click(".run")
    expect(output).to_contain_text("Generated Santa · ZeroDivision")
    expect(page.locator("[data-diagnostics]")).to_be_hidden()
    expect(preview).to_contain_text("((1) / (0))")
    editor.fill('(read "dialects/sleigh/src/sleighcompile.santa")')
    page.click(".run")
    expect(output).to_have_text("nil")
    page.click("[data-reset]")
    expect(editor).to_have_value(draft)
    page.goto(url + "playground/#project=imports")
    expect(page.locator("[data-translate]")).to_be_disabled()
    page.locator("[data-files]").get_by_text("math.santa").click()
    editor.fill("let double = _ * 3\n#{double}")
    sleigh.click()
    expect(editor).to_have_value(draft)
    page.reload()
    santa.click()
    expect(page.locator("[data-files] button")).to_have_count(2)
    page.click(".run")
    expect(output).to_have_text("63")
    page.click("[data-reset]")
    page.set_viewport_size({"width": 320, "height": 780})
    page.goto(url + "inside/sleigh/")
    artifact = page.locator("[data-tour-artifact]")
    expect(artifact).to_contain_text('["22", 1, 1, 7]')
    editor.fill("(+ 20\n  22)")
    editor.press("Control+Enter")
    expect(artifact).to_contain_text('["22", 2, 2, 3]')
    for target, answer, fragment in [
        ("quotation", "[0, 1, 2, 3, 4]", "[0 1 (+ 1 1) 3 4]"),
        ("expansion", "[3, 2]", "(+ (next) (next))"),
        ("binding", "[2, 1]", "(let sleigh"),
        ("hygiene", "42", "_value value"),
        ("dive", "Test 1 passed", "(let aim"),
        ("interpreter", "Evaluated by the Sleigh interpreter.", "[41, 1, 42, 2]"),
        ("bootstrap", "Both stages emitted identical Santa.", "let compile_module"),
    ]:
        page.click(f'.tour-steps a[href="#{target}"]')
        expect(page.locator(".tour-steps [aria-current=location]")).to_have_attribute("href", "#" + target)
        expect(output).to_have_text(answer)
        expect(artifact).to_contain_text(fragment)
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    editor.fill(editor.input_value().replace("target", "destination"))
    page.click(".run")
    expect(artifact).to_contain_text("destination")
    stage = artifact.text_content()
    page.get_by_role("button", name="Stage 2 · Santa").click()
    expect(artifact).to_have_text(stage)
    # Stage one compiles this modified function. Calling the resulting
    # compiler on the same source must now give a different result.
    editor.fill(editor.input_value().replace("(render destination tree)", '"changed"'))
    page.click(".run")
    expect(output).to_have_text("The second stage emitted different Santa.")
    expect(artifact).to_have_text("changed")
    page.click("[data-tour-reset]")
    expect(artifact).to_contain_text("let target")
    page.click('.tour-steps a[href="#reader"]')
    expect(editor).to_have_value("(+ 20\n  22)")
    expect(output).to_have_text("Ready to run")
    # Article headings must not replace the active example or lose edits.
    page.click('.tour-steps a[href="#hygiene"]')
    expect(page.locator("#hygiene")).to_be_visible()
    editor.fill("(+ 20 22)")
    page.evaluate("location.hash = 'syntax'")
    expect(page.locator("#syntax")).to_be_in_viewport()
    expect(editor).to_have_value("(+ 20 22)")


def main():
    folder = Path(os.getenv("SANTA_SITE_DIST", Path(__file__).parent / "dist")).resolve()
    handler = functools.partial(Quiet, directory=str(folder.parent))
    with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server, sync_playwright() as pw:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM"))
            errors = []
            expect.set_options(timeout=15000)
            url = f"http://127.0.0.1:{server.server_port}/{folder.name}/"
            for part, width in ((check, 1280), (check_wasm, 375), (check_locations, 1280), (check_carets, 1280), (check_limits, 1280),
                                (check_drafts, 1280), (check_sleigh, 1280), (check_accessibility, 375)):
                page = browser.new_page(permissions=["clipboard-read", "clipboard-write"],
                                        viewport={"width": width, "height": 720})
                page.on("pageerror", lambda e: errors.append(str(e)))
                part(page, url)
                page.close()
            assert not errors, errors
            browser.close()
        finally:
            server.shutdown()
    print("Playground files, error locations, limits, drafts, shared links, Sleigh and accessibility passed")


if __name__ == "__main__":
    main()
