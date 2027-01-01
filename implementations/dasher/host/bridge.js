// WasmGC handles cross the boundary only to exchange files, render
// diagnostics and present results. Each invocation has a fresh instance.
"use strict";
function Dasher(module, io = {}) {
  const sources = Object.create(null);
  const x = new WebAssembly.Instance(
    module instanceof WebAssembly.Module ? module : new WebAssembly.Module(module),
    {
      io: {
        read(path) {
          const result = io.read?.(text(path));
          return result == null ? null : string(result);
        },
        puts(s) {
          io.puts?.(text(s));
        },
        source(from, name) {
          const file = io.source?.(text(from), text(name));
          if (!file) return null;
          const pair = x.new(2);
          x.set(pair, 0, string(file.path));
          sources[file.path] = file.source;
          x.set(pair, 1, string(file.source));
          return pair;
        },
      },
    },
  ).exports;
  const { get, len } = x;
  function string(s) {
    const offset = x.heap.value,
      need = offset + s.length * 4 - x.memory.buffer.byteLength;
    if (need > 0) x.memory.grow(Math.ceil(need / 65536));
    const points = new Uint32Array(x.memory.buffer, offset, s.length);
    let n = 0;
    for (const c of s) points[n++] = c === "\uD800" ? 0x110000 : c.codePointAt(0);
    return x.string(n);
  }
  function text(handle) {
    if (handle == null) return "";
    let result = "",
      words = [];
    for (let i = 1, n = len(handle); i < n; i++) {
      words.push(get(handle, i));
      if (words.length === 4096) {
        result += String.fromCodePoint(...words);
        words = [];
      }
    }
    return result + String.fromCodePoint(...words);
  }

  const part = { part_one: 2, part_two: 3 };
  const describe = (handle) => {
    const fields = { handle, slow: !!get(handle, 5) };
    for (const [name, idx] of Object.entries(part)) if (get(handle, idx) !== null) fields[name] = idx;
    return fields;
  };
  const readArray = (a) => (a == null ? [] : Array.from({ length: len(a) }, (_, i) => get(a, i)));
  const typeNames = [
    "Nil",
    "Boolean",
    "Integer",
    "Decimal",
    "String",
    "List",
    "Set",
    "Dictionary",
    "BoundedRange",
    "UnboundedRange",
    "LazySequence",
    "Function",
  ];
  const labels = {
    Nil: "nil",
    Integer: "an Integer",
    Decimal: "a Decimal",
    Boolean: "a Boolean",
    String: "a String",
    List: "a List",
    Set: "a Set",
    Dictionary: "a Dictionary",
    BoundedRange: "a range",
    UnboundedRange: "a range",
    LazySequence: "a lazy sequence",
    Function: "a function",
    Range: "a range",
    Number: "a number",
    Iterable: "a collection or sequence",
    Sequence: "a sequence",
    Lazy: "a lazy sequence",
  };
  const type = (value) => labels[typeNames[x.tag(value)]];
  const quote = (name) => "`" + name + "`";
  const signatures = Object.fromEntries(
    (io.signatures || "")
      .trim()
      .split("\n")
      .filter(Boolean)
      .map((row) => {
        const [name, ...args] = row.split(/\s+/);
        return [name, args];
      }),
  );
  function argument(name, args) {
    const sig = name === "read" ? ["String"] : signatures[name];
    if (sig?.length)
      for (const [i, arg] of args.entries()) {
        const types = sig[Math.min(i, sig.length - 1)].replace(/^\.\./, "").split("|");
        const actual = typeNames[x.tag(arg)];
        const groups = {
          Number: [2, 3],
          Range: [8, 9],
          Lazy: [10],
          Iterable: [4, 5, 6, 7, 8, 9, 10],
          Sequence: [4, 5, 6, 8, 9, 10],
        };
        if (types.some((t) => t === "Value" || t === actual || groups[t]?.includes(x.tag(arg))))
          continue;
        const words = types.map((t, i) => (i ? labels[t].replace(/^an? /, "") : labels[t]));
        const last = words.pop();
        return (
          quote(name) +
          " needs " +
          (words.length ? words.join(", ") + " or " : "") +
          last +
          ", but got " +
          type(arg) +
          "."
        );
      }
    return quote(name) + " got a value of the wrong type.";
  }
  function suggest(name, file) {
    let best = "",
      limit = name.length < 3 ? 0 : name.length < 5 ? 1 : 2;
    const words = readArray(get(file, 2)).map(text).concat(Object.keys(signatures), "puts", "read");
    for (const word of words) {
      if (word === name || Math.abs(word.length - name.length) > limit) continue;
      let row = Array.from({ length: name.length + 1 }, (_, i) => i);
      for (let i = 0; i < word.length; i++) {
        const next = [i + 1];
        for (let j = 0; j < name.length; j++)
          next.push(Math.min(row[j + 1] + 1, next[j] + 1, row[j] + Number(word[i] !== name[j])));
        row = next;
      }
      if (row.at(-1) <= limit) {
        best = word;
        limit = row.at(-1) - 1;
      }
    }
    return best ? " Did you mean " + quote(best) + "?" : "";
  }
  function message(code, record, origin, site) {
    if (
      record !== null &&
      typeof get(record, 0) === "number" &&
      get(record, 0) === 4 &&
      ["Syntax", "Section", "Import", "Numeric"].includes(code)
    )
      return text(record);
    const d = readArray(record),
      name = origin && text(get(origin, 0)),
      q = quote(name || "");
    // A failed explicit require carries a distinct record even when its
    // requested error code normally needs an operand or an argument list.
    if (d.length === 5) return "A `require` check failed.";
    switch (code) {
      case "Name":
        return d[1]
          ? quote(text(d[0])) + " has no value yet."
          : "Unknown name " +
              quote(text(d[0])) +
              "." +
              suggest(text(d[0]), get(x.files.value, get(site, 0)));
      case "Immutable":
        return "Cannot change " + quote(text(d[0])) + ". Declare it with `let mut` to allow that.";
      case "Arity":
        if (!record) return "A `require` check failed.";
        return (
          (d[0] ? quote(text(d[0])) : "This function") +
          " takes " +
          (d[1] === 0 ? "no arguments" : d[1] === 1 ? "1 argument" : d[1] + " arguments") +
          ", but got " +
          d[2] +
          "."
        );
      case "Hash":
        return record
          ? "Cannot use " + type(d[0]) + " as a key or a Set member."
          : "A `require` check failed.";
      case "Control":
        return d[0] ? "`break` has nothing to stop." : "`return` has no function to leave.";
      case "Type":
      case "Pattern":
        if (!record)
          return code === "Type"
            ? argument(name, origin ? readArray(get(origin, 1)) : [])
            : q + " got a value of the wrong shape.";
        if (d.length === 1) return "Cannot call " + type(d[0]) + ".";
        if (d.length === 2 && typeof d[0] === "number") {
          const expected = typeNames[d[0]],
            actual = typeNames[x.tag(d[1])];
          const bothRanges = expected.endsWith("Range") && actual.endsWith("Range");
          const describe = (tag) =>
            bothRanges ? (tag === "BoundedRange" ? "a bounded range" : "an open range") : labels[tag];
          return "Expected " + describe(expected) + ", but got " + describe(actual) + ".";
        }
        if (d.length === 4 && d[1] === null) return "Cannot spread " + type(d[0]) + ".";
        if (text(d[0]) === "[]") return "Cannot look up " + type(d[2]) + " in " + type(d[1]) + ".";
        return (
          "Cannot use " +
          quote(text(d[0])) +
          " on " +
          type(d[1]) +
          (d.length > 2 ? " and " + type(d[2]) : "") +
          "."
        );
      case "Empty":
        return q + " needs at least one item.";
      case "Domain":
        return (record ? quote(text(d[0])) : q) + " got a value out of range.";
      case "Regex":
        return q + " got an invalid pattern.";
      case "Numeric":
        return "This number is out of range.";
      case "ZeroDivision":
        return "Cannot divide by zero.";
      default:
        return "Execution exceeds the available stack or storage.";
    }
  }
  const data = { files: sources, sites: [] };
  function position(site) {
    if (!site) return { line: 1, column: 1 };
    const f = get(x.files.value, get(site, 0)),
      file = text(get(f, 0));
    const raw = (sources[file] ??= text(get(f, 1)));
    const prefix = Array.from(raw)
      .slice(0, get(site, 1))
      .join("")
      .split(/\r\n|\r|\n/);
    const line = prefix.length,
      column = Array.from(prefix.at(-1)).length + 1;
    data.sites.push([line, column, len(site) > 2 ? get(site, 2) : 1, file]);
    return file && file !== "#" ? { line, column, file } : { line, column };
  }
  function diagnostic(e) {
    if (
      e instanceof RangeError ||
      (e instanceof WebAssembly.RuntimeError && /stack|allocation|array is too large/i.test(e.message))
    ) {
      return {
        type: "error",
        code: "Resource",
        message: "Execution exceeds the available stack or storage.",
        location: position(null),
        stack: [{ function: "<top-level>", ...position(null) }],
      };
    }
    if (!(e instanceof WebAssembly.Exception) || !e.is(x.exception)) throw e;
    const a = e.getArg(x.exception, 0),
      transfer = get(a, 0) === 14;
    const code = transfer ? "Control" : text(get(a, 1));
    let site = get(a, transfer ? 3 : 2),
      frame = get(a, 4);
    const location = position(site),
      stack = [];
    const msg = transfer
      ? get(a, 1)
        ? "`break` has nothing to stop."
        : "`return` has no function to leave."
      : message(code, get(a, 3), get(a, 5), site);
    for (; frame; frame = get(frame, 2)) {
      stack.push({ function: text(get(frame, 0)) || "<lambda>", ...position(site) });
      site = get(frame, 1);
    }
    stack.push({ function: "<top-level>", ...position(site) });
    return { type: "error", code, message: msg, location, stack: compiling ? [] : stack };
  }
  function invoke(fn, ...args) {
    try {
      return fn(...args);
    } catch (e) {
      throw diagnostic(e);
    }
  }
  let compiling = false;
  const api = {
    data,
    exports: x,
    compile(source, std, core, optimized) {
      sources[""] = source;
      compiling = true;
      try {
        invoke(x.compile, string(std), string(source), +!core, +optimized);
      } finally {
        compiling = false;
      }
      return api;
    },
    start() {
      invoke(x.start);
      return api;
    },
    emit(template) {
      const start = x.heap.value,
        need = start + template.length - x.memory.buffer.byteLength;
      if (need > 0) x.memory.grow(Math.ceil(need / 65536));
      new Uint8Array(x.memory.buffer, start, template.length).set(template);
      const size = invoke(x.emit, template.length);
      return new Uint8Array(x.memory.buffer, start, size).slice();
    },
    get entry() {
      const entry = describe(x.entry.value);
      entry.tests = readArray(get(entry.handle, 4)).map(describe);
      return entry;
    },
    display(value) {
      return text(invoke(x.show, value));
    },
    setup(test) {
      const result = invoke(x.setup, test?.handle ?? null);
      return {
        result,
        part(name) {
          return invoke(x.part, part[name]);
        },
        assert(name) {
          const row = invoke(x.check, test.handle, part[name]);
          return { expected: text(get(row, 0)), actual: text(get(row, 1)), passed: !!get(row, 2) };
        },
      };
    },
  };
  return api;
}
if (typeof module !== "undefined") module.exports = Dasher;
