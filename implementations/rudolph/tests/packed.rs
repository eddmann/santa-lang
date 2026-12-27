//! Integration tests running through Santa's CLI and the actual LLVM backend.
use std::process::Command;

fn value(program: &str) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_santa"))
        .args(["-o", "json", "-e", program])
        .env("SANTA_RUDOLPH_GC_STRESS", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn repeat_share_and_widen() {
    let result = value(
        r#"
        let blank = [nil] * 30000000
        let mut a = blank
        a = assoc(100, 1, a)
        a = assoc(127, -2147483648, a)
        a = assoc(128, 30000000000000000000000000, a)
        a = assoc(-1, "last", a)
        let keep = a
        a = a |> assoc(100, 2)
        [size(a), blank[100], keep[100], a[100], a[127], a[128], a[-1], a[29999998]]
    "#,
    );
    assert_eq!(
        result["value"],
        r#"[30000000, nil, 1, 2, -2147483648, 30000000000000000000000000, "last", nil]"#
    );
}

#[test]
fn slices_cursors_rotation_and_keys() {
    let result = value(
        r#"
        let a = list(0..600)
        let [_, ..b, _] = a[126..400]
        let c = b[1..130] + [500, 501]
        let d = assoc(c, true, #{})
        let flat = assoc(128, nil, list(0..129))
        let small = assoc(128, nil, list(0..129) + [])
        [size(b), b[0], b[-1], size(c), c[-4..], a[257], d[list(128..257) + [500,501]],
          rotate(2,c)[0..4], sum(seq(b)), flat == small, c + c == [..c,..c]]
    "#,
    );
    assert_eq!(result["value"],"[272, 127, 398, 131, [255, 256, 500, 501], 257, true, [500, 501, 128, 129], 71400, true, true]");
}

#[test]
fn escaped_references_and_runner_snapshots() {
    let result = value(
        r#"
        let mut data = [0] * 2048
        let mut map = #{1: 2}
        let install = || {
            let mut n = 5
            let change = || {n = n + 1; n}
            data = assoc(257, change, data)
            map = map |> assoc(3, change)
            nil
        }
        install()
        input: data
        part_one: {data = assoc(257, nil, data); [map[3](), input[257](), data[257]]}
        part_two: [input[257](), map[3](), data[257]()]
    "#,
    );
    assert_eq!(result["part_one"]["value"], "[6, 7, nil]");
    assert_eq!(result["part_two"]["value"], "[6, 7, 8]");
}

#[test]
fn assoc_after_reentry_or_shadowing() {
    let result = value(
        r#"
        let mut d = #{1:4}
        let change = || { d = #{1: 40}; 5 }
        d = d |> assoc(2, change())
        let snapshot = d
        d = assoc(2, change(), d)
        let own = |assoc| {
            let mut lst = [0] * 128
            lst = assoc(0,3,lst)
            lst[0]
        }
        [snapshot[1],snapshot[2],d[1],d[2],own(|k,v,lst| [v+9])]
    "#,
    );
    assert_eq!(result["value"], "[4, 5, 40, 5, 12]");
}

#[test]
fn pair_append_keeps_older_buffers() {
    let result = value(
        r#"
        let loop = |scores, a, b| {
            if size(scores) >= 258555 { return scores }
            let x = scores[a]
            let y = scores[b]
            let total = x+y
            let next = if total >= 10 { scores + [1, total-10] } else { push(total, scores) }
            let m = size(next)
            loop(next, (a+x+1)%m, (b+y+1)%m)
        }
        let original = [3,7]
        let result = loop(original,0,1)
        [size(result),result[-2..],original]
    "#,
    );
    assert_eq!(result["value"], "[258555, [1, 0], [3, 7]]");
}

#[test]
fn dense_edits_preserve_aliases_spines_and_slices() {
    let result = value(
        r#"
        let mut xs = [nil] * 4101
        0..1000 |> each |i| { xs = assoc(i * 3, i, xs) }
        let saved = xs
        let middle = saved[123..4000]
        let tail = uncons(saved)[1]
        xs = assoc(123, 888, xs)
        let wide = assoc(123, 9223372036854775808, saved)
        let appended = saved + [42]
        [saved[123], middle[0], tail[122], xs[123], wide[123],
         saved[-1], appended[-1], saved[2997], xs[2997], size(saved)]
    "#,
    );
    assert_eq!(
        result["value"],
        "[41, 41, 41, 888, 9223372036854775808, nil, 42, 999, 999, 4101]"
    );
}

#[test]
fn dense_alias_without_prior_slice_and_widen_on_write() {
    let result = value(
        r#"
        let mut xs = list(0..4096)
        0..512 |> each |i| { xs = assoc(i, -i, xs) }
        let prior = xs
        xs = assoc(127, nil, xs)
        xs = assoc(128, || 42, xs)
        let unchanged = prior[127..129]
        [unchanged, xs[127], xs[128](), prior[128], size(xs), prior == xs]
    "#,
    );
    assert_eq!(
        result["value"],
        "[[-127, -128], nil, 42, -128, 4096, false]"
    );
}

#[test]
fn constant_pages_trace_repeated_closures_and_widen_locally() {
    let result = value(
        r#"
        let make = || {
            let mut n = 0
            let next = || { n = n + 1; n }
            [next] * 2048
        }
        let a = make()
        let mid = a[122..1400]
        let b = assoc(3, nil, mid)
        let bits = [false] * 1024
        let changed = assoc(255, true, bits)
        let pairs = [[2,3]] * 1024
        [a[0](), a[1] == a[1024], b[-1](), b[3], mid[3](),
         changed[255], bits[255], changed[256], pairs[-1], assoc(42, 7, pairs)[42]]
        "#,
    );
    assert_eq!(
        result["value"],
        "[1, true, 2, nil, 3, true, false, false, [2, 3], 7]"
    );
}

#[test]
fn memo_keys_match_across_inline_widened_and_promoted_rows() {
    let result = value(
        r#"
        let mut calls = 0
        let remember = memoize |row, flag| { calls = calls + 1; [row[-1], flag] }
        let row = list(1..13)
        let old = assoc(11, nil, row)
        let widened = assoc(11, nil, assoc(11, -2147483648, old))
        let tail = uncons([0] + old)[1]
        let longer = old + [nil]
        [remember(old, true), remember(widened, true), remember(tail, true),
         remember(longer, true), remember(row, true), remember(old, false), calls]
        "#,
    );
    assert_eq!(
        result["value"],
        "[[nil, true], [nil, true], [nil, true], [nil, true], [12, true], [nil, false], 4]"
    );
}

#[test]
fn compare_packed_runs_across_page_offsets_and_widening() {
    let result = value(
        r#"
        let a = list(0..700)[127..565]
        let b = list(127..565)
        let wide = assoc(129, 256, assoc(129, "x", a))
        let mut dense = list(0..4096)
        0..4096 |> each |i| { dense = assoc(i, i, dense) }
        [a == b, wide == b, a == assoc(129, nil, b), b == assoc(-1, 0, a),
         b == a[0..-1], dense == list(0..4096), dense == assoc(4095, 7, dense)]
        "#,
    );
    assert_eq!(
        result["value"],
        "[true, true, false, false, false, true, false]"
    );
}

#[test]
fn packed_concatenation_keeps_visible_offsets_and_snapshots() {
    let output = value(
        r#"
        let a = list(0..4096)
        let b = a[123..501] + a[300..753]
        let c = b + b
        let d = assoc(831, "wider", c)
        let rows = [[1,2]] * 256
        let mixed = [0] * 256 + rows
        [size(b), b[0], b[377], b[378], b[-1], c[831], d[831], c[-1],
            a[123], mixed[256]]
        "#,
    );
    assert_eq!(
        output["value"],
        r#"[831, 123, 500, 300, 752, 123, "wider", 752, 123, [1, 2]]"#
    );
}
