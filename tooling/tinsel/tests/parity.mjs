// Run from any checkout after make build and make tinsel-wasm.
// Only disposable copies are ever passed to --write.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../../", import.meta.url));
const target = process.env.CARGO_TARGET_DIR || join(root, "tooling/tinsel/target");
const tinsel = resolve(target, "release/tinsel");
const engines = JSON.parse(readFileSync(join(root, "implementations/engines.json")));
if (process.argv[3]) assert(Object.hasOwn(engines, process.argv[3]), "unknown implementation");
const module = new WebAssembly.Module(readFileSync(join(root, "website/public/tinsel.wasm")));
const vm = new WebAssembly.Instance(module).exports;
const source = resolve(process.argv[2] || join(root, "examples"));

function* files(folder) {
  for (const f of readdirSync(folder, { withFileTypes: true })) {
    const path = join(folder, f.name);
    if (f.isDirectory()) yield* files(path);
    if (f.isFile() && f.name.endsWith(".santa")) yield relative(source, path);
  }
}

function browser(bytes, action, success = true) {
  const ptr = vm.alloc(bytes.length);
  new Uint8Array(vm.memory.buffer, ptr, bytes.length).set(bytes);
  const result = action === "fmt" ? vm.format_source()
    : action === "project" ? vm.check_files(1) : vm.check_source(1);
  assert.equal(Boolean(vm.success()), success);
  const out = Buffer.from(new Uint8Array(vm.memory.buffer, result, vm.result_len()));
  return action === "fmt" ? out : JSON.parse(out);
}

const paths = [...files(source)].sort();
assert.ok(paths.length, "no Santa sources found");
const originals = paths.map(path => readFileSync(join(source, path)));
const formatted = originals.map(bytes => browser(bytes, "fmt"));
const project = Object.fromEntries(paths.map((path, i) => [path, originals[i].toString()]));
const reports = paths.map((entry, i) => project[entry].includes("import")
  ? browser(Buffer.from(JSON.stringify({ entry, files: project })), "project")
  : { ...browser(originals[i], "check"), path: entry });
const changed = paths.filter((_, i) => !originals[i].equals(formatted[i]));
const diagnostics = reports.reduce((n, r) => n + r.diagnostics.length, 0);
const types = reports.reduce((n, r) => n + r.types.length, 0);
console.log(paths.length, "files,", changed.length, "would change,", diagnostics, "diagnostics,", types, "types");
for (const path of changed) console.log(path);

const tmp = mkdtempSync(join(tmpdir(), "tinsel-parity-"));
try {
  function run(binary, status, ...args) {
    const proc = spawnSync(binary, args, { cwd: tmp, maxBuffer: 64 << 20, timeout: 120000 });
    if (proc.error) throw proc.error;
    assert.equal(proc.status, status, [binary, ...args, proc.stderr].join(" "));
    return proc.stdout.toString();
  }
  for (const src of ["let =", '"🎄" + missing', "chunk(0, [])", "1 / 0", "puts(42)"]) {
    const web = browser(Buffer.from(src), "check");
    const json = run(tinsel, web.diagnostics.length ? 1 : 0, "check", "--types", "--json", "-e", src);
    assert.deepEqual({ ...web, path: "<eval>" }, JSON.parse(json).files[0]);
  }
  const entry = "main.santa";
  for (const key of ["double", "missing"]) {
    const files = {
      [entry]: `let #{${key}} = import "./lib.santa"`,
      "lib.santa": "let double = _ * 2; #{double}",
    };
    for (const [path, text] of Object.entries(files)) writeFileSync(join(tmp, path), text);
    const web = browser(Buffer.from(JSON.stringify({ entry, files })), "project");
    const json = run(tinsel, 0, "check", "--types", "--json", entry);
    assert.deepEqual(web, JSON.parse(json).files[0]);
    for (const path of Object.keys(files)) rmSync(join(tmp, path));
  }
  browser(Buffer.from("let ="), "fmt", false);
  for (const [name, binary] of [
    ["tinsel", tinsel],
    ...Object.entries(engines)
      .filter(([id, engine]) => process.argv[3] ? id === process.argv[3] : !engine.preview)
      .map(([name, engine]) => [name, join(root, "implementations", name, engine.binary)]),
  ]) {
    paths.forEach((path, i) => {
      mkdirSync(join(tmp, dirname(path)), { recursive: true });
      writeFileSync(join(tmp, path), originals[i]);
    });
    const json = run(binary, diagnostics ? 1 : 0, "check", "--types", "--json", ".");
    const data = JSON.parse(json);
    assert.equal(data.checked, paths.length);
    assert.equal(data.diagnostics, diagnostics);
    assert.deepEqual(data.files.map(r => ({ ...r, path: relative(tmp, resolve(tmp, r.path)) })), reports, name);
    const check = run(binary, changed.length ? 1 : 0, "fmt", "--check", ".");
    assert.deepEqual(check.split("\n").filter(Boolean), changed);
    run(binary, 0, "fmt", "--write", ".");
    run(binary, 0, "fmt", "--check", ".");
    paths.forEach((path, i) => assert.deepEqual(readFileSync(join(tmp, path)), formatted[i], path));
    console.log(name, "matches WebAssembly for formatting, diagnostics and types");
  }
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
