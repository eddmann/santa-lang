// Exercise the compiler itself on the source library, including its parser,
// linker, code generator and every library call made during compilation.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { root, runtime, assemble, emit, compilerProject } = require("./host.cjs");

const seed = new WebAssembly.Module(fs.readFileSync(path.join(root, "build/wasm/c3.wasm")));
const sourceOnly = runtime(true);
const project = compilerProject();
const first = assemble(sourceOnly, emit(seed, project));
const second = assemble(sourceOnly, emit(new WebAssembly.Module(first), project));
assert(first.equals(second), "Source-only compiler did not reproduce itself");
console.log("Source-only compiler reproduced itself byte for byte");
