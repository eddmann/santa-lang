"""Adapt the shared semantic fixtures. Translation itself runs in Santa."""
import json
from pathlib import Path

import adapter
import bundle

LIBRARY = Path(__file__).resolve().parents[1] / "stdlib" / "standard.sleigh"

# A Sleigh test section always contains a block. These exercise the Santa-only
# distinction between a direct block and a single grouped expression.
EXPRESSION_TESTS = {
    "audit.groupedTest", "audit.skippedGroup", "messages.sectionBlock",
    "messages.sectionMarkBlock", "sections.run_testExpression",
    "sections.test_testExpression",
}


def prepared(host):
    script = bundle.package("sleigh") + '\ninterpreter_sleigh["sleigh_tree"](false,read("/dev/stdin"))'
    doc = adapter.execute(host, script, LIBRARY.read_bytes(), timeout=60)
    if doc["type"] != "script":
        raise ValueError(doc)
    return doc["value"]


def commands(mode, host, interpreter):
    src = interpreter + """
let #{use_files, set_diagnostics, connect, run_santa} = interpreter_sleighapi
"""
    if mode == "source":
        # Exercise the Sleigh evaluator and library on the original Santa trees.
        return {(): adapter.driver(src, action="run_santa(" + prepared(host) + ",program)")}
    src += "let #{interpret, runner} = connect(nil)\n"
    if mode == "core":
        return {(): adapter.driver(src, action="interpret(#{},program)")}
    return {
        flags: adapter.driver(src + bundle.runner(), action=(
            'runner_json(run_sections(runner,program,'
            f'{"true" if flags else "false"},{"true" if "-s" in flags else "false"}))'))
        for flags in [(), ("-t",), ("-t", "-s")]
    }


def exclusion(case):
    if case["id"] in EXPRESSION_TESTS:
        return "Santa test block syntax"
    if case["expect"].get("error") == "Syntax" and len(case.get("location", [])) != 3:
        return "Santa reader rejection"
    return None


def translate(host, cases, timeout):
    # Feed guest text only as data. Never substitute it into a launch script.
    separator = "\x1e"
    script = bundle.package("sleighprint") + (
        '\nmap(interpreter_sleighprint["translate"],split("' + separator + '",read("/dev/stdin")))')
    excluded = {}
    pending = []
    converted = []
    for case in cases:
        if reason := exclusion(case):
            excluded[case["id"]] = reason
        elif case.get("static") and case["expect"].get("error") == "Numeric":
            # Signed numeric atoms share their spelling. Exercise the Sleigh reader directly.
            converted.append(case)
        else:
            pending.append(case)

    for start in range(0, len(pending), 64):
        group = pending[start:start+64]
        if any(separator in c["source"] for c in group):
            raise ValueError("fixture contains record separator")
        text = separator.join(c["source"] for c in group)
        result = adapter.execute(host, script, text.encode(), timeout)
        if result["type"] != "script":
            raise ValueError((group[0]["id"], result))
        sources = json.loads(result["value"], strict=False)
        for original, source in zip(group, sources, strict=True):
            case = dict(original, source=source)
            case["trace_sleigh"] = any(k in original for k in ("location", "sites"))
            # The translated text has different coordinates. protocol.compare
            # still checks bounds, file identity, frame names and error codes.
            # Preserve exact positions within imported, unmodified .santa files.
            if len(case.get("location", [])) != 3:
                case.pop("location", None)
            case.pop("sites", None)
            converted.append(case)
    return converted, excluded
