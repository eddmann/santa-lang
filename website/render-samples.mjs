// Produce the initial text for static pages with the same Dancer module as Run.
import { readFileSync } from "node:fs";

const binary = readFileSync(new URL("public/dancer.wasm", import.meta.url));
const { instance: { exports: vm } } = await WebAssembly.instantiate(binary, { santa: { print() {} } });
const results = {};
for (const [name, source] of Object.entries(JSON.parse(readFileSync(0, "utf8")))) {
  const bytes = new TextEncoder().encode(source);
  const ptr = vm.alloc(bytes.length);
  new Uint8Array(vm.memory.buffer, ptr, bytes.length).set(bytes);
  const address = vm.evaluate(ptr, bytes.length, 0);
  const output = new Uint8Array(vm.memory.buffer, address, vm.result_len());
  const result = JSON.parse(new TextDecoder().decode(output));
  if (!result.ok) throw new Error(name + ": " + result.output);
  // These fixtures only return ASCII strings or lists of small integers.
  results[name] = JSON.parse(result.output);
}
process.stdout.write(JSON.stringify(results));
