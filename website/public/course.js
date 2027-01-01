// Use the real WebAssembly host. Only the explicit interpreter editor changes
// the driver. Guest text always enters Interpreting Santa as quoted Santa data.
(() => {
  const lesson = JSON.parse($("#interpreter-lab").textContent);
  const task = workerTask(["self", "source"].includes(lesson.mode) ? 45 : 12);
  const example = workerTask();
  const guest = $("#guest"), excerpt = $("#excerpt"), result = $("#result");
  const diagram = $("#diagram");
  const original = guest.value;
  let revision = 0;

  const narrow = matchMedia("(max-width: 820px)");
  const sizeRail = () => $(".course-rail details").open = !narrow.matches;
  narrow.addEventListener("change", sizeRail);
  sizeRail();

  // Store only edits. Each chapter has a different entry point, while
  // an imported file has the same identity throughout the course.
  async function openProject() {
    const box = $(".project"), editor = $("#project-code"), picker = $("#project-file");
    const run = $("#project-run"), reset = $("#project-reset"), swap = $("#project-switch");
    const out = $("#project-result"), job = workerTask(45);
    const response = await fetch("project.json");
    if (!response.ok) throw new Error("Missing project");
    const project = await response.json(), original = {...project.files};
    const key = name => "interpreter-v1/" + (name === project.entry ? box.dataset.module + "/" : "") + name;
    picker.replaceChildren();
    const options = new Map();
    function mark(name) {
      const changed = project.files[name] !== original[name];
      options.get(name).textContent = name + (changed ? " •" : "");
      return changed;
    }
    for (const name of Object.keys(original)) {
      try { project.files[name] = sessionStorage.getItem(key(name)) ?? original[name]; }
      catch { /* Storage may be disabled in an embedded browser. */ }
      const option = new Option(name, name);
      options.set(name, option);
      picker.add(option);
      mark(name);
    }
    function open(name) {
      picker.value = name;
      editor.value = project.files[name];
      editor.rows = Math.min(18, Math.max(4, editor.value.trimEnd().split("\n").length));
      swap.textContent = name === project.entry ? "Open module" : "Open main.santa";
      reset.disabled = !mark(name);
    }
    function save() {
      job.cancel();
      out.textContent = "Edited · run again";
      const name = picker.value;
      project.files[name] = editor.value;
      reset.disabled = !mark(name);
      try {
        if (reset.disabled) sessionStorage.removeItem(key(name));
        else sessionStorage.setItem(key(name), editor.value);
      } catch { out.textContent = "Storage unavailable · edits stay on this page"; }
    }
    picker.onchange = () => open(picker.value);
    swap.onclick = () => open(picker.value === project.entry ? box.dataset.module : project.entry);
    editor.oninput = save;
    reset.onclick = () => {
      editor.value = original[picker.value];
      save();
      open(picker.value);
    };
    run.onclick = () => {
      out.textContent = "Running…";
      job.start("run", project, ({ok, output}) => showOutput(out, output, ok));
    };
    editor.onkeydown = e => {
      if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
        e.preventDefault();
        run.click();
      }
    };
    for (const control of [picker, editor, swap, run]) control.disabled = false;
    open(box.dataset.module);
    out.textContent = "Ready to run";
  }
  openProject().catch(() => $("#project-result").textContent = "Cannot load project. Reload to retry.");

  const model = $("#model-code").textContent;
  highlight($("#model-code"), model);
  $("#model-run").onclick = () => {
    const out = $("#model-result");
    out.hidden = false;
    out.textContent = "Running…";
    example.start("run", model, ({ok, output}) => showOutput(out, output, ok));
  };

  function resetOutput(message = "Ready to run") {
    revision++;
    task.cancel();
    diagram.replaceChildren();
    result.classList.remove("failed");
    result.textContent = message;
    document.querySelectorAll("[data-stage-run]").forEach(b => b.setAttribute("aria-pressed", "false"));
  }

  // Keep integer spellings intact, including those outside JavaScript's
  // safe range. The interpreter's tree consists of lists and scalar values.
  function treeView(text) {
    const tree = JSON.parse(text.replace(/"(?:[^"\\]|\\.)*"|[^\[\],\s]+/g,
      token => token.startsWith('"') ? token : JSON.stringify({literal: token})));
    function display(value, quoted) {
      if (typeof value !== "string") return value.literal;
      return quoted ? JSON.stringify(value) : value;
    }
    let budget = 500;
    function branch(node, depth) {
      const item = document.createElement("li");
      if (!Array.isArray(node) || depth > 24) {
        item.textContent = depth > 24 ? "…" : display(node, true);
        return item;
      }
      const header = document.createElement("details");
      const label = document.createElement("summary");
      const hasTag = typeof node[0] === "string";
      const title = hasTag ? node[0] : "items";
      const children = node.slice(hasTag ? 1 : 0);
      const values = children.filter(x => !Array.isArray(x));
      const branches = children.filter(Array.isArray);
      // A String leaf such as "true" must remain distinct from a Boolean.
      label.textContent = [title, ...values.map(x => display(x, title === "value"))].join("  ");
      if (!branches.length) {
        item.textContent = label.textContent;
        return item;
      }
      header.open = depth < 7;
      const list = document.createElement("ul");
      for (const child of branches) {
        if (--budget < 0) {
          const more = document.createElement("li");
          more.textContent = "…";
          list.append(more);
          break;
        }
        list.append(branch(child, depth + 1));
      }
      header.append(label, list);
      item.append(header);
      return item;
    }
    const list = document.createElement("ul");
    list.className = "ast";
    list.append(branch(tree, 0));
    diagram.append(list);
  }

  function show(stage, {ok, output}) {
    result.classList.toggle("failed", !ok);
    showOutput(result, output, ok);
    if (!ok) return;
    try {
      if (stage === "tree") {
        treeView(output);
        result.textContent = "Syntax tree · select a branch to fold it";
        const raw = document.createElement("details");
        const summary = document.createElement("summary");
        summary.textContent = "Raw tree";
        const pre = document.createElement("pre");
        pre.textContent = output;
        raw.append(summary, pre);
        diagram.append(raw);
      } else if (stage === "tokens") {
        const words = JSON.parse(output);
        result.textContent = words.length + " tokens";
        for (const word of words) {
          const chip = document.createElement("code");
          chip.textContent = word;
          diagram.append(chip);
        }
      } else if (lesson.mode === "runner") {
        const record = JSON.parse(JSON.parse(output));
        result.textContent = record.type === "solution"
          ? ["part_one", "part_two"].filter(key => key in record)
              .map(key => key + " → " + record[key].value).join("\n")
          : record.value;
      }
    } catch {
      // A changed interpreter can produce arbitrary output. Keep the text.
      diagram.replaceChildren();
      result.textContent = output;
    }
  }

  async function load(name) {
    const response = await fetch(root + name);
    if (!response.ok) throw new Error("Cannot load " + name);
    return response.text();
  }

  async function execute(stage) {
    resetOutput("Running…");
    const id = revision;
    const source = santaString(guest.value);
    const mode = lesson.mode;
    $('[data-stage-run="' + stage + '"]').setAttribute("aria-pressed", "true");
    try {
      const [interpreter, standard, runner] = await Promise.all([
        load("interpreter.santa"),
        mode === "source" ? load("standard.santa") : null,
        mode === "runner" ? load("runner.santa") : null,
      ]);
      if (revision !== id) return;
      const file = standard ?? interpreter;
      if (file.split(lesson.excerpt).length !== 2) throw new Error("Source changed. Reload this lesson.");
      const modified = file.replace(lesson.excerpt, () => excerpt.value);
      let driver = mode === "source" ? interpreter : modified;
      let expression;
      if (stage === "tokens") {
        expression = 'tokenize(guest) |> filter(|t| t[0] != "") |> map(|t| t[0])';
      } else if (stage === "tree") {
        expression = "parse_as(" + (mode === "runner") + ", guest)";
      } else if (mode === "source") {
        expression = "interpret_source(" + santaString(modified) + ", guest)";
      } else if (mode === "runner") {
        driver += "\n" + runner;
        expression = "runner_json(run_sections(runner_api, guest, false, false))";
      } else if (mode === "self") {
        driver = interpreter;
        const inner = modified + "\ninterpret_core(" + source + ")";
        expression = "interpret(" + santaString(inner) + ")";
      } else {
        expression = "use_preparation(false)\ninterpret_core(guest)";
      }
      task.start("run", driver + '\nset_diagnostics(|kind, detail, _, _| puts(kind + ": " + detail))' + "\nlet guest = " + source + "\n" + expression, data => {
        if (revision === id) show(stage, data);
      });
    } catch (error) {
      if (revision === id) show(stage, {ok: false, output: error.message});
    }
  }

  function runAbove() {
    execute("run");
    $(".experiment-run").scrollIntoView({block: "center"});
  }
  document.querySelectorAll("[data-stage-run]").forEach(b => b.onclick = () => execute(b.dataset.stageRun));
  $("#rerun").onclick = runAbove;
  for (const editor of [guest, excerpt]) {
    editor.oninput = () => resetOutput("Edited · run again");
    editor.onkeydown = e => {
      if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
        e.preventDefault();
        runAbove();
      }
    };
  }
  $("#reset").onclick = () => {
    guest.value = original;
    excerpt.value = lesson.excerpt;
    updateSuggestion();
    resetOutput();
  };
  const suggestion = $("#suggestion");
  function updateSuggestion() {
    const applied = excerpt.value === lesson.excerpt.replace(lesson.before, () => lesson.after);
    suggestion.disabled = applied;
    suggestion.textContent = applied ? "Example edit applied" : "Apply example edit";
  }
  excerpt.addEventListener("input", updateSuggestion);
  suggestion.onclick = () => {
    const offset = excerpt.value.indexOf(lesson.before);
    if (offset < 0) return resetOutput("Original expression missing. Reset both to try the example edit.");
    excerpt.setRangeText(lesson.after, offset, offset + lesson.before.length, "select");
    updateSuggestion();
    excerpt.focus();
    resetOutput("Example edit applied · run again");
  };
})();
