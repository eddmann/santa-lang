const fs = require("node:fs"),
  path = require("node:path");
const { spawnSync } = require("node:child_process");
const Dasher = require("./bridge.js");
function dasherCli(opts, module, output) {
  let status = 0;
  const base = opts.file ? path.dirname(path.resolve(opts.file)) : process.cwd();
  const decode = (b) => new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(b);

  function get(url, session) {
    const u = new URL(url);
    if (!["http:", "https:"].includes(u.protocol) || u.username || u.password) return null;
    if (opts.transport) {
      if (u.origin === "https://adventofcode.com") {
        const mock = new URL(process.env.SANTA_CONFORMANCE_AOC_ORIGIN);
        if (mock.hostname !== "127.0.0.1" || mock.protocol !== "http:") return null;
        url = mock.origin + u.pathname + u.search;
      } else if (u.hostname !== "127.0.0.1") return null;
    } else url = u.href;
    const args = [
      "-q",
      "--silent",
      "--proto",
      "=http,https",
      "--max-time",
      "20",
      "--write-out",
      "\n%{http_code}\n%{redirect_url}",
    ];
    if (opts.transport || u.hostname === "127.0.0.1") args.push("--noproxy", "*");
    if (session) {
      if (/[\r\n\0]/.test(session) || u.origin !== "https://adventofcode.com") return null;
      args.push("--header", "@-");
    }
    args.push("--", url);
    const env = { ...process.env };
    delete env.SANTA_CLI_SESSION_TOKEN;
    const r = spawnSync("curl", args, {
      env,
      input: session ? "Cookie: session=" + session + "\n" : "",
      maxBuffer: 128 * 1024 * 1024,
    });
    if (r.status !== 0) return null;
    const data = r.stdout,
      redirect = data.lastIndexOf(10),
      status = data.lastIndexOf(10, redirect - 1);
    return {
      code: Number(data.subarray(status + 1, redirect)),
      location: data.subarray(redirect + 1).toString(),
      body: data.subarray(0, status),
    };
  }
  // A short write must never leave an apparently valid cached puzzle.
  // Publish a completed sibling file atomically, without replacing an existing cache.
  function cacheResponse(cache, body) {
    const temporary = cache + "." + require("node:crypto").randomUUID();
    const fd = fs.openSync(temporary, "wx", 0o600);
    try {
      try {
        fs.writeFileSync(fd, body);
      } finally {
        fs.closeSync(fd);
      }
      fs.linkSync(temporary, cache);
    } finally {
      fs.unlinkSync(temporary);
    }
  }
  function read(name) {
    try {
      if (name.startsWith("aoc://")) {
        const match = /^aoc:\/\/([0-9]{4})\/([0-9]+)$/.exec(name);
        if (!match) return null;
        const year = Number(match[1]),
          day = Number(match[2]);
        if (year < 2015 || day < 1 || day > 25) return null;
        const cache = path.join(base, "aoc" + year + "_day" + day + ".input");
        try {
          return decode(fs.readFileSync(cache));
        } catch (e) {
          if (!["ENOENT", "EISDIR"].includes(e.code)) return null;
        }
        const token = process.env.SANTA_CLI_SESSION_TOKEN;
        if (!token) return null;
        const r = get("https://adventofcode.com/" + year + "/day/" + day + "/input", token);
        if (!r || r.code < 200 || r.code >= 300) return null;
        const text = decode(r.body);
        try {
          cacheResponse(cache, r.body);
        } catch {}
        return text;
      }
      if (/^https?:\/\//i.test(name)) {
        let url = name;
        for (let i = 0; i <= 5; i++) {
          const r = get(url);
          if (!r) return null;
          if (r.code >= 200 && r.code < 300) return decode(r.body);
          if (![301, 302, 303, 307, 308].includes(r.code) || !r.location) return null;
          url = r.location;
        }
        return null;
      }
      return decode(fs.readFileSync(path.resolve(base, name)));
    } catch {
      return null;
    }
  }
  function line(s, fd = 1) {
    if (output) return output(s + "\n", fd);
    const bytes = Buffer.from(s + "\n");
    for (let i = 0; i < bytes.length; ) i += fs.writeSync(fd, bytes, i, bytes.length - i);
  }
  const batch = opts.format === "json",
    streaming = opts.format === "jsonl",
    textMode = !batch && !streaming;
  const emit = (x) => line(JSON.stringify(x));
  function change(items) {
    if (streaming)
      emit(
        items.map(([path, value]) => ({
          op: path === "/console/-" || path === "/error" ? "add" : "replace",
          path,
          value,
        })),
      );
  }
  const epoch = opts.epoch ?? 0;
  const time = () => Math.floor(performance.now() - epoch) + (opts.elapsed ?? 0);
  const events = [];
  function puts(message) {
    const event = { message, timestamp_ms: time() };
    events.push(event);
    if (textMode) line(message);
    change([["/console/-", event]]);
  }

  const paths = new Map([["", opts.file && path.resolve(opts.file)]]);
  const modules = new Map([["", opts.source]]);
  const runner = Dasher(module, {
    read,
    puts,
    signatures: opts.signatures,
    source(from, relative) {
      const parent = paths.get(from);
      if (!parent) return null;
      const full = path.resolve(path.dirname(parent), relative);
      const label = full === paths.get("") ? "" : path.relative(base, full);
      paths.set(label, full);
      try {
        if (!modules.has(label)) modules.set(label, decodeSource(fs.readFileSync(full)));
        return { path: label, source: modules.get(label) };
      } catch {
        return null;
      }
    },
  });
  try {
    if (opts.artifact) runner.start();
    else runner.compile(opts.source, opts.std, opts.core, opts.optimized);
    if (opts.emit) {
      fs.writeFileSync(opts.emit, runner.emit(opts.template), { flag: "wx" });
      return 0;
    }
  } catch (e) {
    if (e.type !== "error") throw e;
    if (textMode) printError(e, opts.file, runner.data, line);
    else emit(e);
    return 2;
  }
  const { display, entry } = runner;
  const parts = (o) => ["part_one", "part_two"].filter((n) => o[n] !== undefined);
  function run() {
    const type = opts.test ? "test" : parts(entry).length ? "solution" : "script";
    const result = { type, status: "pending", console: events };
    if (type === "script") Object.assign(result, { value: null, duration_ms: null });
    if (type === "solution")
      for (const part of parts(entry))
        result[part] = { status: "pending", value: null, duration_ms: null };
    if (type === "test") {
      result.success = null;
      result.summary = { total: entry.tests.length, passed: 0, failed: 0, skipped: 0 };
      result.tests = entry.tests.map((test, i) => {
        const record = { index: i + 1, slow: test.slow, status: "pending" };
        if (opts.slow || !test.slow) for (const p of parts(test)) record[p] = null;
        return record;
      });
    }
    if (streaming) emit(result);
    change([["/status", "running"]]);
    const final = [];
    if (type === "test") {
      const summary = result.summary;
      for (const [i, fixture] of entry.tests.entries()) {
        const record = result.tests[i],
          prefix = "/tests/" + i;
        let outcome;
        if (fixture.slow && !opts.slow) {
          outcome = "skipped";
          record.status = "skipped";
        } else {
          change([[prefix + "/status", "running"]]);
          const env = runner.setup(fixture);
          outcome = "passed";
          for (const name of parts(fixture)) {
            const assertion = env.assert(name);
            record[name] = assertion;
            if (!assertion.passed) outcome = "failed";
          }
          record.status = "complete";
        }
        summary[outcome]++;
        change([
          [prefix, record],
          ["/summary/" + outcome, summary[outcome]],
        ]);
        if (textMode) {
          line("Test " + (i + 1) + ": " + outcome);
          if (outcome === "failed")
            for (const p of parts(fixture)) {
              const a = record[p];
              if (!a.passed) line("  " + p + " expected " + a.expected + ", got " + a.actual);
            }
        }
      }
      if (textMode)
        line(
          "Total " +
            summary.total +
            ", passed " +
            summary.passed +
            ", failed " +
            summary.failed +
            ", skipped " +
            summary.skipped,
        );
      result.success = summary.failed === 0;
      if (!result.success) status = 3;
      final.push(["/success", result.success]);
    } else {
      const start = time(),
        env = runner.setup();
      if (type === "script") {
        result.value = display(env.result);
        result.duration_ms = time() - start;
        final.push(["/value", result.value], ["/duration_ms", result.duration_ms]);
        if (textMode) line(result.value);
      } else
        for (const p of parts(entry)) {
          change([["/" + p + "/status", "running"]]);
          const at = time(),
            value = display(env.part(p));
          result[p] = { status: "complete", value, duration_ms: time() - at };
          change([["/" + p, result[p]]]);
          if (textMode) line((p === "part_one" ? "Part one: " : "Part two: ") + value);
        }
    }
    result.status = "complete";
    change([...final, ["/status", "complete"]]);
    if (batch) emit(result);
  }
  try {
    run();
  } catch (e) {
    if (e.type !== "error") throw e;
    if (batch) emit(e);
    else if (streaming) {
      const { type, ...payload } = e;
      change([
        ["/status", "error"],
        ["/error", payload],
      ]);
    } else printError(e, opts.file, runner.data, line);
    status = 2;
  }
  return status;
}

function printError(error, entry, data, line) {
  const { line: row, column, file } = error.location;
  const source = file || entry;
  const p = source ? "in " + source + "," : "at";
  line(error.code + " error " + p + " line " + row + ", column " + column + "\n", 2);
  const sourceLine = data.files[file || ""]?.split(/\r\n|\n|\r/)[row - 1]?.replace(/\t/g, " ");
  if (
    sourceLine !== undefined &&
    !sourceLine.includes("\uD800") &&
    Array.from(sourceLine).length <= 100
  ) {
    const lead = "  " + row + " | ";
    const width =
      data.sites.find(([r, c, , f]) => r === row && c === column && f === (file || ""))?.[2] ??
      1;
    line(lead + sourceLine, 2);
    line(" ".repeat(lead.length + column - 1) + "^".repeat(width), 2);
  }
  line(error.message, 2);
  if (error.stack.length > 1)
    for (const f of error.stack) {
      line(
        "  in " +
          f.function +
          ", " +
          (f.file ? f.file + ", " : "") +
          "line " +
          f.line +
          ", column " +
          f.column,
        2,
      );
    }
}

function decodeSource(bytes) {
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    // Preserve valid scalars before the first malformed octet so the
    // compiler can issue its normal syntax diagnostic at that position.
    const decoder = new TextDecoder("utf-8", { fatal: true });
    let s = "";
    try {
      for (let i = 0; i < bytes.length; i++)
        s += decoder.decode(bytes.subarray(i, i + 1), { stream: true });
      s += decoder.decode();
    } catch {
      return s + "\uD800";
    }
    return s;
  }
}
module.exports = dasherCli;
module.exports.decode = decodeSource;
module.exports.printError = printError;
if (require.main === module) {
  const file = process.argv[2];
  process.exitCode = dasherCli(
    {
      file,
      format: process.argv[3] || "text",
      artifact: true,
      signatures: fs.readFileSync(path.resolve(__dirname, "../build/arguments.txt"), "utf8"),
      test: process.argv.includes("--test"),
      slow: process.argv.includes("--slow"),
    },
    fs.readFileSync(file),
  );
}
