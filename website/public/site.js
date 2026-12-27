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

function highlight(target, src) {
  const tokens =
    /(\/\/[^\n]*|"(?:\\.|[^"\\])*"|\b(?:let|mut|match|if|else|return|break|import|true|false|nil)\b|\b\d+(?:\.\d+)?|\|>|>>|\.\.=|\.\.|\b\w+\??(?=\()|(?<=\|> )\w+\??)/g;
  const nodes = src.split(tokens).map((s, i) => {
    if (i % 2 === 0) return document.createTextNode(s);
    const entry = target.hasAttribute("data-definition") && /^[a-z]/.test(s)
      ? document.getElementById("fn-" + s.replace("?", "-predicate")) : null;
    const el = document.createElement(entry ? "a" : "span");
    if (entry) el.href = "#" + entry.id;
    el.className = s.startsWith("//")
      ? "comment"
      : s[0] === '"'
        ? "string"
        : /^\d/.test(s)
          ? "number"
          : /^[.|>]/.test(s)
            ? "op"
            : /^(let|mut|match|if|else|return|break|import|nil|false|true)$/.test(s)
              ? "keyword"
              : "call";
    el.textContent = s;
    return el;
  });
  target.replaceChildren(...nodes);
}
async function copy(button, text) {
  const label = button.innerHTML;
  try {
    await navigator.clipboard.writeText(text);
    button.textContent = "Copied!";
  } catch {
    window.prompt("Copy to clipboard", text);
    return;
  }
  setTimeout(() => (button.innerHTML = label), 1200);
}
// Cancel in-flight work on any edit, including a reset or navigation.
function workerTask(seconds = 8) {
  let current, timer;
  function cancel() {
    current?.terminate();
    current = null;
    clearTimeout(timer);
  }
  function start(action, source, done) {
    cancel();
    const worker = new Worker(root + "worker.js");
    current = worker;
    function deliver(data) {
      if (current !== worker) return;
      cancel();
      done(data);
    }
    worker.onmessage = ({ data }) => deliver(data);
    worker.onerror = () => deliver({ ok: false, output: "Unable to start the worker." });
    timer = setTimeout(() => deliver({
      ok: false, output: "Stopped after " + seconds + " seconds. Try a smaller input.",
    }), seconds * 1000);
    worker.postMessage({ action, source });
  }
  return { cancel, start, busy: () => Boolean(current) };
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
    const program = [JSON.stringify(input.value), ...prefix].join("\n  |> ");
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

// Keep file state local to this editor. Only explicit Copy link serializes it.
function projectEditor(panel, input, changed) {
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
      tab.title = name === entry ? "Entry file for Run, Run tests, Check and Bytecode" : name;
      tab.setAttribute("aria-pressed", name === active);
      tab.onclick = () => open(name);
      return tab;
    }));
    input.setAttribute("aria-label", "Santa source code · " + active);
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
  function open(name) {
    toggleForm(false);
    if (active !== name) {
      active = name;
      input.value = files[name];
      input.scrollTop = input.scrollLeft = 0;
      render();
      changed();
    }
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
  };
  remove.onclick = () => {
    if (active === entry || !confirm("Remove " + active + " from this project?")) return;
    delete files[active];
    open(entry);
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
    showEntry() { if (active !== entry) open(entry); },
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
    original = run.innerHTML;
  const task = workerTask();
  const undo = $("[data-undo]", panel);
  const controls = $("[data-controls]", panel);
  const selected = () => samples[select?.value ?? 0];
  const bytecodeHelp = $("[data-bytecode-help]", panel);
  const analysis = $("[data-analysis]", panel);
  const project = isPlayground ? projectEditor(panel, input, () => input.oninput()) : null;
  function showReport({ diagnostics, types }) {
    project.showEntry();
    const count = diagnostics.length;
    finish(count ? count + (count === 1 ? " diagnostic" : " diagnostics") : "No diagnostics.", !count);
    // Tinsel counts Unicode scalars. Textarea selections use UTF-16 offsets.
    const bom = input.value.startsWith("\uFEFF") ? 1 : 0;
    const rows = input.value.slice(bom).split("\n");
    const starts = [bom];
    for (const row of rows) starts.push(starts.at(-1) + row.length + 1);
    function location({ line, column, code, message }) {
      const button = document.createElement("button");
      button.type = "button";
      const position = document.createElement("span");
      position.textContent = line + ":" + column;
      button.append(position, code === "Inferred" ? message : code + " · " + message);
      button.onclick = () => {
        const row = Array.from(rows[line - 1]);
        const offset = starts[line - 1] + row.slice(0, column - 1).join("").length;
        const token = input.value.slice(offset).match(/^[a-zA-Z_][a-zA-Z_0-9]*/);
        input.focus();
        input.setSelectionRange(offset, offset + (token?.[0] || row[column - 1] || "").length);
        input.scrollTop = (line - 1) * parseFloat(getComputedStyle(input).lineHeight) - input.clientHeight / 2;
      };
      return button;
    }
    $("[data-diagnostics]", analysis).replaceChildren(...diagnostics.map(location));
    const details = $("[data-types]", analysis);
    details.hidden = !types.length;
    details.open = !count;
    $("summary", details).textContent = "Inferred types (" + types.length + ")";
    $("div", details).replaceChildren(...types.map(location));
    analysis.hidden = !count && !types.length;
  }
  let previous;
  function finish(text = "", ok = true) {
    task.cancel();
    if (analysis) analysis.hidden = true;
    if (bytecodeHelp) bytecodeHelp.hidden = true;
    panel.classList.remove("disassembly");
    output.textContent = text.trimEnd() || "No output";
    output.classList.toggle("error", !ok);
    run.innerHTML = original;
  }
  function forgetFormat() {
    previous = null;
    if (undo) undo.hidden = true;
  }
  function evaluate(action = "run") {
    if (task.busy()) {
      finish("Stopped");
      return;
    }
    const source = project && action !== "format" ? project.snapshot() : input.value;
    if (action !== "format" && !(project ? source.files[entry] : source).trim()) {
      finish("Enter some Santa code first.", false);
      return;
    }
    finish(action === "check" ? "Checking…" : action === "format" ? "Formatting…" : "Running…");
    run.textContent = "Stop";
    task.start(action, source, (data) => {
      if (data.report) {
        showReport(data.report);
        return;
      }
      if (action === "run" && selected().art && data.ok) {
        finish(drawingText(data));
        if (selected().art === "tree") drawPine(output.textContent);
        return;
      }
      if (action !== "format" || !data.ok) {
        finish(data.output, data.ok);
        if (action === "bytecode" && data.ok) {
          panel.classList.add("disassembly");
          if (bytecodeHelp) bytecodeHelp.hidden = false;
        }
        return;
      }
      if (source === data.output) {
        finish("Already formatted.");
        return;
      }
      previous = { source, start: input.selectionStart, end: input.selectionEnd };
      undo.hidden = false;
      input.value = data.output;
      input.setSelectionRange(previous.start, previous.start);
      paint();
      finish("Formatted with Tinsel.");
    });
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
    highlight(pre, input.value + "\n");
    lines.textContent = input.value
      .split("\n")
      .map((_, i) => i + 1)
      .join("\n");
    sync();
  }
  function reset() {
    forgetFormat();
    const sample = selected();
    project?.reset(sample);
    panel.classList.toggle("artwork", !!sample.art);
    panel.dataset.design = sample.art || "";
    panel.style.setProperty("--source-lines", Math.min(9, sample.source.split("\n").length));
    if (controls) {
      $("#invitation").textContent = sample.art === "tree"
        ? "Change the height and run the code to grow a tree."
        : sample.prompt || "Edit the program and run it to see what changes.";
    }
    input.value = sample.source;
    input.scrollTop = 0;
    input.scrollLeft = 0;
    finish(sample.value);
    if (sample.art === "tree") drawPine(sample.value);
    paint();
  }
  input.oninput = () => {
    forgetFormat();
    finish("Ready to run");
    paint();
  };
  input.onscroll = sync;
  input.onkeydown = (e) => {
    if (isPlayground && e.altKey && e.shiftKey && e.code === "KeyF") {
      e.preventDefault();
      evaluate("format");
    } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      evaluate(isPlayground && e.shiftKey ? "check" : "run");
    }
  };
  if (select) select.onchange = () => {
    reset();
    if (isPlayground) {
      const hash = selected().hash || "#example=" + selected().name;
      history.replaceState(null, "", hash);
    }
  };
  run.onclick = () => evaluate();
  $("[data-copy]", panel).onclick = (e) => copy(e.currentTarget, input.value);
  reset();
  if ($("[data-bytecode]", panel)) {
    $("[data-bytecode]").onclick = () => evaluate("bytecode");
  }
  const resetButton = $("[data-reset]", panel);
  if (resetButton) resetButton.onclick = reset;
  if (isPlayground) {
    $("[data-test]").onclick = () => evaluate("test");
    $("[data-check]", panel).onclick = () => evaluate("check");
    $("[data-format]", panel).onclick = () => evaluate("format");
    undo.onclick = () => {
      input.value = previous.source;
      input.setSelectionRange(previous.start, previous.end);
      forgetFormat();
      paint();
      finish("Formatting undone.");
    };
    $("[data-share]").onclick = (e) => {
      const {files} = project.snapshot();
      const params = Object.keys(files).length > 1 ? { files: JSON.stringify(files) } :
        selected().art ? {example: selected().name, code: input.value} : {code: input.value};
      copy(e.currentTarget, location.href.split("#")[0] + "#" + new URLSearchParams(params));
    };
    const importIndex = samples.length;
    samples.push(importExample);
    select.add(new Option(importExample.name, importIndex));
    const customIndex = samples.length;
    const readHash = () => {
      const params = new URLSearchParams(location.hash.slice(1));
      let code = params.get("code"), files;
      const index = params.get("project") === "imports" ? importIndex :
        samples.findIndex((s) => !s.custom && s.name === params.get("example"));
      if (params.has("files")) {
        try {
          files = JSON.parse(params.get("files"));
          if (typeof files[entry] !== "string" ||
              !Object.entries(files).every(([name, text]) => validFile(name) && typeof text === "string")) {
            throw new Error("Invalid project");
          }
          code = files[entry];
        } catch {
          select.value = "0";
          reset();
          finish("Unable to open the shared project. Check the link.", false);
          return;
        }
      }
      if (code !== null) {
        // Treat shared code as data. Reset returns to this exact incoming snippet.
        const art = index >= 0 && samples[index].art;
        samples[customIndex] = {
          custom: true, hash: location.hash, name: art ? samples[index].name : "", art,
          source: code, files, value: "Ready to run",
        };
        if (!select.options[customIndex]) select.add(new Option("", customIndex));
        select.options[customIndex].text = files ? "Shared project" : "Custom snippet";
        select.value = String(customIndex);
        reset();
        return;
      }
      select.value = String(index < 0 ? 0 : index);
      reset();
      const size = Number(params.get("size"));
      const sample = selected();
      // Never auto-run arbitrary source from a shared URL.
      if (index >= 0 && sample.art && Number.isInteger(size) &&
          size >= sample.min && size <= sample.max && size !== sample.size) {
        input.value = resized(sample, size);
        input.oninput();
        evaluate();
      }
    };
    window.addEventListener("hashchange", readHash);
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
document.querySelectorAll("article pre > code").forEach(code => {
  if (!code.closest(".editor")) codeObserver.observe(code.parentElement);
});
