// Each request gets a fresh worker. Source tools never load the evaluator.
// It reports {ready} once the module can start, {print} for each console line
// if the module streams them, then one result.

// Laying out megabytes of text would block the page for longer than the run.
// Keep both ends, because the answer or the error comes last.
function shorten(text) {
  const rows = text.split("\n");
  const head = rows.slice(0, 1500).join("\n").slice(0, 60000);
  const tail = rows.slice(-200).join("\n").slice(-8000);
  const hidden = text.length - head.length - tail.length;
  if (hidden <= 0) return text;
  const count = (n) => n.toLocaleString("en-US");
  return "Output shortened. This page shows the start and end of " + count(text.length) +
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
let vm;
const imports = {
  santa: {
    print(address, length) {
      if (room <= 0) return;
      const bytes = new Uint8Array(vm.memory.buffer, address, Math.min(length, room));
      room -= length + 40; // also bounds the number of short messages
      self.postMessage({ print: decoder.decode(bytes) });
    },
  },
};

self.onmessage = async ({ data }) => {
  const format = data.action === "format";
  const check = data.action === "check";
  const file = format || check ? "tinsel.wasm" : "dancer.wasm";
  try {
    const response = await fetch(file);
    if (!response.ok) throw new Error(response.status);
    ({ instance: { exports: vm } } = await WebAssembly.instantiate(await response.arrayBuffer(), imports));
  } catch {
    self.postMessage({ ok: false, output: "Could not load " + file + ". Check your connection and try again." });
    return;
  }
  self.postMessage({ ready: true });
  try {
    const project = typeof data.source === "object";
    const input = new TextEncoder().encode(project ? JSON.stringify(data.source) : data.source);
    const p = vm.alloc(input.length);
    new Uint8Array(vm.memory.buffer, p, input.length).set(input);
    let result;
    if (check) result = project ? vm.check_files(1) : vm.check_source(1);
    else if (format) result = vm.format_source();
    else if (data.action === "bytecode") result = (project ? vm.disassemble_files : vm.disassemble)(p, input.length);
    else result = (project ? vm.evaluate_files : vm.evaluate)(p, input.length, Number(data.action === "test"));
    const bytes = new Uint8Array(vm.memory.buffer, result, vm.result_len());
    const output = decoder.decode(bytes);
    if (check && vm.success()) self.postMessage({ ok: true, report: JSON.parse(output) });
    else if (check || format) self.postMessage({ ok: Boolean(vm.success()), output });
    else {
      const { ok, output: text } = JSON.parse(output);
      self.postMessage({ ok, output: shorten(text) });
    }
  } catch (error) {
    self.postMessage({ stopped: explain(error, vm.memory) });
  }
};
