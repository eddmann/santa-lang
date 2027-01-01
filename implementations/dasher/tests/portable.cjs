// Exercise the public Wasm ABI without the desktop host or compiler at run time.
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs"),
  os = require("node:os"),
  path = require("node:path"),
  vm = require("node:vm");
const root = path.resolve(__dirname, ".."),
  dir = fs.mkdtempSync(path.join(os.tmpdir(), "dasher-"));
const bin = path.join(root, "build", "santa"),
  entry = path.join(dir, "main.santa"),
  dep = path.join(dir, "lib.santa"),
  output = path.join(dir, "test.wasm");
const host = require("../host/bridge.js");
const checkOutput = require("../../../shared/wasm/test-output.cjs");
try {
  checkOutput(bin);
  fs.writeFileSync(dep, "let score = |x| if x > 0 { x * 2 } else { 1 / 0 }\n#{score}");
  fs.writeFileSync(
    entry,
    'let #{score} = import "./lib.santa"\n[score(21), md5("abc"), regex_match("(a+)", "baa")]',
  );
  execFileSync(bin, ["--emit-wasm", output, entry]);
  fs.unlinkSync(entry);
  fs.unlinkSync(dep);
  const bytes = fs.readFileSync(output);
  assert(WebAssembly.validate(bytes));
  const mod = new WebAssembly.Module(bytes);
  const imports = WebAssembly.Module.imports(mod);
  assert.deepEqual(imports.map((i) => [i.module, i.kind, i.name]).sort(), [
    ["io", "function", "puts"],
    ["io", "function", "read"],
    ["io", "function", "source"],
  ]);
  const result = '[42, "900150983cd24fb0d6963f7d28e17f72", ["aa"]]';
  const runner = host(mod).start();
  assert.equal(runner.display(runner.setup().result), result);
  assert.equal(
    execFileSync(process.execPath, [path.join(root, "host", "cli.cjs"), output], {
      encoding: "utf8",
    }).trim(),
    result,
  );
  // Browser script globals only. No CommonJS, node:crypto, fs, compiler or source resolver.
  const context = vm.createContext({ TextEncoder, TextDecoder, WebAssembly, bytes });
  vm.runInContext(fs.readFileSync(path.join(root, "host", "bridge.js"), "utf8"), context);
  assert.equal(
    vm.runInContext("const engine=Dasher(bytes).start();engine.display(engine.setup().result)", context),
    result,
  );
  // A byte-identical override must still disable all fast paths.
  const library = path.resolve(root, "../../stdlib/standard.santa");
  fs.unlinkSync(output);
  execFileSync(bin + "-core", ["--emit-wasm", output, "-e", "size([1,2])"], {
    env: { ...process.env, SANTA_CONFORMANCE_LIBRARY: library },
  });
  const sourceBytes = fs.readFileSync(output);
  const source = host(sourceBytes).start();
  assert.equal(source.display(source.setup().result), "2");
  fs.unlinkSync(output);
  execFileSync(bin, ["--emit-wasm", output, "-e", "size([1,2])"]);
  assert(!sourceBytes.equals(fs.readFileSync(output)));

  // The artifact host must retain detailed diagnostic rendering.
  for (const program of ["upper(1)", "mop"]) {
    fs.unlinkSync(output);
    execFileSync(bin, ["--emit-wasm", output, "-e", program]);
    const diagnostic = (cmd, args) => {
      const { status, stdout } = require("node:child_process").spawnSync(cmd, args);
      assert.equal(status, 2);
      return JSON.parse(stdout);
    };
    assert.deepEqual(
      diagnostic(process.execPath, [path.join(root, "host", "cli.cjs"), output, "json"]),
      diagnostic(bin, ["-o", "json", "-e", program]),
    );
  }
  console.log("Portable Wasm and source override checks passed.");
} finally {
  fs.rmSync(dir, { recursive: true, force: true });
}
