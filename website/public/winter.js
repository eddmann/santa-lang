// A pixel is a whole canvas cell. Draw the scenery once, then replay the
// cached frame behind the occasional blink or nod.
(() => {
  const get = (id) => document.getElementById(id);
  const herd = [
    "dancer",
    "cupid",
    "rudolph",
    "donner",
    "prancer",
    "comet",
    "vixen",
    "dasher",
    "blitzen",
  ];
  const colors = [
    "#dc3847",
    "#257383",
    "#dc3847",
    "#7051bd",
    "#2064c3",
    "#24865a",
    "#ca416b",
    "#32749e",
    "#9d4b99",
  ];
  let ctx,
    paused = matchMedia("(prefers-reduced-motion: reduce)").matches;
  function rect(x, y, w, h, c) {
    ctx.fillStyle = c;
    ctx.fillRect(Math.round(x), Math.round(y), w, h);
  }
  // Draw the head last so the same sprite can serve as an engine portrait.
  function deer(x, y, i, pose = 0, bust = false) {
    const o = "#241c37",
      cream = "#ffe6b8",
      white = "#fffaf0",
      red = colors[i],
      dark = [
        "#9d4c31",
        "#793d2c",
        "#8d402c",
        "#753a2d",
        "#894429",
        "#a05b3b",
        "#833626",
        "#6a3829",
        "#6c4337",
      ][i],
      fur = [
        "#cb7140",
        "#ae5734",
        "#cb6439",
        "#b35c3d",
        "#ba5e32",
        "#d38755",
        "#cd5632",
        "#a55b38",
        "#b1774f",
      ][i],
      light = [
        "#f79957",
        "#d98a51",
        "#fa964d",
        "#e8945c",
        "#e18a4f",
        "#ffbb71",
        "#ff8d54",
        "#d89162",
        "#e5a473",
      ][i];
    function b(a, d, w, h, c) {
      rect(x + a, y + d, w, h, c);
    }
    function seg(a, d, r, f, c, w = 1) {
      let n = Math.max(Math.abs(a - r), Math.abs(d - f), 1);
      for (let t = 0; t <= n; t++)
        b(a + ((r - a) * t) / n, d + ((f - d) * t) / n, w, w, c);
    }
    function shape(rows, c) {
      for (let [u, v, w, h] of rows) b(u, v, w, h, c);
    }
    if (!bust) {
      for (let j = 0; j < 4; j++) {
        let u = [13, 19, 29, 35][j],
          shift = [-2, 2, -2, 2][j] + (pose === 1 && j === 0 ? -2 : 0);
        seg(u, 36, u + shift, 45, o, 5);
        seg(u + 1, 37, u + shift + 1, 45, j % 2 ? fur : dark, 3);
        b(u + shift - 1, 48, 6, 3, o);
        b(u + shift, 48, 3, 1, "#5a3441");
      }
      shape(
        [
          [37, 29, 7, 7],
          [41, 27, 5, 7],
          [45, 26, 3, 5],
        ],
        o,
      );
      shape(
        [
          [38, 30, 5, 4],
          [42, 28, 3, 4],
          [45, 27, 2, 3],
        ],
        cream,
      );
      shape(
        [
          [10, 26, 27, 14],
          [14, 29, 26, 13],
          [20, 27, 19, 12],
          [34, 31, 7, 8],
        ],
        o,
      );
      shape(
        [
          [11, 27, 24, 12],
          [14, 30, 25, 11],
          [20, 28, 18, 12],
          [34, 32, 6, 6],
        ],
        dark,
      );
      shape(
        [
          [12, 28, 24, 9],
          [18, 30, 21, 8],
          [34, 32, 6, 4],
        ],
        fur,
      );
      b(22, 28, 14, 2, light);
      b(36, 30, 2, 2, light);
      b(17, 39, 14, 2, cream);
      b(13, 32, 6, 7, cream);
      for (let [u, v] of [
        [27, 31],
        [32, 33],
        [36, 31],
        [25, 35],
      ])
        b(u, v, 2, 2, cream);
    }
    let dy = pose === 2 ? -1 : 0;
    y += dy;
    for (let z of [-1, 1]) {
      let a = z < 0 ? 8 : 21;
      for (let pass = 0; pass < 2; pass++) {
        let w = pass ? 2 : 4,
          col = pass ? "#edaf62" : o;
        let line = (p, q, r, s) =>
          seg(a + z * p + pass, q + pass, a + z * r + pass, s + pass, col, w);
        line(0, 14, 0, 8);
        line(0, 8, 4, 6);
        line(4, 6, 4, 1 + (i % 3));
        line(4, 6, 8, 6);
        line(8, 6, 9, 3);
        line(0, 10, -2, 8);
        line(-2, 8, -2, 5 + (i % 2));
        if (i % 3 === 1) line(8, 6, 10, 8);
      }
    }
    shape(
      [
        [2, 13, 7, 6],
        [0, 12, 6, 4],
        [21, 12, 10, 7],
        [27, 11, 6, 5],
      ],
      o,
    );
    shape(
      [
        [3, 14, 5, 4],
        [1, 13, 4, 2],
        [23, 13, 7, 5],
        [28, 12, 4, 3],
      ],
      light,
    );
    b(24, 15, 5, 2, "#ef8b7f");
    shape(
      [
        [7, 11, 14, 2],
        [5, 13, 19, 3],
        [4, 16, 21, 11],
        [6, 25, 18, 4],
        [8, 28, 14, 2],
        [1, 21, 13, 7],
        [3, 27, 12, 3],
      ],
      o,
    );
    shape(
      [
        [8, 12, 12, 2],
        [6, 14, 17, 4],
        [5, 16, 19, 10],
        [7, 25, 16, 3],
        [9, 28, 12, 1],
      ],
      dark,
    );
    shape(
      [
        [8, 12, 12, 3],
        [6, 14, 16, 5],
        [5, 16, 17, 9],
        [7, 24, 12, 3],
      ],
      fur,
    );
    shape(
      [
        [9, 12, 10, 2],
        [7, 14, 6, 2],
        [6, 16, 5, 5],
        [13, 14, 3, 1],
      ],
      light,
    );
    shape(
      [
        [2, 22, 12, 5],
        [4, 26, 13, 3],
        [9, 24, 11, 4],
        [7, 20, 4, 4],
        [12, 26, 10, 2],
      ],
      cream,
    );
    b(17, 22, 5, 2, "#f58265");
    b(13, 17, 4, 6, o);
    b(12, 18, 1, 4, o);
    b(14, 18, 2, 2, white);
    b(5, 18, 2, 4, o);
    b(5, 18, 1, 1, white);
    if (pose === 3) {
      b(12, 17, 5, 6, fur);
      b(12, 20, 5, 1, o);
      b(5, 18, 2, 4, light);
      b(5, 20, 2, 1, o);
    }
    shape(
      [
        [0, 21, 7, 5],
        [1, 20, 5, 7],
        [6, 25, 1, 2],
        [7, 27, 4, 1],
        [11, 26, 1, 1],
      ],
      o,
    );
    b(1, 22, 5, 3, i === 2 ? "#fc323b" : "#503343");
    b(2, 21, 3, 2, i === 2 ? "#ff8084" : "#92716b");
    b(2, 22, 2, 1, white);
    shape(
      [
        [10, 29, 15, 5],
        [12, 33, 9, 2],
        [21, 27, 5, 6],
        [21, 31, 6, 7],
        [24, 35, 5, 5],
      ],
      o,
    );
    shape(
      [
        [11, 30, 14, 3],
        [13, 33, 7, 1],
        [22, 28, 3, 4],
        [22, 32, 4, 5],
        [25, 36, 3, 3],
      ],
      red,
    );
    b(14, 30, 2, 4, cream);
    b(18, 30, 2, 4, cream);
    b(23, 34, 3, 1, cream);
    b(25, 37, 3, 1, cream);
    if (i === 1 || i === 5) {
      for (let a of [3, 10]) {
        let z = a === 3 ? 6 : 9;
        b(a, 17, z, 1, o);
        b(a, 22, z, 1, o);
        b(a, 18, 1, 4, o);
        b(a + z - 1, 18, 1, 4, o);
      }
      b(9, 18, 1, 1, o);
    }
    if (i === 4 || i === 7) {
      b(4, 12, 21, 4, o);
      b(6, 10, 16, 3, o);
      b(8, 8, 12, 2, o);
      b(5, 13, 19, 2, white);
      b(7, 11, 14, 2, red);
      b(9, 9, 10, 2, red);
      b(12, 6, 5, 4, white);
    }
    if (i === 6 || i === 3) {
      shape(
        [
          [19, 10, 4, 5],
          [24, 10, 4, 5],
          [22, 11, 4, 3],
        ],
        o,
      );
      shape(
        [
          [20, 11, 2, 3],
          [25, 11, 2, 3],
          [22, 12, 3, 1],
        ],
        red,
      );
    }
    if (i === 8) {
      b(19, 17, 6, 8, o);
      b(20, 18, 4, 6, red);
      b(22, 15, 3, 4, o);
      b(17, 12, 7, 3, o);
    }
    if (i === 0 || i === 1 || i === 6) {
      b(22, 30, 4, 4, o);
      b(23, 30, 2, 3, "#ffcf64");
    }
  }
  function rng(seed) {
    return () => ((seed = (seed * 16807) % 2147483647) - 1) / 2147483646;
  }
  let scene,
    beat = 0;
  function landscape(i) {
    let el = get("land"),
      w = el.clientWidth,
      h = el.clientHeight,
      m = w <= 720,
      scale = m ? 2 : Math.min(4, Math.max(2, Math.round(w / 445))),
      W = (el.width = Math.ceil(w / scale)),
      H = (el.height = Math.ceil(h / scale)),
      R = rng(303);
    ctx = el.getContext("2d");
    const ground = getComputedStyle(document.documentElement)
      .getPropertyValue("--bg")
      .trim();
    let grad = ctx.createLinearGradient(0, 0, 0, H);
    for (let [a, c] of [
      [0, "#101b40"],
      [0.35, "#1b3267"],
      [0.62, "#345399"],
      [0.78, "#aa92cc"],
      [0.86, "#ffb6a9"],
      [1, "#a2b4eb"],
    ])
      grad.addColorStop(a, c);
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, W, H);
    let y0 = H - (m ? 113 : Math.min(135, Math.round(H * 0.68))),
      X = Math.round(W * (m ? 0.47 : 0.68)),
      Y = H - (m ? 24 : 29),
      mx = Math.round(W * (m ? 0.75 : 0.8)),
      my = m ? y0 + 7 : Math.max(20, H * 0.21);
    let sky = ctx.createRadialGradient(mx, my, 3, mx, my, 57);
    sky.addColorStop(0, "#f9cf8c44");
    sky.addColorStop(1, "#f9cf8c00");
    ctx.fillStyle = sky;
    ctx.fillRect(0, 0, W, H);
    for (let t = 0; t < W * 0.48; t++) {
      let a = Math.floor(R() * W),
        b = Math.floor(R() * (H - 30));
      if ((m ? b < y0 - 4 : a < W * 0.51) && R() < 0.87) continue;
      rect(a, b, 1, 1, R() < 0.5 ? "#91cefc" : "#fff5e1");
      if (R() < 0.13) {
        rect(a - 1, b, 3, 1, "#ffecbb");
        rect(a, b - 2, 1, 5, "#ffecbb");
      }
    }
    for (let j = -11; j <= 11; j++) {
      let d = Math.round(Math.sqrt(125 - j * j));
      rect(mx - d, my + j, d * 2, 1, "#ffebb5");
      rect(mx - d, my + j, d * 2 - 2, 1, "#fff4d1");
    }
    for (let t = 0; t < 21; t++) {
      let a = R() * W,
        b = y0 + R() * 51 + 4;
      if (!m && a < W * 0.5) continue;
      for (let j = 0; j < 7; j++)
        rect(
          a + R() * 30,
          b + R() * 4,
          4 + Math.round(R() * 9),
          1,
          "#f2d0fc24",
        );
    }
    for (let layer = 0; layer < 3; layer++) {
      let top = H - [55, 46, 33][layer],
        u = 0;
      for (let a = 0; a < W; a++) {
        u = u * 0.83 + (R() - 0.5) * 1.9;
        let b =
          top +
          Math.sin(a * 0.052 + layer * 3) * 6 +
          Math.sin(a * 0.102 + layer) * 3 +
          u;
        if (!m && a < W * 0.47) b += 13;
        if (layer === 0)
          b -= Math.max(
            0,
            31 - Math.abs(a - mx + 30) * 0.85,
            19 - Math.abs(a - mx - 32) * 0.75,
          );
        rect(a, b, 1, 100, ["#5b72ba", "#395393", "#243c73"][layer]);
        if (layer === 0 && b < top - 7)
          rect(a, b, 1, Math.round((top - b) * 0.27 + R() * 2), "#adb8eb");
        if (layer > 0 && R() < 0.44) {
          let ht = R() * 7;
          rect(a, b - ht, 1, 10, layer === 1 ? "#395393" : "#243c73");
        }
      }
    }
    // Tree silhouettes sit on separate depth planes.
    function pine(a, b, t, shade = 0) {
      let d = ["#293f78", "#142858", "#0e2149"][shade],
        lit = ["#92abe1", "#a9ccf5", "#beddfb"][shade];
      rect(a - 1, b - 7, 3, 9, d);
      for (let j = 0; j < 4; j++) {
        let ht = Math.floor(t * (0.26 + j * 0.034)),
          v = b - t + Math.round(j * t * 0.17);
        for (let n = 0; n < ht; n++) {
          let r = Math.floor(n * 0.57),
            l = R() < 0.45 ? 1 : 0;
          rect(a - r, v + n, r * 2 + 1 + l, 1, d);
          if (n < ht * 0.68) {
            rect(
              a - r,
              v + n,
              Math.max(1, Math.ceil((r + 1) * (0.7 + R() * 0.65))),
              1,
              lit,
            );
            if (R() > 0.42) rect(a + r - 1, v + n, 2, 1, "#658bc2");
          }
        }
      }
    }
    for (let j = 0; j < 40; j++) pine(R() * W, H - 22, 11 + R() * 24);
    function house(a, b, s) {
      let box = (x, y, w, h, c) => rect(a + x * s, b + y * s, w * s, h * s, c);
      let d = "#242649";
      box(-11, -13, 23, 14, d);
      box(-10, -11, 21, 11, "#984451");
      box(-10, -10, 10, 10, "#bd5a46");
      box(5, -22, 4, 10, d);
      box(5, -22, 4, 2, "#f9d8ce");
      for (let j = 0; j < 12; j++) {
        box(-j - 2, j - 23, 2 * j + 5, 1, d);
        if (j > 4) box(-j + 3, j - 23, 2 * j - 5, 1, "#ae4e41");
      }
      for (let j = 0; j <= 13; j++) {
        box(-j - 1, j - 25, 3, 3, "#fbf4ed");
        box(j, j - 25, 3, 3, "#bad4fc");
      }
      for (let x of [-8, 5]) {
        box(x - 1, -9, 6, 7, d);
        box(x, -8, 4, 5, "#ffb252");
        box(x, -8, 3, 4, "#ffe893");
        box(x + 1, -8, 1, 5, "#bf6645");
        box(x, -6, 4, 1, "#bf6645");
        box(x - 1, -3, 6, 1, "#fff2d6");
      }
      box(-2, -8, 5, 9, d);
      box(-1, -7, 3, 7, "#6c3542");
      box(-1, -15, 3, 3, "#ffe190");
      for (let j = 0; j < 7; j++)
        box(
          6 + Math.round(Math.sin(j) * 2) + j,
          -25 - j * 2,
          2 + j,
          2,
          "#ffefff45",
        );
    }
    house(m ? W * 0.2 : W * 0.893, H - 29, m ? 1 : 2);
    if (!m) house(W * 0.51, H - 25, 1);
    for (let j = 0; j < 12; j++) {
      let a = R() * W;
      if (a < (m ? 0.09 : 0.44) || a > W * 0.97)
        pine(a, H - 14, 20 + R() * 21, 1);
    }
    pine(W - 3, H - 14, m ? 57 : 85, 2);
    pine(W - 21, H - 21, m ? 41 : 55, 1);
    pine(6, H - 14, m ? 43 : 56, 2);
    if (!m) pine(W * 0.585, H - 27, 52, 1);
    for (let a = 0; a < W; a++) {
      let d = Math.round(
        15 + Math.sin(a * 0.032) * 4 + Math.sin(a * 0.1) * 1.5,
      );
      d = Math.max(d, Math.round(H - Y + 1 - Math.pow((a - X) / 35, 2) * 3));
      rect(a, H - d, 1, 55, "#e0f1ff");
      rect(a, H - d + 2, 1, 39, "#b6d3fa");
      rect(a, H - d + 4 + Math.round(Math.sin(a * 0.11) * 2), 1, 36, "#d7ebff");
      rect(a, H - 8 - Math.round(Math.sin(a * 0.049) * 3), 1, 20, ground);
      if (R() < 0.18) rect(a, H - d + R() * 6, 3, 1, "#f9fcff");
    }
    function gift(a, b, c, r) {
      rect(a, b - 10, 13, 11, "#1b2851");
      rect(a + 1, b - 9, 11, 9, c);
      rect(a - 1, b - 10, 15, 3, c);
      rect(a + 5, b - 10, 3, 10, r);
      rect(a + 3, b - 12, 3, 2, r);
      rect(a + 8, b - 12, 3, 2, r);
    }
    gift(X + 24, Y + 1, "#db3448", "#ffd476");
    gift(X + 34, Y + 5, "#168f8c", "#fff1b6");
    rect(X - 24, Y + 1, 49, 2, "#83acdc");
    rect(X - 18, Y + 3, 35, 1, "#a0c6eb");
    let still = ctx.getImageData(0, 0, W, H),
      pen = ctx;
    scene = function (p) {
      ctx = pen;
      ctx.putImageData(still, 0, 0);
      deer(X - 23, Y - 50, i, p);
    };
    scene(0);
    const snow = get("snow"),
      tokens =
        "|> >> ..= .. ?? _ == != + - * / % <= >= > < ! && || | #[ #{ [ ] { } ( ) , : ; = // @ \x60".split(
          " ",
        );
    snow.style.setProperty("--height", h + 30 + "px");
    snow.innerHTML = "";
    for (let j = 0; j < (m ? 48 : 112); j++) {
      let span = document.createElement("span"),
        a = j < 10 ? 49 + R() * 47 : R() * 98,
        op = j < tokens.length,
        dur = 10 + R() * 17;
      span.className = "flake";
      span.textContent = op ? tokens[j] : "";
      if (!op) span.style.display = "block";
      span.style.cssText =
        (op ? "" : "background:white;width:3px;height:3px;") +
        "left:" +
        a +
        "%;font-size:" +
        (op ? 12 + Math.round(R() * 7) : 5 + Math.round(R() * 7)) +
        "px;--opacity:" +
        (m || a < 47 ? 0.14 : op ? 0.68 : 0.8) +
        ";animation-duration:" +
        dur +
        "s;animation-delay:-" +
        R() * dur +
        "s";
      snow.append(span);
    }
  }
  function motion() {
    document.body.classList.toggle("paused", paused);
    get("motion").innerHTML =
      '<svg width="14" height="14" fill="currentColor" viewBox="0 0 14 14" aria-hidden="true"><path d="' +
      (paused ? "M2 0L14 7L2 14Z" : "M2 0h3v14H2zM9 0h3v14H9z") +
      '"/></svg>';
    get("motion").title = paused ? "Start animation" : "Pause animation";
    get("motion").setAttribute("aria-label", get("motion").title);
    if (paused) scene(0);
  }
  for (const portrait of document.querySelectorAll("canvas[data-reindeer]")) {
    ctx = portrait.getContext("2d");
    deer(3, 2, herd.indexOf(portrait.dataset.reindeer), 0, true);
  }
  const field = document.querySelector("[data-scene]");
  if (!field) return;
  const active = herd.indexOf(field.dataset.scene);
  const preference = matchMedia("(prefers-reduced-motion: reduce)");
  try {
    if (!paused) paused = localStorage.snowfall === "paused";
  } catch {}
  let visible = true;
  let timer;
  function update() {
    clearInterval(timer);
    if (paused || !visible || document.hidden) return;
    timer = setInterval(() => {
      beat = (beat + 1) % 32;
      if ([5, 7, 16, 17, 25, 26].includes(beat))
        scene(beat === 16 ? 3 : beat === 5 ? 2 : beat === 25 ? 1 : 0);
    }, 150);
  }
  landscape(active);
  motion();
  get("motion").hidden = false;
  get("motion").onclick = () => {
    paused = !paused;
    try {
      localStorage.snowfall = paused ? "paused" : "running";
    } catch {}
    motion();
    update();
  };
  preference.addEventListener("change", (e) => {
    paused = e.matches;
    motion();
    update();
  });
  new ResizeObserver(() => landscape(active)).observe(field);
  new MutationObserver(() => landscape(active)).observe(
    document.documentElement,
    { attributes: true, attributeFilter: ["data-theme"] },
  );
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    field.classList.toggle("offscreen", !visible);
    update();
  }).observe(field);
  document.addEventListener("visibilitychange", update);
})();
