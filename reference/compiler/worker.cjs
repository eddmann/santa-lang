// Persistent test worker. The Wasm compiler code and compiled library text
// are shared. Every compilation and program execution gets a fresh instance.
"use strict";
const fs = require("node:fs");
const readline = require("node:readline");
const { assemble, emit, execute, prepare, runtime } = require("./host.cjs");
const compiler = new WebAssembly.Module(fs.readFileSync(process.argv[2]));
const sourceMode = process.argv[3] === "source";
const library = prepare(compiler, sourceMode && process.env.SANTA_CONFORMANCE_LIBRARY
  ? fs.readFileSync(process.env.SANTA_CONFORMANCE_LIBRARY, "utf8") : undefined);
const template = runtime(sourceMode);

function observe({ source, files, sections, flags = [] }) {
  const project = { entry: "case.santa", files: { ...files, "case.santa": source }, sections };
  let fragment;
  try {
    fragment = emit(compiler, project, library);
  } catch (error) {
    if (error.type === "error") return { status: 2, out: JSON.stringify(error) };
    throw error;
  }
  const module = new WebAssembly.Module(assemble(template, fragment));
  let out = "";
  const status = execute(module, { format: "json", test: flags.includes("-t"), slow: flags.includes("-s") },
    text => { out += text; });
  return { status, out };
}

readline.createInterface({ input: process.stdin }).on("line", line => {
  try {
    console.log(JSON.stringify(observe(JSON.parse(line))));
  } catch (error) {
    console.log(JSON.stringify({ failed: String(error.stack || error).slice(0, 1200) }));
  }
});
