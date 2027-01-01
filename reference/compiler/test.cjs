"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { root, read, runtime, assemble, emit, execute } = require("./host.cjs");

const build = path.join(root, "build/wasm");
const compiler = new WebAssembly.Module(fs.readFileSync(path.join(build, "c3.wasm")));
const library = JSON.parse(read(path.join(build, "library.json")));
const witness = "let scale = |k| |x| if x > 0 { k * x } else { 0 }; scale(2)(21)";
const tests = [
  [witness, "42"],
  [witness.replace("(2)(21)", "(7)(-2)"), "0"],
  [witness.replace("scale(2)(21)", "let a = scale(3); let b = scale(4); [b(5), a(6)]"), "[20, 18]"],
  ["let mut x = 0; let next = || { x = x + 1; x }; [next(), next(), x]", "[1, 2, 2]"],
  ["let even = |n| if n == 0 { true } else { odd(n - 1) }; let odd = |n| if n == 0 { false } else { even(n - 1) }; even(100000)", "true"],
  ["let even = |n| n == 0 || odd(n - 1); let odd = |n| n != 0 && even(n - 1); even(1024)", "true"],
  ["1.. |> map(_ * 2) |> take(6) |> sum", "42"],
  ["let f = import \"./lib.santa\"; f(6)", "42", { "lib.santa": "|n| 7 * n" }],
  ["let next = |x| { puts(x); x }; next(3) + next(4)", "7", {}, ["3", "4"]],
];

for (const sourceOnly of [false, true]) {
  const template = runtime(sourceOnly);
  for (const [source, value, files, events = []] of tests) {
    const project = { entry: "case.santa", files: { ...files, "case.santa": source } };
    const wat = emit(compiler, project, library);
    const bytes = assemble(template, wat);
    if (source === witness) {
      assert.match(wat, /\(func \$uF0 .*?\(param eqref\)/);
      assert.match(wat, /\(call \$make_closure /);
      assert.match(wat, /\(if \(result eqref\)/);
      // The source is normally retained for caret diagnostics. Destroy it
      // in the final binary to rule out runtime parsing of the witness.
      const offset = bytes.indexOf(source);
      assert(offset >= 0);
      bytes.fill(32, offset, offset + source.length);
      assert(!bytes.includes(source));
    }
    const module = new WebAssembly.Module(bytes);
    assert.deepEqual(WebAssembly.Module.imports(module).map(i => i.module + "." + i.name).sort(),
      ["io.puts", "io.read", "io.source"]);
    let output = "";
    const status = execute(module, { format: "json" }, line => { output += line; });
    assert.equal(status, 0, output.slice(0, 500));
    const doc = JSON.parse(output);
    assert.equal(doc.value, value, source);
    assert.deepEqual(doc.console.map(e => e.message), events);
  }
}
console.log(tests.length, "compiled programs passed in both library modes");

// A source-only build must execute a replacement body even for a function
// normally eligible for a fast path. Compile the complete modified library.
const standard = read(path.join(root, "stdlib/standard.santa"));
const custom = standard.replace("let sum = |xs| {", "let sum = |xs| { return 999;");
assert.notEqual(custom, standard);
const project = { entry: "case.santa", files: { "case.santa": "sum([2, 3])" }, standard: custom };
const replacement = assemble(runtime(true), emit(compiler, project));
let observed = "";
assert.equal(execute(replacement, { format: "json" }, text => { observed += text; }), 0);
assert.equal(JSON.parse(observed).value, "999");
console.log("Source library override verified");

require("../../shared/wasm/test-output.cjs")(path.join(__dirname, "santa"));
console.log("Exclusive output creation verified");
