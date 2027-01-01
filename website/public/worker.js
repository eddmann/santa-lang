// Each request gets a fresh worker. Source tools never load the evaluator.
// It reports {ready} once the module can start, {print} for each console line
// if the module streams them, then one result.

// Laying out megabytes of text would block the page for longer than the run.
// Keep both ends, because the answer or the error comes last.
function shorten(text, length = text.length) {
  const rows = text.split("\n");
  const head = rows.slice(0, 1500).join("\n").slice(0, 60000);
  const tail = rows.slice(-200).join("\n").slice(-8000);
  const hidden = length - head.length - tail.length;
  if (hidden <= 0) return text;
  const count = (n) => n.toLocaleString("en-US");
  return "Output shortened. This page shows the start and end of " + count(length) +
    " characters.\n\n" + head + "\n\n… " + count(hidden) + " characters hidden …\n\n" + tail;
}

function explain(error, memory) {
  // Each browser words stack exhaustion differently. Deep Rust frames can also
  // run off the module's own stack before the browser's limit.
  if (/call stack|recursion|out of bounds/i.test(error.message)) {
    return "Resource: calls or values are nested too deeply for the browser. Try a smaller input.";
  }
  // Rust aborts when an allocation fails, which looks like any other trap.
  if (memory?.buffer.byteLength > 64 * 1024 * 1024) {
    return "Resource: out of memory. Programs can use up to 256 MiB in the browser. Try a smaller input.";
  }
  return "Stopped by an internal error. " + error.message;
}

// Shown only if the run cannot finish, so the start is enough.
let room = 60000;
const decoder = new TextDecoder();
let vm, compiling = false;
const imports = {
  santa: {
    print(address, length) {
      if (compiling || room <= 0) return;
      const bytes = new Uint8Array(vm.memory.buffer, address, Math.min(length, room));
      room -= length + 40; // also bounds the number of short messages
      self.postMessage({ print: decoder.decode(bytes) });
    },
  },
};

// Each pass gets its own Dancer instance. In particular, the generated
// program has no access to the virtual files used to build it.
async function evaluate(module, source, action) {
  ({ exports: vm } = await WebAssembly.instantiate(module, imports));
  const project = typeof source === "object";
  const input = new TextEncoder().encode(project ? JSON.stringify(source) : source);
  const p = vm.alloc(input.length);
  new Uint8Array(vm.memory.buffer, p, input.length).set(input);
  let result;
  if (action === "check") result = project ? vm.check_files(1) : vm.check_source(1);
  else if (action === "format") result = vm.format_source();
  else if (action === "bytecode") result = (project ? vm.disassemble_files : vm.disassemble)(p, input.length);
  else result = (project ? vm.evaluate_files : vm.evaluate)(p, input.length, Number(action === "test"));
  const bytes = new Uint8Array(vm.memory.buffer, result, vm.result_len());
  const output = decoder.decode(bytes);
  if (action === "check" && vm.success()) return { ok: true, report: JSON.parse(output) };
  if (action === "check" || action === "format") return { ok: Boolean(vm.success()), output };
  return JSON.parse(output);
}

// Dancer prints Lists of strings and numbers like JSON, except for literal
// control characters that do not have named escapes in Santa.
function fields(line) {
  return JSON.parse(line.replace(/[\x00-\x1f]/g, ch => JSON.stringify(ch).slice(1, -1)));
}

async function compileWat(module, {entry, files}, quoted) {
  // Match the character table supplied by reference/compiler/host.cjs.
  const controls = String.fromCodePoint(...Array.from({length: 32}, (_, i) => i), 127,
    0x202a, 0x202b, 0x202c, 0x202d, 0x202e, 0x2066, 0x2067, 0x2068, 0x2069);
  files[entry] += '\ninspect("' + controls.replaceAll("\r", "\\r").replaceAll("\n", "\\n") + '", ' + quoted + ')';
  compiling = true;
  const result = await evaluate(module, {entry, files}, "run");
  if (!result.ok) {
    try {
      const [kind, detail, line, column] = fields(result.output.split("\n")[0]);
      return {ok: false, output: kind + " at line " + line + ", column " + column + "\n" + detail};
    } catch { return result; }
  }
  const [fragment] = fields(result.output);
  const start = fragment.indexOf("(func $uF");
  const end = fragment.indexOf("(func $init_program", start);
  if (start < 0 || end < start) return {ok: false, output: "Missing program functions."};
  return {ok: true, output: "Compiled to WebAssembly text.",
    views: [shorten(fragment.slice(start, end)), shorten(fragment)]};
}

async function sleigh(module, {entry, files, names}, mode, quoted) {
  files[entry] += "\ninspect(" + JSON.stringify(mode) + ", " + quoted + ", " + JSON.stringify(names) + ")";
  async function compile() {
    compiling = mode !== "interpret";
    const result = await evaluate(module, {entry, files}, "run");
    compiling = false;
    if (!result.ok) {
      try {
        const [kind, detail, line, column] = fields(result.output.split("\n")[0]);
        return { ok: false, output: kind + " at line " + line + ", column " + column + "\n" + detail,
          place: {line, column} };
      } catch {
        const stage = mode === "interpret" ? "Sleigh interpreter" : "Compiler";
        return {ok: false, output: stage + " · " + result.output};
      }
    }
    if (mode === "read" || mode === "interpret") return result;
    try {
      const code = fields(result.output);
      if (Array.isArray(code) && code.length && code.every(s => typeof s === "string")) return {ok: true, code};
    } catch { /* An edited compiler can return anything. */ }
    return {ok: false, output: "Expected source text from the compiler.\n" + result.output};
  }
  const first = await compile();
  if (!first.code) return first;
  if (mode === "bootstrap") {
    const [stage] = first.code;
    files["dialects/sleigh/src/sleighcompile.santa"] = stage;
    const second = await compile();
    if (!second.ok) return second;
    const ok = stage === second.code[0];
    return {ok, output: ok ? "Both stages emitted identical Santa." : "The second stage emitted different Santa.",
      views: [shorten(stage), shorten(second.code[0])]};
  }
  if (mode === "translate" || mode === "export") {
    const source = mode === "translate" ? first.code[0] : first.code[1];
    if (source.length > 68000) return {ok: false, output: "Translation too large to edit. Try a smaller program."};
    return {ok: true, source};
  }
  const [expanded, santa] = first.code;
  self.postMessage({ preview: [shorten(expanded), shorten(santa)] });
  if (mode === "compile") return {ok: true, output: "Expanded without running the program."};
  const result = await evaluate(module, santa, mode);
  if (!result.ok) result.output = "Generated Santa · " + result.output;
  return result;
}

async function load(file) {
  const response = await fetch(file);
  if (!response.ok) throw new Error(file);
  return response;
}

async function runDasher(mode, source) {
  let file = "dasher.js";
  try {
    importScripts(file, "dasher-play.js");
    file = "dasher.json";
    const library = await (await load(file)).json();
    file = "dasher.wasm";
    const template = mode === "start" ? source : new Uint8Array(await (await load(file)).arrayBuffer());
    const module = await WebAssembly.compile(template);
    self.postMessage({ ready: true });
    try {
      const result = dasherPlay(mode, source, module, template, library);
      self.postMessage(result, result.bytes ? [result.bytes.buffer] : []);
    } catch (error) {
      self.postMessage({ stopped: explain(error) });
    }
  } catch (error) {
    self.postMessage({ ok: false, output: error instanceof WebAssembly.CompileError
      ? "Dasher needs a browser with WebAssembly GC, exceptions and tail calls."
      : "Could not load " + file + ". Check your connection and try again." });
  }
}

self.onmessage = async ({ data }) => {
  if (data.action.startsWith("dasher-")) return runDasher(data.action.slice(7), data.source);
  const format = data.action === "format";
  const check = data.action === "check";
  const file = format || check ? "tinsel.wasm" : "dancer.wasm";
  const mode = data.action.startsWith("sleigh-") ? data.action.slice(7) : null;
  const wat = data.action === "wat";
  const project = wat ? "compiler.json" : mode ? "sleigh.json" : null;
  let module, compiler;
  try {
    module = await WebAssembly.compile(await (await load(file)).arrayBuffer());
    if (project) compiler = await (await load(project)).json();
  } catch {
    const resource = module ? project : file;
    self.postMessage({ ok: false, output: "Could not load " + resource + ". Check your connection and try again." });
    return;
  }
  self.postMessage({ ready: true });
  try {
    const result = wat ? await compileWat(module, compiler, data.source)
      : mode ? await sleigh(module, compiler, mode, data.source)
      : await evaluate(module, data.source, data.action);
    if (!check && !format && result.output) result.output = shorten(result.output);
    self.postMessage(result);
  } catch (error) {
    self.postMessage({ stopped: explain(error, vm?.memory) });
  }
};
