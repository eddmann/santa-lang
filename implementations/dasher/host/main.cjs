// Only process arguments, filesystem access and presentation live here.
// The compiler and the runtime are a single WasmGC module.
"use strict";
const fs = require("node:fs"),
  path = require("node:path");
const cli = require("./cli.cjs");
const help = (name) => `${name} · Santa 2.0 WebAssembly compiler
Usage: santa [options] [--] [FILE]    Read stdin when FILE is omitted.
       santa [options] -e SOURCE
       santa [--output FORMAT] --version
  -e, --eval SOURCE     Run source supplied on the command line
  -t, --test            Run test sections
  -s, --slow            Include @slow tests with --test
  -o, --output FORMAT   text (default), json or jsonl
  -v, --version         Print version
  -h, --help            Print help
      --emit-wasm FILE  Compile without executing, embedding linked modules
  santa fmt [args]      Forward to Tinsel
  santa check [args]    Forward to Tinsel`;

function options(adapter, args) {
  const opts = { core: adapter === "santa-core", transport: adapter === "santa-transport" };
  const usage = () => {
    throw new Error("Invalid invocation. See santa --help.");
  };
  if (args.length === 1 && ["-h", "--help"].includes(args[0])) return { help: true };
  while (args.length) {
    const a = args.shift();
    if (["-v", "--version"].includes(a) && !opts.version) opts.version = true;
    else if (["-t", "--test"].includes(a) && !opts.test) opts.test = true;
    else if (["-s", "--slow"].includes(a) && !opts.slow) opts.slow = true;
    else if (["-e", "--eval"].includes(a) && opts.inline === undefined && args.length)
      opts.inline = args.shift();
    else if (["-o", "--output"].includes(a) && opts.format === undefined && args.length)
      opts.format = args.shift();
    else if (a === "--emit-wasm" && opts.emit === undefined && args.length && args[0] !== "")
      opts.emit = args.shift();
    else if (a === "--" && args.length === 1) opts.file = args.shift();
    else if (!a.startsWith("-") && !args.length) opts.file = a;
    else usage();
  }
  opts.format ??= "text";
  if (
    !["text", "json", "jsonl"].includes(opts.format) ||
    (opts.slow && !opts.test) ||
    (opts.test && opts.emit) ||
    (opts.inline !== undefined && opts.file !== undefined) ||
    (opts.version && (opts.test || opts.file !== undefined || opts.inline !== undefined || opts.emit))
  )
    usage();
  return opts;
}
function printInfo(opt, name) {
  if (opt.help) {
    console.log(help(name));
    return true;
  }
  if (opt.version) {
    console.log(
      opt.format === "text" ? name + " 2.0.0" : JSON.stringify({ reindeer: name, version: "2.0.0" }),
    );
    return true;
  }
  return false;
}

let engine;
function main(adapter, args, write) {
  const opt = options(adapter, args);
  if (printInfo(opt, "Dasher")) return 0;
  const root = path.resolve(__dirname, "../build");
  const override = opt.core && process.env.SANTA_CONFORMANCE_LIBRARY;
  opt.optimized = !override;
  opt.std = cli.decode(fs.readFileSync(override || path.join(root, "standard.santa")));
  opt.source =
    opt.inline !== undefined
      ? opt.inline.replace(/^\uFEFF/, "")
      : cli.decode(fs.readFileSync(opt.file ?? 0));
  opt.signatures = fs.readFileSync(path.join(root, "arguments.txt"), "utf8");
  opt.template = fs.readFileSync(path.join(root, "dasher.wasm"));
  engine ??= new WebAssembly.Module(opt.template);
  return cli(opt, engine, write);
}
if (require.main === module) {
  try {
    process.exitCode = main(process.argv[2], process.argv.slice(3));
  } catch (error) {
    if (
      error instanceof WebAssembly.RuntimeError ||
      error instanceof WebAssembly.CompileError ||
      error instanceof TypeError
    )
      throw error;
    console.error("Dasher: " + error.message);
    process.exitCode = 1;
  }
}
module.exports = main;
module.exports.options = options;
module.exports.printInfo = printInfo;
