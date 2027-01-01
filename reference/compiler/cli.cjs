// Run a compiled Santa compiler, assemble its output and run the new module.
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const { options, printInfo } = require("../../implementations/dasher/host/main.cjs");
const { decode, printError } = require("../../implementations/dasher/host/cli.cjs");
const { root, emit, runtime, assemble, execute } = require("./host.cjs");

const name = "Compiling Santa";

// The shared decoder marks the first malformed byte after the valid prefix.
// Report it before sending text through the compiler's read() interface.
function source(bytes, file) {
  const text = decode(bytes);
  if (!text.endsWith("\uD800")) return text;
  const lines = text.slice(0, -1).split(/\r\n?|\n/);
  const location = { line: lines.length, column: Array.from(lines.at(-1)).length + 1 };
  if (file) location.file = file;
  const error = new SyntaxError("The program is not valid UTF-8.");
  error.diagnostic = { type: "error", code: "Syntax", message: error.message, location, stack: [] };
  throw error;
}

function main(args, adapter = "santa") {
  const opts = options(adapter, args);
  if (printInfo(opts, name)) return 0;
  const entry = opts.file ? path.resolve(opts.file) : "main.santa";
  const sources = Object.create(null);
  // The Santa linker resolves each import relative to its containing module.
  // Only file inputs have a resolver. Keep the sources for diagnostics.
  function readSource(file) {
    if (!file.endsWith(".santa") || !path.isAbsolute(file)) return null;
    const label = path.relative(path.dirname(entry), file);
    if (Object.hasOwn(sources, label)) return sources[label];
    let bytes;
    try {
      bytes = fs.readFileSync(file);
    } catch {
      return null;
    }
    sources[label] = source(bytes, label);
    return sources[label];
  }
  let fragment;
  try {
    const text = opts.inline === undefined
      ? source(fs.readFileSync(opts.file ?? 0))
      : opts.inline.replace(/^\uFEFF/, "");
    sources[""] = text;
    const project = { entry, files: { [entry]: text }, sections: true };
    if (opts.file) project.readSource = readSource;
    const compiler = process.env.SANTA_WASM_COMPILER || path.join(root, "build/wasm/c3.wasm");
    const cache = process.env.SANTA_WASM_LIBRARY;
    const library = cache ? JSON.parse(fs.readFileSync(cache, "utf8")) : undefined;
    fragment = emit(new WebAssembly.Module(fs.readFileSync(compiler)), project, library);
  } catch (error) {
    const diagnostic = error.diagnostic ?? error;
    if (diagnostic.type !== "error") throw error;
    if (opts.format === "text")
      printError(diagnostic, opts.file, { files: sources, sites: [] }, s => console.error(s));
    else console.log(JSON.stringify(diagnostic));
    return 2;
  }
  const bytes = assemble(runtime(), fragment);
  const program = new WebAssembly.Module(bytes);
  if (opts.emit) {
    fs.writeFileSync(opts.emit, bytes, { flag: "wx" });
    return 0;
  }
  return execute(program, { ...opts, epoch: 0 });
}

// The ordinary launcher always uses production transport. The isolated
// loopback harness imports main and supplies the test adapter directly.
module.exports = main;
if (require.main === module) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (error) {
    console.error(name + ": " + error.message);
    process.exitCode = 1;
  }
}
