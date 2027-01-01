// Run a saved program without the compiler or assembler.
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const cli = require("../../implementations/dasher/host/cli.cjs");
const file = process.argv[2];
if (!file || process.argv.length !== 3) {
  console.error("Usage: node reference/compiler/run.cjs FILE.wasm");
  process.exitCode = 1;
} else {
  process.exitCode = cli({
    file, artifact: true, format: "text", epoch: performance.now(),
    signatures: fs.readFileSync(path.join(__dirname, "../../stdlib/arguments.txt"), "utf8"),
  }, fs.readFileSync(file));
}
