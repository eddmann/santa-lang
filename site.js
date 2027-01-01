const $ = (sel, base = document) => base.querySelector(sel);
const root = document.body.dataset.root;
const isPlayground = document.body.dataset.page === "playground";
$("#theme").onclick = () => {
  const mode =
    document.documentElement.dataset.theme === "dark" ? "light" : "dark";
  document.documentElement.dataset.theme = mode;
  try {
    localStorage.theme = mode;
  } catch {}
};
$("#menu").onclick = () => {
  $("#menu").setAttribute("aria-expanded", $("#nav").classList.toggle("open"));
};
// Moving focus is enough. A fragment would replace the program in a playground
// link, and the error page's base URL would send it to the homepage.
$(".skip").onclick = (e) => {
  e.preventDefault();
  $("#main").focus();
};
const finder = $("#finder"),
  search = $("input", finder);
let pages;
async function openSearch() {
  finder.showModal();
  search.focus();
  search.select();
  try {
    pages ??= await (await fetch(root + "search.json")).json();
    search.oninput();
  } catch {
    $("#matches").textContent = "Search unavailable. Please reload this page.";
  }
}
search.oninput = () => {
  if (!pages) return;
  const q = search.value.trim().toLowerCase();
  const hits = pages.filter(([label, group, , aliases = ""]) =>
    (label + " " + group + " " + aliases).toLowerCase().includes(q),
  );
  const score = ([label]) =>
    label.toLowerCase() === q ? 0 : label.toLowerCase().startsWith(q) ? 1 : 2;
  const list = hits
    .sort((a, b) => score(a) - score(b))
    .slice(0, 30)
    .map(([label, group, url]) => {
      const a = document.createElement("a"),
        s = document.createElement("small");
      s.textContent = group;
      a.textContent = label;
      a.append(s);
      a.href = root + url;
      a.onclick = () => finder.close();
      return a;
    });
  $(".search-count", finder).textContent = hits.length
    ? hits.length + (hits.length === 1 ? " result." : " results.") + " Use the arrow keys to explore."
    : "No results.";
  $("#matches").replaceChildren(
    ...(list.length ? list : ["No results. Try a function name."]),
  );
};
finder.onkeydown = (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    finder.close();
    return;
  }
  if (e.target === search && e.key === "Enter") {
    e.preventDefault();
    $("#matches a")?.click();
  }
  if (!["ArrowDown", "ArrowUp"].includes(e.key)) return;
  const results = [...finder.querySelectorAll("#matches a")];
  if (!results.length || (e.target !== search && !results.includes(e.target))) return;
  e.preventDefault();
  const items = [search, ...results];
  const step = e.key === "ArrowDown" ? 1 : -1;
  items[(items.indexOf(e.target) + step + items.length) % items.length].focus();
};
$("#search").onclick = openSearch;
$("button", finder).onclick = () => finder.close();
finder.onclick = (e) => {
  if (e.target === finder) finder.close();
};
document.addEventListener("keydown", (e) => {
  if (
    (e.key === "/" && !/TEXTAREA|INPUT/.test(e.target.tagName)) ||
    ((e.metaKey || e.ctrlKey) && e.key === "k")
  ) {
    e.preventDefault();
    openSearch();
  }
  if (e.key === "Escape") {
    $("#nav").classList.remove("open");
    $("#menu").setAttribute("aria-expanded", "false");
  }
});

// A pasted puzzle input needs no colour, and building a node per token would
// make each keystroke wait.
const colourLimit = 10000;
function highlight(target, src, sleigh = false) {
  if (src.length > colourLimit) {
    target.textContent = src;
    return;
  }
  const tokens = sleigh
    ? /(;[^\n]*|"(?:\\.|[^"\\])*"|\b(?:let|mut|macro|fn|do|match|if-let|if|return|break|import|true|false|nil)\b|\b\d+(?:\.\d+)?|\|>|>>|\.\.=|\.\.|,@?|[`']|(?<=\()[^\s()\[\]{}";,`']+)/g
    : /(\/\/[^\n]*|"(?:\\.|[^"\\])*"|\b(?:let|mut|match|if|else|return|break|import|true|false|nil)\b|\b\d+(?:\.\d+)?|\|>|>>|\.\.=|\.\.|\b\w+\??(?=\()|(?<=\|> )\w+\??)/g;
  const nodes = src.split(tokens).map((s, i) => {
    if (i % 2 === 0) return document.createTextNode(s);
    const entry = target.hasAttribute("data-definition") && /^[a-z]/.test(s)
      ? document.getElementById("fn-" + s.replace("?", "-predicate")) : null;
    const el = document.createElement(entry ? "a" : "span");
    if (entry) el.href = "#" + entry.id;
    el.className = s.startsWith(sleigh ? ";" : "//")
      ? "comment"
      : s[0] === '"'
        ? "string"
        : /^\d/.test(s)
          ? "number"
          : /^[.|>]/.test(s)
            ? "op"
            : /^(let|mut|macro|fn|do|if-let|match|if|else|return|break|import|nil|false|true)$/.test(s)
              ? "keyword"
              : "call";
    el.textContent = s;
    return el;
  });
  target.replaceChildren(...nodes);
}
async function copy(button, text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    window.prompt("Copy to clipboard", text);
    return;
  }
  // A second click must not mistake "Copied!" for the button's own label.
  button.label ??= button.innerHTML;
  button.textContent = "Copied!";
  clearTimeout(button.restore);
  button.restore = setTimeout(() => (button.innerHTML = button.label), 1200);
}
// Santa permits literal control characters and has no JSON-style Unicode escapes.
function santaString(text) {
  return '"' + text.replaceAll("\\", "\\\\").replaceAll('"', '\\"').replaceAll("\r", "\\r").replaceAll("\n", "\\n") + '"';
}

// Cancel in-flight work on any edit, including a reset or navigation.
function workerTask(seconds = 8) {
  let current, timer, finish;
  function cancel() {
    current?.terminate();
    current = null;
    clearTimeout(timer);
  }
  function start(action, source, done, preview) {
    cancel();
    const worker = new Worker(root + "worker.js");
    const printed = [];
    current = worker;
    function deliver(data) {
      if (current !== worker) return;
      cancel();
      done(data);
    }
    // Keep what the program printed before it was cut short.
    finish = (reason) => deliver({ ok: false, output: [...printed, reason].join("\n") });
    worker.onmessage = ({ data }) => {
      if (current !== worker) return;
      if (data.ready) {
        // The limit covers the program, not the download.
        timer = setTimeout(() => finish(
          "Stopped after " + seconds + " seconds. Try a smaller input."), seconds * 1000);
      } else if ("print" in data) printed.push(data.print);
      else if (data.preview) preview(data.preview);
      else if (data.stopped) finish(data.stopped);
      else deliver(data);
    };
    worker.onerror = () => deliver({ ok: false, output: "Unable to start the worker." });
    if (action.startsWith("sleigh-")) source = santaString(source);
    worker.postMessage({ action, source });
  }
  return { cancel, start, stop: () => finish("Stopped"), busy: () => Boolean(current) };
}

// The VM prints String values as literals. Only art examples request text display.
function drawingText(result) {
  if (result.ok && result.output.startsWith('"')) {
    try {
      const value = JSON.parse(result.output);
      if (typeof value === "string") return value;
    } catch {
      // Edited programs can also write to the console or return other values.
    }
  }
  return result.output;
}

function resized(drawing, size) {
  return drawing.source.replace(/^let [a-z]+ = \d+/, "let " + drawing.param + " = " + size);
}

function adjust(controls, drawing, size, change) {
  const less = $("[data-less]", controls), more = $("[data-more]", controls);
  less.disabled = size <= drawing.min;
  more.disabled = size >= drawing.max;
  less.onclick = () => change(size - 1);
  more.onclick = () => change(size + 1);
  $("span", controls).textContent = drawing.param + " " + size;
}

function initDrawing(panel) {
  const drawing = JSON.parse($("script", panel).textContent);
  const task = workerTask();
  const preview = $("pre", panel);
  const link = $("a", panel);
  function setSize(size) {
    adjust($(".adjust", panel), drawing, size, setSize);
    link.href = root + "playground/#" + new URLSearchParams({ example: drawing.name, size });
    preview.setAttribute("aria-busy", "true");
    const source = resized(drawing, size);
    highlight($("details code", panel), source);
    task.start("run", source, (result) => {
      preview.setAttribute("aria-busy", "false");
      preview.classList.toggle("error", !result.ok);
      preview.textContent = drawingText(result);
      preview.setAttribute("aria-label", result.ok
        ? drawing.label + ", " + drawing.param + " " + size : result.output);
    });
  }
  highlight($("details code", panel), drawing.source);
  adjust($(".adjust", panel), drawing, drawing.size, setSize);
}
document.querySelectorAll("[data-drawing]").forEach(initDrawing);

function initPipeline(panel) {
  const input = $("#totals", panel);
  const stages = [...panel.querySelectorAll("[data-stage]")];
  const output = $("samp", panel);
  const task = workerTask();
  let current = stages.length - 1;
  let delay;
  function update() {
    clearTimeout(delay);
    task.cancel();
    stages.forEach((button, i) => {
      button.setAttribute("aria-pressed", i === current);
      button.classList.toggle("pending", i > current);
    });
    // The input is data. Only the fixed stages can contribute executable code.
    const prefix = stages.slice(0, current + 1).map(b => b.dataset.stage);
    const program = [santaString(input.value), ...prefix].join("\n  |> ");
    $("[data-open-stage]", panel).href = root + "playground/#" + new URLSearchParams({code: program});
    output.textContent = "Running…";
    delay = setTimeout(() => {
      task.start("run", program, ({ output: value }) => { output.textContent = value; });
    }, 100);
  }
  input.oninput = update;
  stages.forEach((button, i) => {
    highlight($("code", button), "|> " + button.dataset.stage);
    button.onclick = () => { current = i; update(); };
  });
  update();
}
if ($(".pipeline")) initPipeline($(".pipeline"));

// Use the successful program output to paint the same rows in the landscape.
// The canvas shares the pixel grid of winter.png.
function drawPine(text) {
  const canvas = $("#pine");
  if (!canvas) return;
  const rows = text.trimEnd().split("\n");
  if (!rows.length || rows.length > 12 || !rows.every(r => /^ *\*{1,23}$/.test(r))) return;
  const ctx = canvas.getContext("2d");
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  const block = (x, y, w, h, colour) => {
    ctx.fillStyle = colour;
    ctx.fillRect(282 + x, y, w, h);
  };
  block(-14, 106, 29, 2, "#adcbe0");
  block(-2, 97, 5, 10, "#7a4338");
  rows.forEach((line, i) => {
    const width = line.trim().length;
    const y = 102 - (rows.length - i) * 5;
    block(-width, y, width * 2 + 1, 5, "#0b4348");
    block(-width, y, width + 1, 4, "#13816c");
    block(1 - width, y, width * 2 - 1, 1, "#ecfaff");
    if (i > 0) block(i % 2 ? 1-width : width-2, y+2, 2, 2, i%2 ? "#ff5741" : "#ffe277");
  });
  const tip = 99 - rows.length * 5;
  block(-3, tip, 7, 2, "#ffb63b");
  block(-1, tip-2, 3, 6, "#ffde66");
}

const entry = "main.santa";
const importExample = {
  name: "File imports", hash: "#project=imports", value: "42",
  source: 'let #{double} = import "./math.santa"\n\n1..=6 |> map(double) |> sum',
  files: { "math.santa": "let double = _ * 2\n\n#{double}" },
};

function validFile(path) {
  return path.endsWith(".santa") && !/[\\\x00-\x1f]/.test(path) &&
    path.split("/").every((part) => part && part !== "." && part !== "..");
}

// Dancer starts a diagnostic with a header such as "Type error in lib/a.santa,
// line 3, column 15" or "at line 3, column 15" for main.santa. The source line
// and a caret follow. The program may have printed anything before it.
const diagnostic = /^\w+ error (?:at|in (.+),) line (\d+), column (\d+)\n\n((?: {2}\d+ \| .*\n +\^+\n)?)/gm;
const lastDiagnostic = (text) => [...text.matchAll(diagnostic)].at(-1);

// Messages wrap. The source line must not, or the caret would lose its place,
// so it scrolls on its own and starts with the caret in view.
function showOutput(target, text, ok = true) {
  target.textContent = text;
  const found = ok ? null : lastDiagnostic(text);
  if (!found?.[4]) return;
  const end = found.index + found[0].length;
  const excerpt = document.createElement("span");
  excerpt.className = "source-line";
  excerpt.textContent = found[4];
  target.replaceChildren(text.slice(0, end - found[4].length), excerpt, text.slice(end));
  if (excerpt.scrollWidth <= excerpt.clientWidth) return;
  excerpt.tabIndex = 0;
  const [line, marks] = found[4].split("\n");
  excerpt.scrollLeft = excerpt.scrollWidth * marks.indexOf("^") / Math.max(line.length, marks.length) -
    excerpt.clientWidth / 2;
}

// File state is local to this editor. Selecting a file is not an edit, so
// results stay on screen. Creating and removing files are.
function projectEditor(panel, input, { shown, edited }) {
  const tabs = $("[data-files]", panel);
  const add = $("[data-add-file]", panel);
  const remove = $("[data-remove-file]", panel);
  const form = $("#new-file", panel);
  const path = $("input", form);
  let files, active;

  function render() {
    tabs.replaceChildren(...Object.keys(files).map((name) => {
      const tab = document.createElement("button");
      tab.textContent = name;
      tab.title = name === entry ? "Entry file for Run, Run tests, Check, Wasm and Bytecode" : name;
      tab.setAttribute("aria-pressed", name === active);
      tab.onclick = () => open(name);
      return tab;
    }));
    input.setAttribute("aria-label", tabs.parentElement.hidden ? "Sleigh source code" : "Santa source code · " + active);
    const translate = $("[data-translate]");
    translate.disabled = Object.keys(files).length > 1;
    translate.title = translate.disabled ? "Translation needs a single file." :
      "Make a new draft. Comments and layout can change.";
    remove.hidden = active === entry;
    remove.title = "Remove " + active;
    const current = $('[aria-pressed="true"]', tabs);
    tabs.scrollLeft = current.offsetLeft - (tabs.clientWidth - current.offsetWidth) / 2;
  }
  tabs.onkeydown = (event) => {
    const keys = ["ArrowLeft", "ArrowRight", "Home", "End"];
    if (!keys.includes(event.key)) return;
    const buttons = [...tabs.querySelectorAll("button")];
    const current = buttons.indexOf(event.target);
    if (current === -1) return;
    event.preventDefault();
    const step = event.key === "ArrowLeft" ? -1 : 1;
    const next = event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1
      : (current + step + buttons.length) % buttons.length;
    buttons[next].focus();
  };
  function toggleForm(show) {
    form.hidden = !show;
    add.setAttribute("aria-expanded", show);
    path.setCustomValidity("");
    path.value = "";
    if (show) path.focus();
  }
  function show(name) {
    toggleForm(false);
    if (active === name) return;
    active = name;
    input.value = files[name];
    input.scrollTop = input.scrollLeft = 0;
    render();
    shown();
  }
  function open(name) {
    show(name);
    input.focus({preventScroll: true});
  }
  add.onclick = () => toggleForm(form.hidden);
  $("[data-cancel-file]", form).onclick = () => { toggleForm(false); add.focus(); };
  path.onkeydown = (event) => {
    if (event.key === "Escape") $("[data-cancel-file]", form).click();
  };
  path.oninput = () => path.setCustomValidity("");
  form.onsubmit = (event) => {
    event.preventDefault();
    const name = path.value.trim().replace(/^\.\//, "");
    if (!validFile(name) || Object.hasOwn(files, name)) {
      path.setCustomValidity(Object.hasOwn(files, name)
        ? "That file already exists." : "Enter a relative path such as lib/math.santa.");
      path.reportValidity();
      return;
    }
    files[name] = "";
    open(name);
    edited();
  };
  remove.onclick = () => {
    if (active === entry || !confirm("Remove " + active + " from this project?")) return;
    delete files[active];
    open(entry);
    edited();
  };
  return {
    reset(sample) {
      toggleForm(false);
      active = entry;
      files = { [entry]: sample.source, ...sample.files };
      render();
    },
    save() { files[active] = input.value; },
    snapshot() { return { entry, files }; },
    active: () => active,
    show,
  };
}

function initEditor(panel) {
  const samples = JSON.parse($("#samples").textContent);
  const select = $("select", panel),
    input = $("textarea", panel),
    pre = $("pre", panel),
    lines = $(".numbers", panel);
  const output = $("output", panel),
    run = $(".run", panel),
    runLabel = run.innerHTML;
  const task = workerTask();
  const undo = $("[data-undo]", panel);
  const controls = $("[data-controls]", panel);
  const selected = () => samples[select?.value ?? 0];
  const isSleigh = () => selected().dialect === "sleigh";
  const preview = $("[data-generated]", panel);
  const views = panel.querySelectorAll("[data-view]");
  let generated, view = 0;
  function showGenerated(code) {
    generated = code;
    if (!preview) return;
    preview.hidden = !code;
    views.forEach((button, i) => button.setAttribute("aria-pressed", !!code && view === i));
    if (!code) return preview.replaceChildren();
    preview.setAttribute("aria-label", views[view].textContent);
    highlight(preview, code[view], view === 0);
    preview.scrollTop = preview.scrollLeft = 0;
  }
  const wasmPanel = $("[data-wasm-panel]", panel);
  let artifact;
  function clearWasm() {
    if (!artifact) return;
    URL.revokeObjectURL(artifact.url);
    artifact = undefined;
    wasmPanel.hidden = true;
    $("[data-download-wasm]", panel).removeAttribute("href");
  }
  function showCalls({ calls, total, unavailable }) {
    const list = $("[data-wasm-calls]", wasmPanel);
    const detail = $("[data-wasm-detail]", wasmPanel);
    const helpers = {
      $em_other: "Check whether this is the program Dasher compiled into the module.",
      $em_fallback: "Evaluate the whole body if the program changed or the generated function was too large.",
      $em_reserve: "Reserve names so functions can refer to one another before all bindings are set.",
      $em_get: "Fetch a field of the linked program, such as an operand to evaluate next.",
      $em_literal: "Read a literal value from the linked program.",
      $em_lookup: "Look up the current value of a name in its environment.",
      $em_closure: "Create a function that keeps its surrounding bindings.",
      $em_bind: "Match the value against the let pattern and bind its names.",
      $em_writable: "Check that the assignment target is mutable and find its storage.",
      $em_assign: "Store the new value in the mutable binding.",
      $em_unary: "Apply a unary operator to its operand.",
      $em_binary: "Combine the two operands. A pipeline passes the left value to the function on the right.",
      $em_apply: "Evaluate the arguments and apply the function, possibly creating a partial application.",
      $em_load: "Load the linked import and return its value.",
      $em_eval: "Use the shared evaluator for an expression such as a branch or a pattern match.",
    };
    list.replaceChildren();
    $("[data-wasm-call-view]", wasmPanel).hidden = !calls?.length;
    if (!calls?.length) {
      detail.textContent = unavailable || "No direct calls in $run_entry.";
      return;
    }
    $("[data-wasm-count]", wasmPanel).textContent = calls.length === total
      ? total : "first " + calls.length + " of " + total;
    calls.forEach((target, i) => {
      const label = document.createElement("label");
      const radio = document.createElement("input");
      radio.type = "radio";
      radio.name = "entry-call";
      radio.checked = i === 0;
      radio.onchange = () => {
        detail.textContent = helpers[target] || (target.startsWith("$")
          ? "No description for this function." : "Function " + target + " has no name in this module.");
      };
      label.append(radio, "call " + target);
      list.append(label);
      if (radio.checked) radio.onchange();
    });
    list.scrollTop = 0;
  }
  function showWasm({ bytes, files, imports, functions, entrySize, instructions }) {
    const url = URL.createObjectURL(new Blob([bytes], { type: "application/wasm" }));
    artifact = { bytes, url };
    $("[data-download-wasm]", panel).href = url;
    $("[data-size]", wasmPanel).textContent = bytes.length.toLocaleString() + " bytes";
    $("[data-linked]", wasmPanel).textContent = files.join(", ");
    $("[data-entry-size]", wasmPanel).textContent = entrySize.toLocaleString();
    $("[data-functions]", wasmPanel).textContent = functions.toLocaleString();
    $("[data-host]", wasmPanel).textContent = imports.join(", ");
    wasmPanel.hidden = false;
    showCalls(instructions);
  }
  const bytecodeHelp = $("[data-bytecode-help]", panel);
  const analysis = $("[data-analysis]", panel);
  const project = isPlayground
    ? projectEditor(panel, input, { shown: paint, edited: () => input.oninput() }) : null;
  function reveal({ file = entry, line, column }) {
    project.show(file);
    // Positions count Unicode scalars. Textarea selections use UTF-16 offsets.
    const bom = input.value.startsWith("\uFEFF") ? 1 : 0;
    const rows = input.value.slice(bom).split("\n");
    const row = Array.from(rows[line - 1] ?? "");
    const offset = bom + rows.slice(0, line - 1).join("\n").length + (line > 1) +
      row.slice(0, column - 1).join("").length;
    // A single ? can be part of a name. Two begin the coalescing operator.
    const token = input.value.slice(offset).match(/^[a-zA-Z](?:\w|\?(?!\?))*/);
    input.focus();
    input.setSelectionRange(offset, offset + (token?.[0] || row[column - 1] || "").length);
    input.scrollTop = (line - 1) * parseFloat(getComputedStyle(input).lineHeight) - input.clientHeight / 2;
  }
  function locationButton(place, text) {
    const button = document.createElement("button");
    button.type = "button";
    const position = document.createElement("span");
    position.textContent = (place.file && place.file !== entry ? place.file + ":" : "") + place.line + ":" + place.column;
    button.append(position, text);
    button.onclick = () => reveal(place);
    return button;
  }
  function showFailure(text, place) {
    finish(text, false);
    if (!project) return;
    // Only the reader's diagnostic refers to the Sleigh editor. Dancer
    // reports runtime coordinates in the generated Santa instead.
    if (!place && isSleigh()) {
      if (generated) {
        view = 1;
        showGenerated(generated);
      }
      return;
    }
    const { files } = project.snapshot(), found = lastDiagnostic(text);
    if (!place && !found) return;
    place ??= {
      file: Object.hasOwn(files, found[1]) ? found[1] : entry,
      line: Number(found[2]), column: Number(found[3]),
    };
    $("[data-diagnostics]", analysis).replaceChildren(locationButton(place, "Show in the editor"));
    $("[data-types]", analysis).hidden = true;
    analysis.hidden = false;
  }
  function showReport({ diagnostics, types }) {
    project.show(entry);
    const { files } = project.snapshot();
    const count = diagnostics.length;
    finish(count ? count + (count === 1 ? " diagnostic" : " diagnostics") : "No diagnostics.", !count);
    function location({ line, column, code, message }) {
      // Tinsel prefixes imported diagnostics with the complete path. Match the
      // extension too, since spaces and even :3:5 can occur inside file names.
      const inner = /^(.+\.santa):(\d+):(\d+): /.exec(message);
      if (inner && Object.hasOwn(files, inner[1])) {
        const [prefix, file, row, col] = inner;
        return locationButton({ file, line: Number(row), column: Number(col) },
          code + " · " + message.slice(prefix.length));
      }
      return locationButton({ file: entry, line, column },
        code === "Inferred" ? message : code + " · " + message);
    }
    $("[data-diagnostics]", analysis).replaceChildren(...diagnostics.map(location));
    const details = $("[data-types]", analysis);
    details.hidden = !types.length;
    details.open = !count;
    $("summary", details).textContent = "Inferred types (" + types.length + ")";
    $("div", details).replaceChildren(...types.map(location));
    analysis.hidden = !count && !types.length;
  }
  let previous, original, address, sizedSource, numbered;
  function finish(text = "", ok = true, keepModule = false) {
    if (!keepModule) clearWasm();
    task.cancel();
    if (analysis) analysis.hidden = true;
    if (bytecodeHelp) bytecodeHelp.hidden = true;
    panel.classList.remove("disassembly");
    output.classList.toggle("error", !ok);
    showOutput(output, text.trimEnd() || "No output", ok);
    run.innerHTML = runLabel;
  }
  function forgetFormat() {
    previous = null;
    if (undo) undo.hidden = true;
  }
  function evaluate(action = "run") {
    if (isSleigh() && !["run", "test", "compile", "translate"].includes(action)) return;
    if (task.busy()) {
      task.stop();
      return;
    }
    const source = action === "start" ? artifact.bytes : project && action !== "format" ? project.snapshot() : input.value;
    const file = project?.active();
    if (action !== "start" && action !== "format" && !(project ? source.files[entry] : source).trim()) {
      finish("Enter some " + (isSleigh() ? "Sleigh" : "Santa") + " code first.", false);
      return;
    }
    showGenerated(null);
    finish(({ check: "Checking…", format: "Formatting…", compile: "Expanding…", emit: "Compiling…",
      translate: "Translating…" })[action] || "Running…", true, action === "start");
    run.textContent = "Stop";
    const operation = action === "translate" ? (isSleigh() ? "sleigh-export" : "sleigh-translate")
      : isSleigh() ? "sleigh-" + action
      : isPlayground && ["run", "test", "emit", "start"].includes(action) ? "dasher-" + action : action;
    task.start(operation, operation.startsWith("sleigh-") ? input.value : source, (data) => {
      if (data.report) {
        showReport(data.report);
        return;
      }
      if (action === "run" && selected().art && data.ok) {
        finish(drawingText(data));
        if (selected().art === "tree") drawPine(output.textContent);
        return;
      }
      if (!data.ok) {
        // A formatting error belongs to the open file and gives its position.
        if (action === "format") finish(data.output, false);
        else showFailure(data.output, data.place);
        return;
      }
      if (action === "translate") {
        // Even two identical translations start with independent edits.
        const params = new URLSearchParams({ code: data.source, dialect: isSleigh() ? "santa" : "sleigh",
          copy: Date.now() });
        location.hash = params;
        return;
      }
      if (action !== "format") {
        finish(data.output, true, action === "start");
        if (action === "emit") showWasm(data);
        if (action === "bytecode") {
          panel.classList.add("disassembly");
          if (bytecodeHelp) bytecodeHelp.hidden = false;
        }
        return;
      }
      if (source === data.output) {
        finish("Already formatted.");
        return;
      }
      project.show(file);
      previous = { file, source, start: input.selectionStart, end: input.selectionEnd };
      undo.hidden = false;
      input.value = data.output;
      input.setSelectionRange(previous.start, previous.start);
      paint();
      saveDraft();
      finish("Formatted with Tinsel.");
    }, showGenerated);
  }
  function sync() {
    pre.style.transform =
      "translate(" + -input.scrollLeft + "px," + -input.scrollTop + "px)";
    lines.style.transform = "translateY(" + -input.scrollTop + "px)";
  }
  function updateHero() {
    const sample = selected();
    const params = new URLSearchParams({example: sample.name});
    const size = Number(input.value.split("\n", 1)[0].split(" = ")[1]);
    const adjustable = sample.art && Number.isInteger(size) && size >= sample.min &&
      size <= sample.max && input.value === resized(sample, size);
    controls.hidden = !adjustable;
    if (adjustable) {
      params.set("size", size);
      adjust(controls, sample, size, (next) => {
        input.value = resized(sample, next);
        input.oninput();
        evaluate();
      });
    } else if (sample.source !== input.value) {
      params.set("code", input.value);
    }
    $("[data-continue]").href = root + "playground/#" + params;
  }
  function paint() {
    project?.save();
    if (controls) updateHero();
    // The coloured copy sits under transparent text. Show large files directly.
    const plain = input.value.length > colourLimit;
    panel.classList.toggle("plain", plain);
    highlight(pre, plain ? "" : input.value + "\n", isSleigh());
    const count = input.value.split("\n").length;
    if (count !== numbered) {
      numbered = count;
      lines.textContent = Array.from({ length: count }, (_, i) => i + 1).join("\n");
    }
    sync();
  }
  // Keep one draft per example or link until the tab closes. Reset removes it.
  const drafts = new Map();
  const sampleHash = () => selected().hash || "#example=" + selected().name + (isSleigh() ? "&dialect=sleigh" : "");
  function draftKey() {
    return "playground-v1/" + (address || sampleHash());
  }
  function saveDraft() {
    if (!project) return;
    const files = JSON.stringify(project.snapshot().files);
    if (files === original) drafts.delete(draftKey());
    else drafts.set(draftKey(), files);
    try {
      sessionStorage.removeItem(draftKey());
      if (files !== original) sessionStorage.setItem(draftKey(), files);
    } catch { /* Storage can be disabled or full. Edits then last until a reload. */ }
  }
  function restoreDraft() {
    let files;
    try { files = JSON.parse(drafts.get(draftKey()) ?? sessionStorage.getItem(draftKey())); } catch { /* See saveDraft. */ }
    if (!files) return false;
    project.reset({ source: files[entry], files });
    input.value = files[entry];
    paint();
    finish("Your edits from this tab are back. Reset restores the original.");
    return true;
  }
  function reset() {
    forgetFormat();
    showGenerated(null);
    view = 0;
    const sample = selected();
    if (isPlayground) {
      for (const button of document.querySelectorAll("[data-dialect]")) {
        button.setAttribute("aria-pressed", (button.dataset.dialect === "sleigh") === isSleigh());
      }
      for (const element of panel.querySelectorAll(".filebar, [data-check], [data-format], [data-bytecode], [data-wasm]")) {
        element.hidden = isSleigh();
      }
      views.forEach(button => button.hidden = !isSleigh());
      output.setAttribute("aria-label", isSleigh() ? "Sleigh output" : "Santa output");
    }
    project?.reset(sample);
    panel.classList.toggle("artwork", !!sample.art);
    panel.dataset.design = sample.art || "";
    panel.style.setProperty("--source-lines", Math.min(9, sample.source.split("\n").length));
    if (controls) {
      $("#invitation").textContent = sample.art === "tree"
        ? "Change the height and run the code to grow a tree."
        : sample.prompt || "Edit the program and run it to see what changes.";
    }
    input.value = sizedSource ?? sample.source;
    input.scrollTop = 0;
    input.scrollLeft = 0;
    finish(sample.value);
    if (sample.art === "tree") drawPine(sample.value);
    paint();
    original = project && JSON.stringify(project.snapshot().files);
  }
  input.oninput = () => {
    showGenerated(null);
    forgetFormat();
    finish("Ready to run");
    paint();
    saveDraft();
  };
  input.onscroll = sync;
  input.onkeydown = (e) => {
    if (isPlayground && !isSleigh() && e.altKey && e.shiftKey && e.code === "KeyF") {
      e.preventDefault();
      evaluate("format");
    } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      if (!isSleigh() || !e.shiftKey) evaluate(isPlayground && e.shiftKey ? "check" : "run");
    }
  };
  // Keep the peer address with the history entry, including a shared snippet
  // or project that could not be recovered from an example name after reload.
  const latest = {...history.state?.dialects};
  if (select) select.onchange = () => {
    sizedSource = null;
    address = "";
    reset();
    if (isPlayground) {
      const hash = sampleHash();
      latest[isSleigh() ? "sleigh" : "santa"] = hash;
      history.replaceState({dialects: latest}, "", hash);
      restoreDraft();
    }
  };
  run.onclick = () => evaluate();
  $("[data-copy]", panel).onclick = (e) => copy(e.currentTarget, input.value);
  reset();
  if ($("[data-bytecode]", panel)) {
    $("[data-bytecode]").onclick = () => evaluate("bytecode");
  }
  const resetButton = $("[data-reset]", panel);
  if (resetButton) resetButton.onclick = () => {
    reset();
    saveDraft();
    if (sizedSource) evaluate();
  };
  if (isPlayground) {
    $("[data-wasm]", panel).onclick = () => evaluate("emit");
    $("[data-start-wasm]", panel).onclick = () => evaluate("start");
    $("[data-translate]").onclick = () => evaluate("translate");
    views.forEach((button, index) => button.onclick = () => {
      view = index;
      if (generated) showGenerated(generated);
      else if (!task.busy()) evaluate("compile");
    });
    $("[data-test]").onclick = () => evaluate("test");
    $("[data-check]", panel).onclick = () => evaluate("check");
    $("[data-format]", panel).onclick = () => evaluate("format");
    undo.onclick = () => {
      project.show(previous.file);
      input.value = previous.source;
      input.setSelectionRange(previous.start, previous.end);
      forgetFormat();
      paint();
      saveDraft();
      finish("Formatting undone.");
    };
    $("[data-share]").onclick = (e) => {
      const {files} = project.snapshot();
      const params = Object.keys(files).length > 1 ? { files: JSON.stringify(files) } :
        selected().art ? {example: selected().name, code: input.value} : {code: input.value};
      params.dialect = isSleigh() ? "sleigh" : "santa";
      copy(e.currentTarget, location.href.split("#")[0] + "#" + new URLSearchParams(params));
    };
    const importIndex = samples.length;
    samples.push(importExample);
    function choose(index) {
      const dialect = samples[index].dialect;
      select.replaceChildren();
      let group;
      samples.forEach((item, i) => {
        if (item.dialect !== dialect) return;
        if (item.group && item.group !== group?.label) {
          group = document.createElement("optgroup");
          group.label = item.group;
          select.append(group);
        }
        const parent = item.group ? group : select;
        parent.append(new Option(item.label || item.name, i));
      });
      select.value = String(index);
      latest[dialect || "santa"] = address || sampleHash();
      history.replaceState({dialects: latest}, "");
    }
    document.querySelectorAll("[data-dialect]").forEach(button => button.onclick = () => {
      const dialect = button.dataset.dialect;
      if ((dialect === "sleigh") === isSleigh()) return;
      const peer = selected().name.replace(/\.(santa|sleigh)$/, "." + dialect);
      const name = samples.some(s => !s.custom && s.name === peer) ? peer : "double." + dialect;
      location.hash = latest[dialect] || new URLSearchParams({example: name, dialect});
    });
    const readHash = () => {
      const params = new URLSearchParams(location.hash.slice(1));
      address = "";
      sizedSource = null;
      let code = params.get("code"), files;
      const dialect = params.get("dialect") === "sleigh" ||
        (!params.has("dialect") && params.get("example")?.endsWith(".sleigh")) ? "sleigh" : undefined;
      const index = !dialect && params.get("project") === "imports" ? importIndex :
        samples.findIndex(s => !s.custom && s.dialect === dialect && s.name === params.get("example"));
      if (params.has("files")) {
        try {
          if (dialect) throw new Error("Single file only");
          files = JSON.parse(params.get("files"));
          if (typeof files[entry] !== "string" ||
              !Object.entries(files).every(([name, text]) => validFile(name) && typeof text === "string")) {
            throw new Error("Invalid project");
          }
          code = files[entry];
        } catch {
          choose(0);
          reset();
          restoreDraft();
          finish("Unable to open the shared project. Check the link.", false);
          return;
        }
      }
      if (code !== null) {
        // Treat shared code as data. Reset returns to this exact incoming snippet.
        const art = index >= 0 && samples[index].art;
        const existing = samples.findIndex(s => s.custom && s.hash === location.hash);
        const label = params.has("copy") ? "Translated copy " + (1 + samples.filter(s => s.copy).length) :
          files ? "Shared project" : "Custom snippet";
        choose(existing >= 0 ? existing : samples.push({
          custom: true, hash: location.hash, name: art ? samples[index].name : "", art,
          source: code, files, dialect, label, copy: params.has("copy"), value: "Ready to run",
        }) - 1);
        reset();
        restoreDraft();
        return;
      }
      if (params.has("size")) address = location.hash;
      choose(index < 0 ? samples.findIndex(s => s.dialect === dialect) : index);
      const size = Number(params.get("size"));
      const sample = selected();
      // Never auto-run arbitrary source from a shared URL.
      if (index >= 0 && sample.art && Number.isInteger(size) &&
          size >= sample.min && size <= sample.max && size !== sample.size) {
        sizedSource = resized(sample, size);
      }
      reset();
      if (!restoreDraft() && sizedSource) evaluate();
    };
    window.addEventListener("hashchange", () => {
      // Other fragments, such as a heading, do not name a program.
      const params = new URLSearchParams(location.hash.slice(1));
      if (!location.hash || ["code", "files", "example", "project", "dialect"].some((key) => params.has(key))) readHash();
    });
    readHash();
  }
}
if ($("[data-editor]")) initEditor($("[data-editor]"));
document.querySelectorAll("pre code.language-santa").forEach((el) => {
  const src = el.textContent.trimEnd();
  highlight(el, src);
  if (document.body.dataset.page === "specification" || el.closest("[data-solution]")) return;
  const a = document.createElement("a");
  const example = el.closest("[data-example]")?.dataset.example;
  a.href = root + "playground/#" + new URLSearchParams(example ? { example } : { code: src });
  a.className = "try";
  a.textContent = ["formatting", "writing"].includes(document.body.dataset.page)
    ? "Open in playground →" : "Try in playground →";
  el.parentElement.after(a);
});
document.querySelectorAll("[data-syntax]").forEach(el => highlight(el, el.textContent, el.dataset.syntax === "sleigh"));
const filter = $("#filter");
if (filter) {
  const kind = $("#function-kind");
  const functions = [...document.querySelectorAll(".fn")];
  filter.oninput = kind.onchange = () => {
    const q = filter.value.trim().toLowerCase();
    let count = 0;
    for (const el of functions) {
      el.hidden = (kind.value && kind.value !== el.dataset.kind) ||
        !$("strong", el).textContent.toLowerCase().includes(q);
      if (!el.hidden) count++;
    }
    document
      .querySelectorAll(".library")
      .forEach((el) => (el.hidden = !$(".fn:not([hidden])", el)));
    $("#function-count").textContent = count === functions.length ? ""
      : count ? count + " of " + functions.length + " functions" : "No matching functions.";
  };
  const jump = () => {
    const el = document.getElementById(location.hash.slice(1));
    if (!el || !el.matches(".fn, .library h2")) return;
    filter.value = kind.value = "";
    filter.oninput();
    if (el.matches("details")) el.open = true;
    el.scrollIntoView();
  };
  addEventListener("hashchange", jump);
  jump();
}


// Heading links stay useful in a static build, including a deployment under a subpath.
document.querySelectorAll("article :is(h2,h3,h4)[id]").forEach(heading => {
  const a = document.createElement("a");
  a.className = "permalink";
  a.href = "#" + heading.id;
  a.setAttribute("aria-label", "Link to " + heading.textContent);
  a.textContent = "#";
  heading.append(a);
});
const jumpMenu = $(".jump-menu");
if (jumpMenu) {
  jumpMenu.addEventListener("click", e => {
    if (e.target.closest("a")) jumpMenu.open = false;
  });
  jumpMenu.addEventListener("keydown", e => {
    if (e.key === "Escape") {
      jumpMenu.open = false;
      $("summary", jumpMenu).focus();
    }
  });
}

// Let keyboard users reach horizontally scrolling source. A small cue
// disappears at the right edge and when there is room for the whole line.
const codeObserver = new ResizeObserver(entries => {
  for (const {target: block} of entries) {
    const scrollable = block.scrollWidth > block.clientWidth + 1;
    if (scrollable) block.tabIndex = 0;
    else block.removeAttribute("tabindex");
    block.classList.toggle("scroll-code", scrollable);
    block.onscroll = () => block.classList.toggle("scroll-code",
      block.scrollWidth > block.scrollLeft + block.clientWidth + 1);
  }
});
document.querySelectorAll("article pre > code, [data-solution] > code").forEach(code => {
  if (!code.closest(".editor")) codeObserver.observe(code.parentElement);
});
