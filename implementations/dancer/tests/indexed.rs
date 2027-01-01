//! Scaled differential and alias checks for packed Lists, range loops and
//! dictionary publication. The reference uses the ordinary callback VM.
use serde_json::Value;
use std::process::Command;
fn observe(source: &str, gc: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_santa"))
        .env("SANTA_DANCER_GC", gc)
        .env("SANTA_DANCER_FAST", "1")
        .args(["-o", "json", "-e", source])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let v: Value = serde_json::from_slice(&output.stdout).unwrap();
    v["value"].as_str().unwrap().to_owned()
}
fn check(source: &str, expected: &str) {
    assert_eq!(observe(source, "on"), expected);
    assert_eq!(observe(source, "stress"), expected);
}
#[test]
fn append_regression_and_aliases() {
    let source = r#"
        let grow = |scores, a, b| {
          if size(scores) >= 258555 {return scores}
          let x = scores[a]
          let y = scores[b]
          let total = x + y
          let next = if total >= 10 { scores + [1, total-10] } else { push(total, scores) }
          let m = size(next)
          grow(next, (a+x+1)%m, (b+y+1)%m)
        }
        let xs=grow([3,7],0,1)
        let wide=assoc(0,100000000000000000000000,xs)
        let twice=xs+xs
        [size(xs),xs[-2..],xs[0],wide[0],size(twice),twice[258553..258557],xs==twice[0..258555]]
    "#;
    assert_eq!(
        observe(source, "on"),
        "[258555, [1, 0], 3, 100000000000000000000000, 517110, [1, 0, 3, 7], true]"
    );
}
#[test]
fn sparse_retention_and_overwrite() {
    check(
        r#"
        let make=||{let mut n=2; || {n=n+1}}
        let blank=[nil]*30000000
        let f=assoc(-2,make(),blank)
        let clear=assoc(-2,nil,f)
        let tail=f[-3..]
        [blank[-2],f[-2](),tail[1](),clear[-2],size(clear),clear==blank]
    "#,
        "[nil, 3, 4, nil, 30000000, true]",
    );
}
#[test]
fn list_outcomes_and_snapshots() {
    check(
        r#"
        let mut xs=[nil]*1024
        let old=xs
        0..1024 |> each |i| { xs=assoc(i,i+1,xs) }
        let captured=xs
        let xs2=assoc(0,nil,xs)
        let ys=push(99,xs2[0..2])
        [old[0],captured[0],xs2[0],xs[-1],ys,xs==list(1..1025),#{xs:1}[list(1..1025)]]
    "#,
        "[nil, 1, nil, 1024, [nil, 2, 99], true, 1]",
    );
}
#[test]
fn packed_dict_order_removal_and_publication() {
    check(
        r#"
        let d=1023..=0 |> fold(#{},|acc,i|acc |> assoc(i,i+10))
        let tail=uncons(d)[1]
        let again=tail |> assoc(1023, nil)
        let mixed=again |> assoc("text", 0) |> assoc(2,"two")
        [first(keys(d)),last(keys(d)),d[2],tail[1023],last(keys(again)),size(again),last(keys(mixed)),mixed[2],d==assoc(2,12,d)]
    "#,
        "[1023, 0, 12, nil, 1023, 1024, \"text\", \"two\", true]",
    );
}
#[test]
fn numeric_loop_chain_and_late_fallback() {
    check(
        r#"
        let mut d=#{0:5,1:9}
        let snapshot=d
        let mut x=0
        0..1025 |> each |i|{
            d=d |> assoc(0,d[1]) |> assoc(1,d[0])
            x=x+d[0]
        }
        [d[0],d[1],snapshot[0],x]
    "#,
        "[9, 5, 5, 7177]",
    );
    check(
        r#"
        let mut d=#{}
        let mut x=0
        0..1025 |> each |i|{
            x=x+1
            d=assoc(i,if i<1024 {i} else {9223372036854775807+1},d)
        }
        [size(d),x,d[1024]]
    "#,
        "[1025, 1025, 9223372036854775808]",
    );
    check(
        r#"
        let mut d=#{0:0}
        0..1025 |> each |i|{
            let old=d
            d=assoc(0,i,d)
            d=assoc(1,old[0],d)
        }
        [d[0],d[1]]
    "#,
        "[1024, 1023]",
    );
}

#[test]
fn repeated_values_are_sparse_shared_and_gc_safe() {
    check(
        r#"
        let make=|| { let mut n=4; || { n=n+1 } }
        let xs=[0]*8388608
        let ys=assoc(-1,nil,xs)
        let zs=assoc(-1,0,ys)
        let fs=[make()]*8388608
        let tail=fs[-2..]
        let mixed=push(nil,tail)
        [size(xs),ys[-1],xs[-1],xs==zs,fs[0](),tail[1](),mixed[0](),mixed[-1]]
    "#,
        "[8388608, nil, 0, true, 5, 6, 7, nil]",
    );
    check(
        r#"
        let base=[#[1,2]]*1024
        let edit=assoc(511,#[2,1],base)
        [base==edit,list(base[511]),list(edit[511]),list(edit[510..513][1])]
    "#,
        "[true, [1, 2], [2, 1], [2, 1]]",
    );
}

#[test]
fn multi_table_and_scalar_callbacks() {
    // All captured arrays start out aliased. Updating either direction of
    // the chain must not change old snapshots or the other direction.
    check(
        r#"
        let blank=[0]*1024
        let mut left=blank
        let mut right=blank
        let mut scores=[0,0]
        let mut total=0
        1..=1024 |> each |n| {
            let i=n % 1024
            if i == 0 {
                let x=iterate(|j| left[j],1023) |> get(3)
                total=total+x
            } else {
                let prev=i-1
                left=assoc(i,prev,left)
                right=assoc(prev,i,right)
            }
            let k=n%2
            scores=assoc(k,scores[k]+5000000,scores)
        }
        [left[1],left[1023],right[0],right[1023],blank[1023],total,scores]
    "#,
        "[0, 1022, 1, 0, 0, 1020, [2560000000, 2560000000]]",
    );
    check(
        r#"
        let delta=-3
        let total=0..1024 |> fold(0, |a,i| a + (i / delta * delta + i % delta))
        let mut old=nil
        let mut last=0
        0..1024 |> each |i| {
            let value=old ?? 99
            old=i
            last=value
        }
        [total,last,old]
    "#,
        "[523776, 1022, 1023]",
    );
}

#[test]
fn packed_range_views_and_late_bailout() {
    check(
        "let xs=[10]*8388608; [sum(assoc(2,20,xs)),sum(list(1024..=1)),sum(list(1024..=1)[2..4])]",
        "[83886090, 524800, 2043]",
    );
    check(
        r#"
        let xs=list(1024..=0)
        let mut ys=push(20,xs[1..4])
        0..1024 |> each |i| { ys=assoc(1,ys[3]+i,ys) }
        let mut a=[1]*1024
        let mut b=[0]*1024
        let mut ticks=0
        0..1024 |> each |i| {
            ticks=ticks+1
            a=assoc(i,2,a)
            b=assoc(i,if i<1023 {a[i]} else {9223372036854775807+1},b)
        }
        [xs[2],xs[-1],ys,a[42],b[43],b[-1],ticks]
    "#,
        "[1022, 0, [1023, 1043, 1021, 20], 2, 2, 9223372036854775808, 1024]",
    );
}

#[test]
fn skipped_bindings_cannot_shadow_a_capture() {
    check(
        "let mut total=0; 0..1024 |> each |i| {let x=1; false && (let x=2); total=total+x}; total",
        "1024",
    );
    check(
        "let x=1; let mut total=0; 0..1024 |> each |i| {1 ?? (let x=2); total=total+x}; total",
        "1024",
    );
}

#[test]
fn bulk_growth_preserves_offsets_overrides_and_snapshots() {
    check(
        r#"
        let source=list(0..2050)
        let head=push(7,assoc(0,nil,source[1..1025]))
        let tail=assoc(2,81,[0]*1024)
        let joined=head+tail
        let mixed=joined+assoc(8,"eight",[nil]*2048)
        let wide=head+assoc(0,-2147483648,tail)
        let sparse=tail+assoc(0,nil,tail)
        [head[-1],tail[2],joined[0],joined[1023..1028],mixed[2057],
         wide[1025],sparse[1024..1027],source[1]]
    "#,
        "[7, 81, nil, [1024, 7, 0, 0, 81], \"eight\", -2147483648, [nil, 0, 81], 1]",
    );
}

#[test]
fn packed_slice_read_then_write_is_private() {
    check(
        r#"
        let source=list(0..2050)
        let mut xs=source[1..1025]
        let mut total=0
        0..1024 |> each |i| { total=total+xs[i] }
        let snapshot=xs
        0..1024 |> each |i| { xs=assoc(i,snapshot[i]+1,xs) }
        [total,source[1],snapshot[0],snapshot[-1],xs[0],xs[-1],xs==list(2..1026)]
    "#,
        "[524800, 1, 1, 1024, 2, 1025, true]",
    );
}

#[test]
fn numeric_capture_reads_writes_and_nested_lookups_respect_scope() {
    check(
        r#"
        let mut saved="old"
        let text="ab"
        let mut out=nil
        let mut total=0
        0..1024 |> each |i| {
            saved=i
            let saved=0
        }
        0..1024 |> each |i| {
            let chars=text
            let text=0
            out=chars
        }
        let previous=out
        out=nil
        0..1024 |> each |i| {
            out=iterate(|j| text[j],0) |> get(1)
        }
        0..1024 |> each |i| {
            if i%2==0 { total=total+1 } else { let total=100; total }
            total=total+1
        }
        [saved,previous,out,total]
    "#,
        r#"[1023, "ab", "a", 1536]"#,
    );
}

#[test]
fn repeated_short_edits_preserve_packed_snapshots_and_slices() {
    // More than one million elements, with reads and writes spanning
    // allocation blocks, a partial final block and a non-aligned slice.
    let src = r#"
        let original = list(0..1048587)
        let mut xs = original
        0..1024 |> each |i| { xs = assoc(4080+i, 0-i, xs) }
        let snapshot = xs
        let before = snapshot[4097]
        0..1024 |> each |i| { xs = assoc(4080+i, snapshot[4080+i]+2, xs) }
        let mut slice = xs[3..1048583]
        0..1024 |> each |i| {
            slice = assoc(1047556+i, i, slice)
        }
        let joined = slice + [0]*1048580
        [original[4097],before,snapshot[4097],xs[4097],slice[4094],xs[1048582],
         slice[-1],joined[1048579],joined[1048580],sum(slice[4077..5101])]
    "#;
    assert_eq!(
        observe(src, "on"),
        "[4097, -17, -17, -15, -15, 1048582, 1023, 1023, 0, -521728]"
    );
}

#[test]
fn shared_block_loop_preserves_wide_and_nil_values() {
    let src = r#"
        let mut xs = list(0..1048580)
        0..1024 |> each |i| { xs = assoc(4095+i,i,xs) }
        let old = xs
        0..1024 |> each |i| {
            xs = assoc(i,4294967296+i,xs)
            xs = assoc(i+1,xs[i],xs)
            xs = assoc(i,i,xs)
        }
        let edited = assoc(4096,nil,xs)
        [old[1024],xs[1023],xs[1024],edited[4096],xs[4096],old[4096]]
    "#;
    assert_eq!(observe(src, "on"), "[1024, 1023, 4294968319, nil, 1, 1]");
}

#[test]
fn shared_block_edits_roll_back_before_overflow_fallback() {
    let src = r#"
        let mut xs = list(0..1048580)
        let snapshot = xs
        let mut total = 0
        0..1024 |> each |i| {
            xs = assoc(i,xs[i]+1,xs)
            total = total + if i==1023 { 9223372036854775807+1 } else { 1 }
        }
        [snapshot[1023],xs[0],xs[1023],total]
    "#;
    assert_eq!(observe(src, "on"), "[1023, 1, 1024, 9223372036854776831]");
}

#[test]
fn assignment_only_reuses_the_actual_input() {
    check(
        r#"
        let mut xs = [0,1]
        let old = xs
        let edit = assoc
        let first = (xs = edit(0, xs, xs))
        xs = assoc(1, 4, xs)
        let other = [2,3]
        xs = assoc(0, 5, other)
        let mut d = #{}
        d = assoc([1,2], xs, d)
        let snapshot = d
        d = assoc([1,2], d, d)
        let assoc = |k, v, ys| [k, v, ys]
        xs = assoc(0, 8, xs)
        [old, first, other, xs, snapshot[[1,2]], d[[1,2]] == snapshot]
    "#,
        "[[0, 1], [[0, 1], 1], [2, 3], [0, 8, [5, 3]], [5, 3], true]",
    );
}

#[test]
fn compact_lists_preserve_hashes_bindings_and_prepend_order() {
    check(
        r#"
        let xs = [0,1,2,3,4,5,6,7]
        let grown = push(8,xs)
        let key = grown[0..8]
        let d = #{xs: 10}
        let read = |[a, _, c]| [a,c]
        let mut [a, b] = [9]
        b = a+1
        let suffix = list(0..200)
        let joined = [7,8,9]+suffix
        [d[key], size(#[xs,key]), read([3]), read(grown), b,
         joined[0..5], joined[-1], suffix[0], size(xs), size(grown)]
    "#,
        "[10, 1, [3, nil], [0, 2], 10, [7, 8, 9, 0, 1], 199, 0, 8, 9]",
    );
}

#[test]
fn short_numeric_loop_rolls_back_before_boxed_fallback() {
    check(
        r#"
        let mut xs = [0]*2048
        0..96 |> each |i| { xs=assoc(i, i, xs) }
        let before=xs
        let mut count=0
        0..96 |> each |i| {
            count=count+1
            xs=assoc(i, if i==95 { 9223372036854775807+1 } else { xs[i]+1 }, xs)
        }
        [count,before[31],xs[31],before[95],xs[95],xs[96]]
    "#,
        "[96, 31, 32, 95, 9223372036854775808, 0]",
    );
}
#[test]
fn short_loops_read_large_tables_in_place() {
    // Negative keys, nil, wide and foreign values, then a table that cannot be
    // converted and a callback that fails repeatedly before it succeeds.
    let source = r#"
        let d = dict(map(|i| [i * -1, if i == 9 { nil } else { i }], 0..20000)) + #{"k": 1, 7: 10000000000}
        let g = map(|i| if i == 4000 { "x" } else { i }, list(0..20000))
        let e = assoc(5, 10000000000, list(0..20000))
        let mut n = 0
        let row = |xs, y| fold(0, |a, x| a + (xs[y + x] ?? 1), 0..70)
        0..3 |> each |y| { 0..70 |> each |x| { n = n + (d[y - x] ?? 100) } }
        let late = |xs| fold(0, |a, i| if i == 69 && xs[0] == "s" { a + size("abc") } else { a + i }, 0..70)
        let tries = map(|i| late(if i < 40 { ["s"] } else { list(0..20000) }), 0..50) |> list
        [n, row(d, 0), row(d, -80), row(g, 0), row(e, 0), row(g, 19960), tries[0], tries[49]]
    "#;
    assert_eq!(
        observe(source, "on"),
        "[7612, 10000000068, 3185, 2415, 10000002410, 799210, 2349, 2415]"
    );
    let failing = "let g = list(map(|i| if i == 4000 { [] } else { i }, 0..20000)); fold(0, |a, x| a + g[3990 + x], 0..70)";
    let run = |fast| {
        let output = Command::new(env!("CARGO_BIN_EXE_santa"))
            .env("SANTA_DANCER_FAST", fast)
            .args(["-o", "json", "-e", failing])
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    assert_eq!(run("1")["code"], "Type");
    assert_eq!(run("1"), run("0"));
}
