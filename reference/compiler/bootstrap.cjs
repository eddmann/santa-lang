// Start with a desktop engine or a saved compiler. Later generations run in Wasm.
"use strict";
const assert = require("node:assert/strict");
const { createHash } = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const { root, seed, emit, compilerProject, runtime, assemble, prepare } = require("./host.cjs");

const out = path.join(root, "build/wasm");
const seedHost = process.env.SANTA || path.join(root, "implementations/dancer/target/release/santa");
const saved = process.env.WASM_SEED;
const project = compilerProject();
const template = runtime();
fs.mkdirSync(out, { recursive: true });
const staging = fs.mkdtempSync(path.join(out, "stage-"));

try {
  let compiler = saved ? new WebAssembly.Module(fs.readFileSync(saved)) : null;
  let previous;
  for (const name of ["c1", "c2", "c3"]) {
    const fragment = compiler ? emit(compiler, project) : seed(seedHost, project);
    const bytes = assemble(template, fragment, path.join(staging, name));
    const digest = createHash("sha256").update(bytes).digest("hex");
    console.log(name, bytes.length, digest);
    if (previous) {
      assert(bytes.equals(previous), name + " differs from the previous generation");
    }
    compiler = new WebAssembly.Module(bytes);
    previous = bytes;
  }
  // A repeated test run may compile the library once. Prove that this is
  // the same text as compiling it afresh, even for a multi-file program.
  const library = prepare(compiler);
  const cached = emit(compiler, project, library);
  assert(assemble(template, cached).equals(previous), "Precompiled library changed compiler output");
  fs.writeFileSync(path.join(staging, "library.json"), JSON.stringify(library));
  for (const file of fs.readdirSync(staging)) fs.renameSync(path.join(staging, file), path.join(out, file));
  console.log("Three identical generations. Library reuse verified.");
} finally {
  fs.rmSync(staging, { recursive: true, force: true });
}
