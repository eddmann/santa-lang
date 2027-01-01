// The compiler reads a virtual directory and writes ordinary WAT text.
// This host handles I/O, a fixed runtime, and assembly. It never reads a Santa tree.
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const { spawnSync } = require("node:child_process");
const Dasher = require("../../implementations/dasher/host/bridge.js");
const runArtifact = require("../../implementations/dasher/host/cli.cjs");

const root = path.resolve(__dirname, "../..");
const entry = "reference/compiler/main.santa";
const read = file => fs.readFileSync(file, "utf8").replace(/^\uFEFF/, "");
const standard = read(path.join(root, "stdlib/standard.santa"));
const signatures = read(path.join(root, "stdlib/arguments.txt"));

function command(tool, args, input, cwd) {
  const result = spawnSync(tool, args, { cwd, input, maxBuffer: 128 * 1024 * 1024 });
  if (result.error) throw result.error;
  if (result.status !== 0)
    throw new Error(tool + " failed: " + (result.stderr.toString() || result.stdout.toString()).slice(0, 2000));
  return result.stdout;
}

function sources(base, dir = base, files = Object.create(null)) {
  for (const item of fs.readdirSync(dir, { withFileTypes: true })) {
    const file = path.join(dir, item.name);
    if (item.isDirectory() && !item.name.startsWith(".") && !["target", "build", "node_modules"].includes(item.name)) {
      sources(base, file, files);
    } else if (item.isFile() && item.name.endsWith(".santa")) {
      files[path.relative(base, file)] = read(file);
    }
  }
  return files;
}

function compilerProject() {
  const files = { [entry]: read(path.join(root, entry)) };
  for (const dir of ["shared/santa", "reference/compiler/compiler"])
    sources(root, path.join(root, dir), files);
  return { entry, files, sections: false };
}

// Santa has no ord/chr primitive. Provide the control characters that WAT
// forbids in a quoted literal as data, including NUL. Santa does the escaping.
const controls = String.fromCodePoint(...Array.from({ length: 32 }, (_, i) => i), 127,
  0x202a, 0x202b, 0x202c, 0x202d, 0x202e, 0x2066, 0x2067, 0x2068, 0x2069);

function inputs(project, library, mode = "program") {
  const files = project?.files ?? {};
  const names = Object.keys(files).sort();
  if (names.some(name => /[\r\n]/.test(name))) throw new Error("Unsupported newline in file name");
  if (project && !Object.hasOwn(files, project.entry)) throw new Error("Missing entry " + project.entry);
  const job = {
    "job/mode": library ? "cached" : mode,
    "job/controls": controls,
    "job/entry": project?.entry ?? "",
    "job/sections": project?.sections ? "yes" : "no",
    "job/imports": project?.readSource ? "yes" : "no",
    "job/names": names.join("\n"),
  };
  if (library) {
    job["job/count"] = String(library.count);
    job["job/root"] = String(library.root);
  } else job["job/standard"] = project?.standard ?? standard;
  names.forEach((name, i) => { job["job/file" + i] = files[name]; });
  return job;
}

// Only the seed needs the source-language executable. Isolate its file
// inputs so concurrent bootstraps cannot overwrite one another's work.
function seed(executable, project) {
  const temporary = fs.mkdtempSync(path.join(os.tmpdir(), "santa-seed-"));
  try {
    function put(file, text) {
      const dest = path.join(temporary, file);
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      fs.writeFileSync(dest, text);
    }
    for (const [file, text] of Object.entries(compilerProject().files)) put(file, text);
    for (const [file, text] of Object.entries(inputs(project))) put("reference/compiler/" + file, text);
    const binary = executable.includes(path.sep) ? path.resolve(executable) : executable;
    const doc = JSON.parse(command(binary, ["-o", "json", path.join(temporary, entry)], undefined, temporary));
    if (doc.status !== "complete" || doc.console.length !== 1) throw new Error("Seed did not emit one module");
    return doc.console[0].message;
  } finally {
    fs.rmSync(temporary, { recursive: true, force: true });
  }
}

function invoke(compiler, job, readSource) {
  const messages = [];
  const instance = Dasher(compiler, {
    signatures,
    read(name) {
      if (Object.hasOwn(job, name)) return job[name];
      if (!readSource || !name.startsWith("module/")) return null;
      const text = readSource(name.slice(7));
      return text == null ? "" : "1\n" + text;
    },
    puts(value) { messages.push(value); },
  });
  try {
    instance.start().setup();
  } catch (error) {
    if (messages.length === 1 && messages[0].startsWith("{")) throw JSON.parse(messages[0]);
    if (error.type === "error") throw new Error("Compiler failed: " + JSON.stringify(error).slice(0, 1500));
    throw error;
  }
  return messages;
}

function prepare(compiler, source = standard) {
  const job = inputs(null, null, "library");
  job["job/standard"] = source;
  const [fragment, ids] = invoke(compiler, job);
  const [count, root] = JSON.parse(ids);
  return { fragment, count, root };
}

function emit(compiler, project, library) {
  const messages = invoke(compiler, inputs(project, library), project.readSource);
  if (messages.length !== 1) throw new Error("Expected one WAT fragment");
  return (library?.fragment ?? "") + messages[0];
}

function runtime(source = false) {
  const link = path.join(__dirname, "runtime/link.py");
  const parts = command("python3", ["-B", link, ...(source ? ["--source-library"] : [])]).toString().split(";;PROGRAM;;");
  if (parts.length !== 2) throw new Error("Missing runtime insertion point");
  return parts;
}

function assemble(template, fragment, output) {
  const wat = template[0] + fragment + template[1];
  if (output) fs.writeFileSync(output + ".wat", wat);
  const bytes = command("wasm-tools", ["parse"], wat);
  if (output) {
    command("wasm-tools", ["validate"], bytes);
    fs.writeFileSync(output + ".wasm", bytes);
  }
  return bytes;
}

function execute(bytes, opts = {}, write) {
  return runArtifact({ format: "text", epoch: performance.now(), ...opts, artifact: true, signatures }, bytes, write);
}

module.exports = { root, read, command, compilerProject, sources, seed, emit, prepare, runtime, assemble, execute };
