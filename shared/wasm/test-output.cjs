// Exercise each real CLI rather than mocking file operations.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

module.exports = function checkOutput(executable) {
  const cwd = fs.mkdtempSync(path.join(os.tmpdir(), "wasm-output-"));
  const file = name => path.join(cwd, name);
  const source = "let twice = |x| x * 2; twice(21)";
  const emit = dest => spawnSync(executable, ["--emit-wasm", dest, "main.santa"],
    { cwd, encoding: "utf8" });
  try {
    fs.writeFileSync(file("main.santa"), source);
    fs.linkSync(file("main.santa"), file("hard-link"));
    fs.symlinkSync("main.santa", file("symbolic-link"));
    fs.symlinkSync("missing", file("dangling-link"));
    const created = emit("new.wasm");
    assert.equal(created.status, 0, created.stderr);
    const original = fs.readFileSync(file("new.wasm"));
    assert(WebAssembly.validate(original));
    for (const dest of ["main.santa", "hard-link", "symbolic-link", "dangling-link", "new.wasm"]) {
      const result = emit(dest);
      assert.equal(result.status, 1, result.stderr);
      assert.match(result.stderr, /EEXIST|already exists/);
      assert.equal(fs.readFileSync(file("main.santa"), "utf8"), source);
      assert.deepEqual(fs.readFileSync(file("new.wasm")), original);
      assert.equal(fs.existsSync(file("missing")), false);
    }
  } finally {
    fs.rmSync(cwd, { recursive: true, force: true });
  }
};
