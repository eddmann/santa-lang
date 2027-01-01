// The conformance harness checks source behavior. This complementary pass
// checks the compiler against that execution, with no resolver after emission.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const Dasher = require("../host/bridge.js");
const build = path.resolve(__dirname, "../build");
const template = fs.readFileSync(path.join(build, "dasher.wasm"));
const mod = new WebAssembly.Module(template);
const standard = fs.readFileSync(path.join(build, "standard.santa"), "utf8");
const signatures = fs.readFileSync(path.join(build, "arguments.txt"), "utf8");

function observe(runner, flags, events) {
  const results = [];
  try {
    const tests = flags.includes("-t");
    const entry = runner.entry;
    for (const fixture of tests ? entry.tests : [null]) {
      if (fixture?.slow && !flags.includes("-s")) continue;
      const env = runner.setup(fixture);
      const parts = ["part_one", "part_two"].filter((p) => p in (fixture || entry));
      if (!tests && !parts.length) results.push(runner.display(env.result));
      for (const key of parts) results.push(tests ? env.assert(key) : runner.display(env.part(key)));
    }
  } catch (e) {
    if (e.type !== "error") throw e;
    results.push(e);
  }
  return { results, events };
}

function compare(c, optimized) {
  const events = [];
  const engine = Dasher(mod, {
    signatures,
    puts: (s) => events.push(s),
    source(from, relative) {
      const label = path.posix.normalize(path.posix.join(path.posix.dirname(from), relative));
      if (Object.hasOwn(c.files || {}, label)) return { path: label, source: c.files[label] };
    },
  });
  try {
    engine.compile(c.source.replace(/^\uFEFF/, ""), standard, !!c.core_only, optimized);
  } catch (e) {
    if (e.type !== "error") throw e;
    assert.equal(e.code, c.expect.error);
    if (c.message) assert.equal(e.message, c.message);
    if (c.location) assert.deepEqual([e.location.line, e.location.column], c.location.slice(0, 2));
    return false;
  }
  const bytes = engine.emit(template);
  const actualEvents = [];
  const artifact = Dasher(bytes, {
    signatures,
    puts: (s) => actualEvents.push(s),
    source() {
      throw Error("Emitted program attempted to link a source file");
    },
  }).start();
  assert.deepEqual(
    observe(artifact, c.flags || [], actualEvents),
    observe(engine, c.flags || [], events),
  );
  return true;
}

let programs = 0,
  rejected = 0;
for (const suite of ["core", "runner", "stdlib"]) {
  const dir = path.resolve(__dirname, "../../../conformance", suite);
  for (const file of fs
    .readdirSync(dir)
    .filter((f) => f.endsWith(".jsonl"))
    .sort()) {
    for (const line of fs.readFileSync(path.join(dir, file), "utf8").trim().split("\n")) {
      const c = JSON.parse(line);
      try {
        if (compare(c, (programs + rejected) % 2 === 0)) programs++;
        else rejected++;
      } catch (e) {
        console.error(c.id, e);
        process.exitCode = 1;
      }
    }
  }
}
console.log(programs, "emitted programs compared,", rejected, "static rejections checked.");
