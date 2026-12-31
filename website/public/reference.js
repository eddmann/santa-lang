// Use the normal, disposable Dancer worker for live evaluations. Lean values
// come from website/reference.py and apply only to the bundled examples.
(() => {
  const lab = $("[data-reference]");
  const samples = JSON.parse($("#observations").textContent);
  const select = $("[data-case]");
  const input = $("[data-guest]");
  const out = $("[data-result]");
  const task = workerTask(45);
  const sample = () => samples[select.value];
  const source = () => input ? input.value : sample().source;
  let revision = 0;

  function display(text, error = false) {
    out.classList.toggle("failed", error);
    showOutput(out, text, !error);
  }

  function reset() {
    revision++;
    task.cancel();
    display("Ready to run");
    const item = sample();
    $("[data-note]").textContent = source() === item.source ? item.note : "";
    $("[data-open-guest]").href = root + "playground/#" + new URLSearchParams({code: source()});
    if (!input) {
      highlight($("[data-lean-code]"), item.source);
      $("[data-value]").textContent = item.value;
      $("[data-pulls]").textContent = item.pulls;
    }
  }

  function choose() {
    if (input) input.value = sample().source;
    reset();
  }

  async function load(file) {
    const response = await fetch(root + file);
    if (!response.ok) throw new Error("Could not load " + file);
    return response.text();
  }

  async function run(action) {
    const id = ++revision;
    task.cancel();
    const program = source();
    if (!program.trim()) return display("Enter a Santa program first.", true);
    display("Running…");
    try {
      let script = program;
      if (input) {
        // The guest source is one quoted Santa string, including quotes and
        // newlines. Never append unquoted editor text to the interpreter.
        const [interpreter, library] = await Promise.all([
          load("interpreter.santa"),
          action === "library" ? load("standard.santa") : null,
        ]);
        if (revision !== id) return;
        const expression = action === "library"
          ? "interpret_source(" + santaString(library) + ", guest)"
          : {
              tokens: "tokenize(guest) |> filter(|t| t[0] != \"\") |> map(|t| t[0])",
              tree: "parse(guest)",
              run: "interpret_core(guest)",
            }[action];
        script = interpreter + '\nset_diagnostics(|kind, detail, _, _| puts(kind + ": " + detail))' + "\nlet guest = " + santaString(program) + "\n" + expression;
      }
      task.start("run", script, ({ok, output}) => {
        if (revision !== id) return;
        if (!ok) return display(output, true);
        if (input) return display(output);
        const equal = output === sample().value;
        display("Dancer returned " + output + (equal ? " · matches Lean" : " · differs from Lean"), !equal);
      });
    } catch (err) {
      if (revision === id) display(err.message, true);
    }
  }

  if (input) {
    input.oninput = reset;
    input.onkeydown = (e) => {
      if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
        e.preventDefault();
        run("run");
      }
    };
    $("[data-restore]").onclick = choose;
  }
  lab.querySelectorAll("[data-action]").forEach(button => {
    button.onclick = () => run(button.dataset.action);
  });
  select.onchange = choose;
  choose();
})();
