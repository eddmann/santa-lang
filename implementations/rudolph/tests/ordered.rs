//! Small-map promotion, native vector keys, aliasing, and canonical hashes.
use std::process::Command;

fn check(src: &str, expected: &str) {
    let run = Command::new(env!("CARGO_BIN_EXE_santa"))
        .args(["-o", "json", "-e", src])
        .env("SANTA_RUDOLPH_GC_STRESS", "1")
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    let result: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(result["value"], expected);
}

#[test]
fn short_keys_keep_first_order_through_promotion_and_tails() {
    check(r#"
        let first=#{ #[2,1]:11 }
        let short=first + #{#[1,2]:27, 0:0, 1:1, 2:2, 3:3, 4:4}
        let wide=short + #{5:5}
        let [head,tail]=uncons(wide)
        let again=assoc(#[1,2],90,tail)
        let short_tail=uncons(short)[1]
        [first[#[1,2]],keys(short),head,tail[#[2,1]],keys(again),again[#[2,1]],keys(short_tail),size(uncons(first)[1])]
    "#,"[11, [#[2, 1], 0, 1, 2, 3, 4], [#[2, 1], 27], nil, [0, 1, 2, 3, 4, 5, #[1, 2]], 90, [0, 1, 2, 3, 4], 0]");
}

#[test]
fn compact_vector_keys_widen_and_distinguish_trailing_lanes() {
    check(
        r#"
        let k=map(|n| [n,n+1,n+2],list(0..130))
        let m=dict(zip(k,0..))
        let a=assoc([6,7,8,0],21,m)
        let b=assoc([6,7,8,nil],22,a)
        let c=assoc([6,7,8,-2147483648],23,b)
        let d=assoc([6,7,8,9223372036854775808],24,c)
        let tail=fold(d,|t,_| uncons(t)[1],0..90)
        [m[[6,7,8,0]],a[[6,7,8]],a[[6,7,8,nil]],b[[6,7,8,nil]],d[[6,7,8,-2147483648]],
         d[[6,7,8,0]],d[[6,7,8,9223372036854775808]],tail[[6,7,8]],tail[[91,92,93]],size(tail)]
    "#,
        "[nil, 6, nil, 22, 23, 21, 24, nil, 91, 44]",
    );
}

#[test]
fn removed_members_do_not_count_towards_the_depth_of_sets() {
    check(
        r#"
        let after=|f| fold(#[0],|s,_| f(s),0..1500)
        [after(|s| s+#[s]-#[s]),after(|s| uncons(#[s]+s)[1]),size(set(0..20)-set(1..19))]
    "#,
        "[#[0], #[0], 2]",
    );
}

#[test]
fn keys_ignore_representation_and_unused_inline_lanes() {
    check(
        r#"
        let shorter=uncons([90,1,2,3])[1]
        let widened=assoc(2,3,[1,2,"other"])
        let d=#{0:0,1:1,2:2,3:3,4:4,5:5,[1,2,3]:6,[[1,2,3]]:7}
        let s=#[[1,2,3],shorter,widened]
        [d[shorter],d[widened],d[[widened]],size(s),size(d)]
    "#,
        "[6, 6, 7, 1, 8]",
    );
}

#[test]
fn captured_cells_survive_all_spine_sizes() {
    check(
        r#"
        let make=|n| {let mut x=n; || {x=x+1; x}}
        let one=#{0:make(8)}
        let two=one + #{1:make(11)}
        let full=fold(two,|acc,k| assoc(k,make(k),acc),2..9)
        let tail=uncons(full)[1]
        [one[0](),full[0](),two[1](),tail[1](),tail[8]()]
    "#,
        "[9, 10, 12, 13, 9]",
    );
}
