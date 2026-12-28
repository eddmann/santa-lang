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
