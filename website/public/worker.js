// Each request gets a fresh worker. Source tools never load the evaluator.
self.onmessage = async ({ data }) => {
  const format = data.action === "format";
  const check = data.action === "check";
  try {
    const response = await fetch(format || check ? "tinsel.wasm" : "dancer.wasm");
    if (!response.ok) throw new Error("Could not load " + response.url);
    const { instance } = await WebAssembly.instantiate(await response.arrayBuffer());
    const vm = instance.exports;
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
    const output = new TextDecoder().decode(bytes);
    if (check && vm.success()) self.postMessage({ ok: true, report: JSON.parse(output) });
    else if (check || format) self.postMessage({ ok: Boolean(vm.success()), output });
    else self.postMessage(JSON.parse(output));
  } catch (e) {
    const action = check ? "Checking" : format ? "Formatting" : "Execution";
    self.postMessage({ ok: false, output: action + " stopped. " + e.message });
  }
};
