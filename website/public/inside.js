(() => {
  const inspectors = document.querySelectorAll("[data-inspector]");
  function focus(panel, index) {
    const buttons = panel.querySelectorAll("[data-needle]");
    buttons.forEach((b, i) => b.setAttribute("aria-pressed", i === index));
    panel.querySelectorAll("[data-detail]").forEach((el, i) => {
      el.hidden = i !== index;
    });
    const code = panel.querySelector(".artifact");
    code
      .querySelectorAll("span")
      .forEach((line) =>
        line.classList.toggle(
          "hit",
          line.textContent.includes(buttons[index].dataset.needle),
        ),
      );
    const first = code.querySelector(".hit");
    const rowHeight = parseFloat(getComputedStyle(code).lineHeight);
    code.scrollTop = first.offsetTop - Math.floor(code.clientHeight / rowHeight / 2) * rowHeight;
    code.scrollLeft = 0;
  }
  inspectors.forEach((panel) =>
    panel.querySelectorAll("[data-needle]").forEach((b, i) => {
      b.onclick = () => focus(panel, i);
    }),
  );

  const profile = document.querySelector(".engine-profile");
  if (profile) {
    focus(inspectors[0], 0);
    // The execution and storage diagrams have independent sets of inputs.
    profile.querySelectorAll(".call-view").forEach((view) => {
      const choices = view.querySelectorAll("[data-x]");
      choices.forEach((button) => {
        button.onclick = () => {
          choices.forEach((b) => b.setAttribute("aria-pressed", b === button));
          view.querySelectorAll("[data-frame]").forEach((frame) => {
            frame.hidden = frame.dataset.frame !== button.dataset.x;
          });
        };
      });
    });

    // Keep direct links to topics useful when switching between engines.
    const links = profile.querySelectorAll(".engine-picker a");
    function syncTopic() {
      const target = document.getElementById(location.hash.slice(1));
      const topic = target?.matches(".topic") ? target : null;
      if (topic) topic.open = true;
      links.forEach((link) => { link.hash = topic?.id || ""; });
    }
    profile.querySelectorAll(".topic").forEach((topic) => {
      topic.addEventListener("toggle", () => {
        if (topic.open || location.hash === "#" + topic.id) {
          const url = new URL(location.href);
          url.hash = topic.open ? topic.id : "";
          history.replaceState(null, "", url);
          syncTopic();
        }
      });
    });
    addEventListener("hashchange", syncTopic);
    syncTopic();
    return;
  }

  // The diagram models these particular execution paths, not elapsed time.
  const source = document.querySelector("[data-program]");
  if (source) highlight(source, source.textContent);
  const slider = document.querySelector(".controls input");
  const back = document.querySelector("[data-back]");
  const forward = document.querySelector("[data-forward]");
  const columns = document.querySelectorAll("[data-column]");
  // Values come from trace.santa. The slider models when each engine uses them.
  const products = [0, ...Array.from(columns, col => Number(col.children[1].textContent))];
  const totals = [0, ...Array.from(columns, col => Number(col.children[2].textContent))];
  const engines = document.querySelectorAll("[data-engine]");
  const url = new URL(location.href);

  function draw() {
    const step = Number(slider.value);
    const limit = Number(slider.max);
    const mapped = Math.min(step, 6);
    const added = Math.max(0, step - (limit - 6));
    const total = totals[added];
    columns.forEach((col) => {
      const n = Number(col.dataset.column);
      const [input, product, sum] = col.children;
      input.classList.toggle("seen", n <= mapped);
      product.classList.toggle("seen", n <= mapped);
      product.classList.toggle(
        "saved",
        limit === 12 && n <= mapped && n > added,
      );
      sum.classList.toggle("seen", n <= added);
      sum.classList.toggle("now", n === added);
    });
    document.querySelector("[data-step]").textContent = step + " / " + limit;
    document.querySelector("[data-total]").textContent = "Sum = " + total;
    document.querySelector("[data-event]").textContent =
      step === 0
        ? "Start at 1 with an empty total."
        : added === 0
          ? "Check and save " +
            mapped +
            " × 2 = " +
            products[mapped] +
            ". " +
            mapped +
            " of 6 values ready."
          : (limit === 6
              ? "Double " + added + ", then add " + products[added]
              : "Add the saved value " + products[added]) +
            " to " +
            totals[added - 1] +
            "." +
            (step === limit ? " Return " + total + "." : "");
    back.disabled = step === 0;
    forward.disabled = step === limit;
  }
  slider.oninput = draw;
  back.onclick = () => {
    slider.stepDown();
    draw();
  };
  forward.onclick = () => {
    slider.stepUp();
    draw();
  };

  function select(key) {
    engines.forEach((b) =>
      b.setAttribute("aria-pressed", b.dataset.engine === key),
    );
    inspectors.forEach((panel) => {
      panel.hidden = panel.dataset.inspector !== key;
      if (!panel.hidden) focus(panel, 0);
    });
    slider.max = ["dancer", "prancer", "interpreter", "comet", "vixen", "dasher", "blitzen"].includes(key) ? 12 : 6;
    draw();
  }
  engines.forEach((b) => {
    b.onclick = () => {
      select(b.dataset.engine);
      url.searchParams.set("engine", b.dataset.engine);
      url.hash = "trace";
      history.replaceState(null, "", url);
    };
  });
  select(
    Array.from(engines).find(
      (b) => b.dataset.engine === url.searchParams.get("engine"),
    )?.dataset.engine || "cupid",
  );
})();
