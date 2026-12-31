// Run with Node.js 18+ after tools/web.sh. No JS dependencies.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';

const wasm = await WebAssembly.compile(await readFile(process.argv[2]));
assert.deepEqual(WebAssembly.Module.imports(wasm), [{module:'santa', name:'print', kind:'function'}]);
let printed = [];
const print = (address, length) =>
  printed.push(new TextDecoder().decode(new Uint8Array(api.memory.buffer, address, length)));
const api = (await WebAssembly.instantiate(wasm, {santa:{print}})).exports;

function run(source, mode = 'script') {
  const project = typeof source === 'object';
  const bytes = new TextEncoder().encode(project ? JSON.stringify(source) : source);
  const address = api.alloc(bytes.length);
  new Uint8Array(api.memory.buffer, address, bytes.length).set(bytes);
  const out = mode === 'disassemble'
    ? (project ? api.disassemble_files : api.disassemble)(address, bytes.length)
    : (project ? api.evaluate_files : api.evaluate)(address, bytes.length, mode === 'test');
  const reply = new Uint8Array(api.memory.buffer, out, api.result_len());
  return JSON.parse(new TextDecoder('utf-8', {fatal: true}).decode(reply));
}

assert.deepEqual(run('1.. |> filter(_ % 3 == 0) |> take(4) |> sum'), {ok:true, output:'30'});
assert.deepEqual(run('puts("雪"); 9223372036854775807 + 1'), {ok:true, output:'雪\n9223372036854775808'});
printed = [];
assert.equal(run('puts("雪"); puts(1, 2); 1 / 0').ok, false);
assert.deepEqual(printed, ['雪', '1 2']);
assert.deepEqual(run('read("aoc://2020/1")'), {ok:true, output:'nil'});
assert.deepEqual(run('read("/etc/passwd")'), {ok:true, output:'nil'});
const puzzle = 'input: 3; part_one: input * 2; part_two: input + 1; test: {input: 2; part_one: 4}';
assert.deepEqual(run(puzzle), {ok:true, output:'Part 1: 6\nPart 2: 4'});
assert.deepEqual(run(puzzle, 'test'), {ok:true, output:'Test 1 passed'});
assert.deepEqual(run(puzzle.replace('part_one: 4', 'part_one: 7'), 'test'),
  {ok:false, output:'Test 1 failed\nPart 1 expected 7, got 4'});
const failure = run('5 / 0');
assert.equal(failure.ok, false);
// The page finds the position in the header and scrolls the source line.
assert.equal(failure.output,
  'ZeroDivision error at line 1, column 3\n\n  1 | 5 / 0\n        ^\nCannot divide by zero.');
assert.match(run('let twice = |n| n * 2; twice(21)', 'disassemble').output, /prototype 0/);
assert.equal(run('let x = 1; x').output, '1');
assert.equal(run('x').ok, false);
assert.deepEqual(run('puts(#[1]); #[2, #[]]'), {ok:true, output:'#[1]\n#[2, #[]]'});
const files = {
  'main.santa': 'import "./dir/f.santa"(6)',
  'dir/f.santa': 'let factor = import "../k.santa"; |x| factor * x',
  'k.santa': '7',
};
const project = {entry:'main.santa', files};
assert.deepEqual(run(project), {ok:true, output:'42'});
assert.match(run(project, 'disassemble').output, /Import/);
files['main.santa'] = 'part_one: import "./k.santa"; test: {part_one: 7}';
assert.deepEqual(run(project, 'test'), {ok:true, output:'Test 1 passed'});
files['main.santa'] = 'import "./dir/f.santa"("a")';
files['dir/f.santa'] = '|x| [\n  x - 1]';
assert.equal(run(project).output,
  'Type error in dir/f.santa, line 2, column 5\n\n  2 |   x - 1]\n          ^\n' +
  'Cannot use `-` on a String and an Integer.\n' +
  '  in <lambda>, dir/f.santa, line 2, column 5\n  in <top-level>, line 1, column 1');
files['main.santa'] = 'import "../k.santa"';
files['../k.santa'] = '7';
assert.match(run(project).output, /^Import /);
assert.match(run('import "./k.santa"').output, /^Import /);
// Steady growth ends in a diagnostic before the module runs out of memory.
for (const [endless, column] of [
  ['1.. |> list', 5],
  ['fold([], |xs, x| push(x, xs), 1..)', 1],
  ['let f = memoize(|n| [n]); each(f, 1..)', 22],
]) assert.match(run(`puts("kept"); ${endless}`).output, new RegExp(`^kept\nResource error at line 1, column ${14 + column}$`, 'm'));
// So does one operation that would take a small value past the module's memory.
for (const large of [
  'split(",", "," * 4000000) |> size',
  'puts(fold("x", |a, _| [a, a], 0..26))',
  'fold(#{}, |d, i| assoc(i * 7, i, d), 0..5000000) |> size',
]) assert.match(run(large).output, /^Resource error[^]*192 MiB of memory\.$/m, large);
for (const [large, output] of [
  ['1..=10000000 |> list |> max', '10000000'],
  ['size("ab" * 10000000)', '20000000'],
]) assert.deepEqual(run(large), {ok:true, output}, large);
assert.equal(run('1 + 1').output, '2');
// Exhausting the host's stack would end the instance and lose the output.
assert.deepEqual(run('let f = |n| if n == 0 { 0 } else { 1 + f(n - 1) }; f(300)'), {ok:true, output:'300'});
for (const deep of [
  'let f = |n| 1 + f(n + 1); f(0)',
  'let f = memoize(|n| f(n + 1) + f(n + 2)); f(0)',
  'let f = |n| fold(0, |a, x| a + f(n + 1), [1, 2]); f(0)',
  'let f = |n| sort(|a, b| f(n + 1), [1, 2]); f(0)',
  'let f = |[a, #{b, "c": [d, ..e]}]| 1 + f([a, #{b: 1, "c": [1, 2, 3]}]); f([1, #{"b": 2, "c": [1]}])',
  'let f = |n| { let [[a, ..b], ..c] = map(|i| map(|j| f(n + 1), 1..), 1..); a }; f(0)',
  'let f = |n| 1 + (f >> id >> id >> id >> id)(n + 1); f(0)',
  'let f = |n| 1 + (map(f, seq([0, n + 1])) |> skip(1) |> limit(1) |> by(1) |> chunk(2) |> first)[0]; f(1)',
  `let f = |n| { let ${'['.repeat(100)}a${']'.repeat(100)} = map(|_| f(n + 1), 1..); a }; f(0)`,
  'fold(1.., |s, _| map(id, s), 0..5000) |> first',
  'fold(id, |f, _| f >> id, 0..5000)(1)',
  '1' + ' + 1'.repeat(5000),
  '['.repeat(5000),
]) assert.match(run(deep).output, /^Resource /, deep.slice(0, 80));
for (const [deep, output] of [
  ['size("" + fold([], |t, _| [t], 0..100000))', '200002'],
  ['let f = || fold([], |t, x| [x, t], 0..100000); f() == f()', 'true'],
  ['size(#[fold([], |t, x| [x, t], 0..100000)])', '1'],
  ['1' + ' + 1'.repeat(900), '901'],
  ['['.repeat(500) + ']'.repeat(500) + ' |> size', '1'],
]) assert.deepEqual(run(deep), {ok:true, output}, deep.slice(0, 80));
console.log('Wasm script, Runner, tests, isolation, diagnostics and disassembly passed.');

// Optional second argument: JSONL from conformance/run.py --profile core --dump.
// Compare displayed values and error classes. Host-only checks stay in the CLI suite.
if (process.argv[3]) {
  const fixtures = (await readFile(process.argv[3], 'utf8')).trim().split('\n');
  for (const line of fixtures) {
    const {id, source, expect, files, message} = JSON.parse(line);
    const result = run(files ? {entry:'case.santa', files:{...files, 'case.santa':source}} : source);
    if (expect.error) {
      assert.equal(result.ok, false, id);
      const [, code, said] = result.output.match(/^(\w+) error (?:at|in .+,) line \d+, column \d+\n\n(?: {2}\d+ \| .*\n +\^+\n)?(.*)/m) ?? [];
      assert.equal(code, expect.error, id);
      if (message) assert.equal(said, message, id);
    } else {
      assert.deepEqual(result, {ok:true, output:expect.value}, id);
    }
  }
  console.log(`${fixtures.length} Core values and error classes checked against Wasm.`);
}
