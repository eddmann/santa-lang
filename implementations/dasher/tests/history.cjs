// Retain every previous version while rewriting the same 33 positions.
module.exports = [
  [
    `let seed = [[0] * 33, dict(map(|i| [i, 0], 0..33))]
     let step = |[xs, d], i| {
       let k = i % 33
       [assoc(k, i, xs), assoc(k, i, d)]
     }
     let versions = scan(seed, step, list(1..=300))
     let valid = |i| {
       let [xs, d] = versions[i]
       let k = i % 33
       xs[k] == i && d[k] == i && size(d) == 33
     }
     [size(versions), all?(valid, 0..=300), sum(versions[0][0]), sum(versions[0][1])]`,
    "[301, true, 0, 0]",
  ],
  [
    `let a = [0] * 1025
     let b = assoc(-1, nil, assoc(32, 42, a))
     let c = assoc(0, 7, b[32..])
     let d = assoc(1, nil, [8, 9])
     let e = d + [3]
     [a[-1], b[-1], b[32], c[0], c[-1], (c * 2)[993],
      d, e, d + [4], #{d: 5}[[8, nil]], assoc(0, 1, [nil])]`,
    "[0, nil, 42, 7, nil, 7, [8, nil], [8, nil, 3], [8, nil, 4], 5, [1]]",
  ],
  [
    `let d = #{#[1, 2]: 1, nil: 2, 17: 3}
     let e = assoc(#[2, 1], 4, d)
     let f = assoc(nil, 5, e)
     let g = assoc(17, 6, e)
     let s = #[1, 2, 3]
     [values(d), values(e), values(f), values(g), keys(e),
      (s - #[1]) + #[1], (s - #[3]) + #[4], s]`,
    "[[1, 2, 3], [4, 2, 3], [4, 5, 3], [4, 2, 6], [#[1, 2], nil, 17], #[2, 3, 1], #[1, 2, 4], #[1, 2, 3]]",
  ],
  [
    `let a = "xe" + "́y"
     let b = "a🇦🇧b"
     let c = "0👩‍🚀1"
     [a[1], b[1], a[-2], c[1], b[1..=1], a[1..-1]]`,
    '["é", "🇦🇧", "é", "👩‍🚀", "🇦🇧", "é"]',
  ],
];
