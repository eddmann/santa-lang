// Compare ordinary execution with an emitted module loaded in a fresh VM.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const Dasher = require("../host/bridge.js");
const root = path.resolve(__dirname, "../build");
const standard = fs.readFileSync(path.join(root, "standard.santa"), "utf8");
const template = fs.readFileSync(path.join(root, "dasher.wasm"));
const signatures = fs.readFileSync(path.join(root, "arguments.txt"), "utf8");
const examples = [
  [
    `let limb = 1073741824
     let square = limb * limb
     [square, square / limb, (square - 1) / limb, (-square - 1) % limb,
      bit_shift_right(-square - 1, 30), bit_xor(-1, square - 1),
      int("1000000000000000000000000001")]`,
    "[1152921504606846976, 1073741824, 1073741823, 1073741823, -1073741825, -1152921504606846976, 1000000000000000000000000001]",
  ],
  [
    `let high = bit_shift_left(1, 1900)
     let x = high + bit_shift_left(1, 1000) + 3
     let y = high - 1
     [bit_and(x, -high) == high, bit_or(x, y) == 2 * high - 1,
      bit_xor(x, -1) == -1 - x, bit_shift_right(-x, 1000) + bit_shift_left(1, 900),
      bit_shift_right(-x, high), bit_shift_right(x, high), bit_shift_left(0, high)]`,
    "[true, true, true, -2, -1, 0, 0]",
  ],
  [
    `[replace("aa", "x", "aaaaa"), replace("zz", "", "zzzz"),
      replace("", ".", "é"), join(":", ["Π", "é", ""]), join("-", [1, nil])]`,
    '["xxa", "", ".é.", "Π:é:", "1-nil"]',
  ],
  ...require("./history.cjs"),
  [
    `[bit_and(-5, 7), bit_xor(4294967295, 15), bit_or(-16, 3),
      bit_shift_right(-99, 4), bit_shift_left(1, 63), bit_shift_left(-1, 63),
      bit_shift_right(bit_shift_left(1, 100), 97)]`,
    "[3, 4294967280, -13, -7, 9223372036854775808, -9223372036854775808, 8]",
  ],
  [
    `[min([99999999999999999999, 2]), max(-1, 4, 3), min([]),
      skip(2, 6..=3), skip(3, 6..=3), skip(4, 6..=3), skip(2, #[7, 8, 9])]`,
    "[2, 4, nil, 4..=3, 3..=3, 3..3, #[9]]",
  ],
  [
    `let left = |n| if n == 0 { 42 } else { right(n - 1) }
     let right = |n| left(n)
     left(50000)`,
    "42",
  ],
  [
    `let mut visits = 0
     let src = unfold(0, |i| { visits = visits + 1; [i, i+1] })
     match src {
       [0, 2] { false }
       [0, ..tail] { [visits, take(2, tail), visits, take(2, tail), visits] }
     }`,
    "[2, [1, 2], 3, [1, 2], 4]",
  ],
  [
    `let base = "a" * 300
     let x = base[1..][2..]
     [size(x), x == "a" * 297, "x" + x == "x" + "a" * 297, size(base)]`,
    "[297, true, true, 300]",
  ],
  [
    `let xs = [1, ..list(2..=400), nil]
     let [a, ..middle, z] = xs
     [a, size(middle), middle[-1], z]`,
    "[1, 399, 400, nil]",
  ],
  [
    `let stripped = |s| int(s[1..])
     stripped("x" + "0" * 300 + "42")`,
    "42",
  ],
  [
    `let mut n = 0
     let f = memoize(|x| { n = n + 1; if x == 0 { 1 } else { f(x - 1) } })
     [f(300), f(100), n]`,
    "[1, 1, 301]",
  ],
];
for (const optimized of [false, true]) {
  for (const [source, expected] of examples) {
    const engine = Dasher(template, { signatures }).compile(source, standard, true, optimized);
    const bytes = engine.emit(template);
    assert.ok(WebAssembly.validate(bytes));
    const linked = Dasher(bytes, { signatures }).start();
    for (const runner of [engine, linked]) {
      assert.equal(runner.display(runner.setup().result), expected);
    }
  }
}
// A large shift must use the guarded Integer allocator. Check setup alone
// so that a later string allocation during display cannot mask a missed guard.
const shift = Dasher(template, { signatures }).compile("bit_shift_left(1, 140000)", standard, true, true);
for (const runner of [shift, Dasher(shift.emit(template), { signatures }).start()]) {
  const vm = runner.exports;
  assert.equal(vm.bulkSlots.value, -1);
  vm.bulkSlots.value = 2000;
  assert.throws(() => runner.setup(), (e) => e instanceof WebAssembly.Exception && e.is(vm.storageLimit));
}
console.log("Standalone Wasm runtime checks passed.");
