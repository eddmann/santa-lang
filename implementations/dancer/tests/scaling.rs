//! Growth checks for shapes whose cost once depended on the wrong size. Each
//! runs at a size and at four times that size. Linear work takes about four
//! times as long and quadratic work sixteen. A short run always passes.
use std::{
    process::Command,
    time::{Duration, Instant},
};

fn time(source: &str) -> Duration {
    (0..2)
        .map(|_| {
            let start = Instant::now();
            let run = Command::new(env!("CARGO_BIN_EXE_santa"))
                .args(["-e", source])
                .output()
                .unwrap();
            let elapsed = start.elapsed();
            assert!(run.status.success(), "{source}");
            elapsed
        })
        .min()
        .unwrap()
}
fn grows_linearly(program: &str, size: usize) {
    let source = |n: usize| program.replace('N', &n.to_string());
    let large = time(&source(size * 4));
    if large > Duration::from_millis(1500) {
        let small = time(&source(size));
        assert!(
            large < small * 10,
            "{small:?} grew to {large:?} for four times the input: {program}"
        );
    }
}

#[test]
fn queues_and_stacks() {
    for program in [
        "let go = |q| if size(q) == 1 { q[0] } else { go(q[2..] + [q[0]]) }; go(list(1..=N))",
        "let xs = fold([0] * N, |a, i| assoc(i, [i], a), 0..N); zip(xs, rest(xs)) |> size",
        "let xs = fold(list(0..N), |a, i| assoc(i, 0.5, a), 0..N); size(by(2, xs))",
        "let go = |xs| match xs { [] { 0 } [_, ..r] { go(r) } }; go([0.5] * N |> assoc(5, 1))",
    ] {
        grows_linearly(program, 8000);
    }
}
#[test]
fn prepends_share_their_tail() {
    for start in ["[]", "list(0..N)", "[0] * N", "map(_ % 200, list(0..N))"] {
        grows_linearly(
            &format!("size(fold({start}, |xs, x| [x % 200, ..xs], 0..N))"),
            8000,
        );
    }
}
#[test]
fn short_loops_over_large_tables() {
    for program in [
        "let d = dict(map(|i| [i, i], 0..N)); map(|y| fold(0, |a, x| a + (d[y + x] ?? 0), 0..70), 0..N / 50) |> sum",
        "let g = list(map(_ % 9, 0..N)); map(|y| fold(0, |a, x| a + (g[y * 50 + x] ?? 0), 0..70), 0..N / 50) |> sum",
        "let d = dict(map(|i| [i, i], 0..N)); let mut n = 0; 0..N / 50 |> each |y| { 0..70 |> each |x| { n = n + d[x] } }; n",
        "let mut d = dict(map(|i| [i, i], 0..N)); 0..N / 50 |> each |y| { 0..70 |> each |x| { d = assoc(x, y, d) } }; d[5]",
        // The conversion fails at the last item of the list.
        "let mut g = list(map(id, 0..N)) + [\"x\"]; 0..N / 50 |> each |y| { 0..70 |> each |x| { g = assoc(x, y, g) } }; g[5]",
    ] {
        grows_linearly(program, 8000);
    }
}
// The definition in the library copies the rest of the collection each time.
#[test]
fn single_steps_through_large_collections() {
    for start in ["set(0..N)", "dict(zip(0..N, 0..N))"] {
        for program in [
            format!("let go = |xs, n| if let [_, rest] = uncons(xs) {{ go(rest, n + 1) }} else {{ n }}; go({start}, 0)"),
            format!("seq({start}) |> chunk(2) |> size"),
        ] {
            grows_linearly(&program, 8000);
        }
    }
}
#[test]
fn removing_a_few_shares_the_rest() {
    for program in [
        "size(fold(set(0..N), |s, i| s - #[i * 7919 % N], 0..N))",
        "let s = set(0..N); sum(map(|i| size(s - #[i]), list(0..N)))",
        "fold(set(0..N), |s, i| s + #[-i] - #[-i, 5], list(0..N)) |> last",
        "let d = assoc(\"a\", 1, dict(zip(0..N, 0..N))); sum(map(|_| { let #{a, ..r} = d; size(r) }, list(0..N)))",
    ] {
        grows_linearly(program, 8000);
    }
}
#[test]
fn repeated_items_after_many_edits() {
    grows_linearly(
        "let a = fold([0] * N, |a, i| assoc(i, \"x\", a), 0..N); size(fold(a, |a, _| a + [0] * 1024, 0..N / 40))",
        8000,
    );
}
#[test]
fn numbers_in_a_large_filled_list() {
    grows_linearly(
        "let mut g = [0] * N; 0..N / 100 |> each |y| { 0..70 |> each |x| { g = assoc(y * 100 + x, x + y, g) } }; sum(g)",
        400000,
    );
}
