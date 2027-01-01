// Run the same Core dump as Dancer against the actual published worker code.
// Reuse the compiled WebAssembly.Module. Each case gets its own instance,
// file map and output buffer, exactly as in the browser.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { createContext, runInContext } from "node:vm";

const [, , directory, dump] = process.argv;
if (!directory || !dump) throw new Error("Usage: node website/test_dasher.mjs website/dist core.jsonl");
const load = name => readFileSync(join(directory, name));

// The worker posts partial output for timeouts. Inspect its complete result
// here. Chromium separately covers fetching, cancellation and file downloads.
const worker = createContext({ WebAssembly, TextDecoder, self: { postMessage() {} } });
for (const filename of ["worker.js", "dasher.js", "dasher-play.js"]) {
  runInContext(load(filename).toString(), worker, { filename });
}
const template = load("dasher.wasm");
const engine = new WebAssembly.Module(template);
const library = JSON.parse(load("dasher.json"));
const cases = readFileSync(dump, "utf8").trim().split("\n");

for (const row of cases) {
  const { id, source, files, expect, message } = JSON.parse(row);
  const project = { entry: "case.santa", files: { ...files, "case.santa": source } };
  const result = worker.dasherPlay("run", project, engine, template, library);
  if (result.stopped) assert.fail(id + ": " + result.stopped);
  if (expect.error) {
    assert.equal(result.ok, false, id);
    const diagnostic = /^(\w+) error (?:at|in .+,) line \d+, column \d+\n\n(?: {2}\d+ \| .*\n +\^+\n)?(.*)/m;
    const [, code, said] = result.output.match(diagnostic) ?? [];
    assert.equal(code, expect.error, id);
    if (message) assert.equal(said, message, id);
  } else {
    assert.equal(result.ok, true, id);
    assert.equal(result.output, expect.value, id);
  }
}
console.log(cases.length, "Core values and error classes checked against the Dasher playground.");
