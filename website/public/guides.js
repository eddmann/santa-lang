// Page-specific interactions. Source highlighting and worker lifetime live in site.js.
function tinselDemo() {
  const input = $("#unformatted"), preset = $("#preset"), result = $("#formatted");
  const note = $("#format-status"), link = $("#try-formatted");
  const button = $("[data-copy-result]");
  const task = workerTask();
  let delay;
  function preview() {
    clearTimeout(delay);
    task.cancel();
    link.hidden = true;
    button.disabled = true;
    result.textContent = "";
    note.textContent = "Formatting…";
    delay = setTimeout(() => {
      task.start("format", input.value, ({ ok, output }) => {
        if (!ok) {
          note.textContent = /^\d+:\d+:/.test(output)
            ? "Check the source at the indicated line and column."
            : "Formatting stopped. Your source is unchanged.";
          result.textContent = output;
          result.closest("pre").classList.add("diagnostic");
          return;
        }
        result.closest("pre").classList.remove("diagnostic");
        highlight(result, output);
        note.textContent = output === input.value ? "Already formatted." : "Formatted locally with WebAssembly.";
        link.href = root + "playground/#" + new URLSearchParams({ code: output });
        link.hidden = false;
        button.disabled = false;
      });
    }, 180);
  }
  button.onclick = () => copy(button, result.textContent);
  input.oninput = preview;
  preset.onchange = $("[data-restore]").onclick = () => {
    input.value = preset.value;
    preview();
  };
  preset.onchange();
}

if ($("#preset")) tinselDemo();

function benchmarkChart() {
  const data = JSON.parse($("#timings").textContent);
  const workload = $("#workload"), size = $("#size"), metric = $("#metric");
  const descriptions = {
    "range-map": "Double every integer from 1 through n and sum the results.",
    "callback-map": "Double and sum the same integers through an extra function call.",
    "lazy-prefix": "Filter an infinite range for even numbers, duplicate each and sum the first 2n values.",
    "dictionary": "Insert n keys into a dictionary and sum their values by lookup.",
    "aoc-2020-15": "Play n turns of Memory Game starting with 0, 3 and 6.",
  };
  const display = (value) => value.toLocaleString("en-US", {
    minimumFractionDigits: 2, maximumFractionDigits: 2,
  });
  function plot() {
    const cases = data[workload.value];
    const sizes = Object.keys(cases);
    sizes.forEach((n, i) => { size.options[i].text = "n = " + Number(n).toLocaleString("en-US"); });
    const current = cases[sizes[size.selectedIndex]];
    $("#task").textContent = descriptions[workload.value] + " Answer: " + current.answer + ".";
    highlight($("#measured"), current.source);
    $("#try-measured").href = root + "playground/#" + new URLSearchParams({ code: current.source });
    const memory = metric.value === "peak";
    document.querySelectorAll("[data-unit]").forEach(el => {
      el.textContent = memory ? "MiB" : "ms";
    });
    const max = Math.max(0.001, ...Object.values(current.series).map(row => row[metric.value].median));
    const table = $("#readings tbody");
    table.replaceChildren();
    document.querySelectorAll("[data-series]").forEach((row) => {
      const key = row.dataset.series;
      const sample = current.series[key][metric.value];
      $("b", row).textContent = display(sample.median);
      $(".track div", row).style.width = (sample.median * 100 / max) + "%";
      const tr = table.insertRow();
      tr.insertCell().textContent = $("a", row).textContent + (key === "rudolph_native" ? " (built)" : "");
      sample.trials.forEach((value) => { tr.insertCell().textContent = display(value); });
    });
    if (memory) {
      $("#compilation").textContent = "The prebuilt row excludes the memory used to compile the program.";
      return;
    }
    const compile = current.series.rudolph_native[metric.value].compile;
    $("#compilation").textContent = "Building this executable took " + display(compile) +
      " ms of " + (metric.value === "cpu" ? "CPU time" : "elapsed time") + " once, excluded from this bar.";
  }
  workload.onchange = size.onchange = metric.onchange = plot;
  plot();
}

if ($("#timings")) benchmarkChart();

function puzzleBrowser() {
  const cases = JSON.parse($("#puzzle-data").textContent);
  const source = $("#puzzle-data").dataset.source;
  const picker = $("#puzzle-engine"), filter = $("#selection");
  const table = $(".puzzle-scroll tbody");
  const hasRetries = Boolean($("#puzzle-retry"));
  const engine = new URLSearchParams(location.search).get("engine");
  if (engine && Array.from(picker.options).some(option => option.value === engine)) {
    picker.value = engine;
    $("#puzzle-browser").open = true;
  }
  const result = {verified: "Verified", timeout: "Timeout", error: "Execution error", wrong: "Wrong answer"};
  const show = {
    all: () => true,
    silver: p => !p.silver,
    gold: p => !p.gold,
    neither: p => !p.silver && !p.gold,
    slow: p => p.values[picker.value].passes < 3,
    open: p => !p.values[picker.value].verified,
    timeout: p => p.values[picker.value].outcome === "timeout",
    error: p => p.values[picker.value].outcome === "error",
    wrong: p => p.values[picker.value].outcome === "wrong",
  };
  function render() {
    const visible = cases.filter(show[filter.value]);
    $(".puzzle-scroll").hidden = !visible.length;
    const selected = picker.selectedOptions[0];
    const {timeouts, failures} = selected.dataset;
    $("#puzzle-count").textContent = visible.length + " of " + cases.length +
      " programs · " + selected.textContent + " · Unresolved timeouts " + timeouts +
      " · Errors or wrong answers " + failures;
    table.replaceChildren();
    for (const p of visible) {
      const { median, passes, followup, outcome } = p.values[picker.value];
      const tr = table.insertRow();
      const day = document.createElement("th");
      day.scope = "row";
      const link = document.createElement("a");
      link.href = source + p.path;
      link.textContent = p.day;
      day.append(link);
      tr.append(day);
      tr.insertCell().textContent = [p.silver && "Silver", p.gold && "Gold"].filter(Boolean).join(" + ") || "—";
      const verdict = tr.insertCell();
      verdict.textContent = result[outcome];
      if (outcome !== "verified") verdict.className = "outside";
      tr.insertCell().textContent = median ? median.cpu.toFixed(3) + " s" : "—";
      tr.insertCell().textContent = median ? median.wall.toFixed(3) + " s" : "—";
      tr.insertCell().textContent = median ? (median.rss_kib / 1024).toFixed(1) + " MiB" : "—";
      const count = tr.insertCell();
      count.textContent = passes + " / 3";
      if (passes !== 3) count.className = "outside";
      if (hasRetries) {
        tr.insertCell().textContent = !followup ? "—" : ["ok", "over"].includes(followup.status)
          ? followup.cpu.toFixed(1) + " s" : result[followup.status];
      }
    }
    $(".puzzle-scroll").scrollTo(0, 0);
  }
  picker.onchange = filter.onchange = render;
  render();
}

if ($("#puzzle-data")) puzzleBrowser();
