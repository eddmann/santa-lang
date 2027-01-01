(() => {
  const steps = [...document.querySelectorAll("[data-lesson]")];
  const links = [...document.querySelectorAll(".tour-steps a")];
  const input = $("#tour-input"), run = $(".run"), result = $(".tour-result output");
  const artifact = $("[data-tour-artifact]"), tabs = [...document.querySelectorAll("[data-tour-tabs] button")];
  const next = $("[data-tour-next]"), open = $("[data-tour-open]");
  const wat = steps[0].dataset.lesson === "wat";
  const task = workerTask(wat ? 30 : 8);
  const originals = steps.map(step => JSON.parse($("script", step).textContent));
  const drafts = originals.slice();
  let index, mode, views, pane;
  const labels = { wat: "Compile", read: "Read forms", interpret: "Interpret", test: "Run tests", bootstrap: "Build twice" };

  function inspect(code) {
    views = code;
    tabs.forEach((button, i) => button.setAttribute("aria-pressed", pane === i));
    artifact.setAttribute("aria-label", tabs[pane].textContent);
    artifact.scrollTop = artifact.scrollLeft = 0;
    if (!code) artifact.textContent = "Run to inspect this program.";
    // WAT and Sleigh both put the instruction first in a parenthesised form.
    else if (wat) highlight(artifact, code[pane], true);
    else if (mode === "read" || mode === "interpret") artifact.textContent = code[0];
    else highlight(artifact, code[pane], pane === 0 && mode !== "bootstrap");
  }

  function display(text, ok = true) {
    run.textContent = task.busy() ? "Stop" : labels[mode] || "Run";
    result.classList.toggle("error", !ok);
    showOutput(result, text, ok);
  }

  function edit() {
    task.cancel();
    drafts[index] = input.value;
    open.href = root + "playground/#" + new URLSearchParams({code: input.value, dialect: wat ? "santa" : "sleigh"});
    inspect(null);
    display("Ready to run");
  }

  function evaluate() {
    if (task.busy()) return task.stop();
    if (!input.value.trim()) return display("Enter some code first.", false);
    inspect(null);
    task.start(wat ? "wat" : "sleigh-" + mode, wat ? santaString(input.value) : input.value, ({ok, output, views}) => {
      if (views) inspect(views);
      if (ok && (mode === "read" || mode === "interpret")) {
        inspect([output]);
        display(mode === "read" ? "Read the grouped forms." : "Evaluated by the Sleigh interpreter.");
      } else display(output, ok);
    }, inspect);
    display("Running…");
  }

  function choose() {
    index = Math.max(0, links.findIndex(a => a.hash === location.hash));
    steps.forEach((step, i) => {
      step.hidden = i !== index;
      if (i === index) links[i].setAttribute("aria-current", "step");
      else links[i].removeAttribute("aria-current");
    });
    mode = steps[index].dataset.lesson;
    pane = 0;
    const names = {wat: ["Functions", "Fragment"], read: ["Grouped forms"], interpret: ["Interpreter result"],
      bootstrap: ["Stage 1 · Santa", "Stage 2 · Santa"]}[mode] || ["Expanded Sleigh", "Generated Santa"];
    tabs.forEach((button, i) => {
      button.hidden = !names[i];
      button.disabled = names.length < 2;
      button.textContent = names[i] || "";
    });
    open.hidden = mode === "bootstrap";
    if (!wat) $("[data-tour-more]").hidden = !open.hidden;
    next.href = links[(index + 1) % links.length].hash;
    next.textContent = index === steps.length - 1 ? "Back to step 1 ↺" : "Next · " + links[index + 1].textContent.slice(1) + " →";
    input.value = drafts[index];
    input.scrollTop = 0;
    edit();
    // Only run the bundled example automatically. Return to edits paused.
    if (input.value === originals[index]) evaluate();
  }

  tabs.forEach((button, i) => button.onclick = () => {
    pane = i;
    inspect(views);
  });
  input.oninput = edit;
  input.onkeydown = event => {
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault();
      evaluate();
    }
  };
  run.onclick = evaluate;
  $("[data-tour-reset]").onclick = () => {
    drafts[index] = originals[index];
    choose();
  };
  window.addEventListener("hashchange", () => {
    choose();
    steps[index].focus({preventScroll: true});
    steps[index].scrollIntoView({block: "start"});
  });
  choose();
})();
