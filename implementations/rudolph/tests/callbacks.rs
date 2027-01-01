//! Exercise the optimized program emitter and the ordinary Santa library
//! on the same inputs. The source path disables all library replacements.
use serde_json::Value;
use std::{path::Path, process::Command};

fn compare(source: &str) {
    let mut expected = None;
    for source_mode in [true, false] {
        let exe = if source_mode {
            env!("CARGO_BIN_EXE_santa-core")
        } else {
            env!("CARGO_BIN_EXE_santa")
        };
        let mut cmd = Command::new(exe);
        if source_mode {
            cmd.env(
                "SANTA_CONFORMANCE_LIBRARY",
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../stdlib/standard.santa"),
            );
        }
        let result = cmd
            .env("SANTA_RUDOLPH_GC_STRESS", "1")
            .args(["-o", "json", "-e", source])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let doc: Value = serde_json::from_slice(&result.stdout).unwrap();
        if let Some(want) = &expected {
            assert_eq!(&doc["value"], want);
        } else {
            expected = Some(doc["value"].clone());
        }
    }
}

#[test]
fn repeated_callbacks_preserve_holes_captures_and_promotion() {
    compare(
        r#"
        let shift=7
        let f=|x,y,z| x*y+z+shift
        let g=f(_,2,_)
        let h=g(3,_)
        let mut k=0
        let lazy=map(|i| {k=i; i},1..4)
        let var=|x,y| x+y+k
        let tuple=|x,..more| [x,more]
        let partial=tuple(_)
        [map(h,[1,2,3]),map(f(2,_,3),[0,1.5,4611686018427387903]),
         fold(0,g,1..4),fold(0,var,lazy),k,partial(1,2,3),
         list(map(g(4,_),2..5)),count(f(_,0,-7),1..6),sort(|x,y| x-y,[5,2,3])]
    "#,
    );
}

#[test]
fn effectful_range_loops_survive_llvm_cleanup() {
    // InstCombine can need more than one iteration on these bodies. Its textual
    // pass checks for a fixed point by default and aborts the process.
    for body in [
        "t + 2 * (i % 7)",
        "t + (i % 7) * 2 + i",
        "(t + i * 3) % 1009",
    ] {
        compare(&format!(
            "let mut t = 0; 1..=100 |> each |i| {{ t = {body} }}; t"
        ));
    }
}

#[test]
fn lazy_skip_preserves_pulls_repetition_and_old_snapshots() {
    compare(
        r#"
        let mut seen=[]
        let xs=map(|x| {seen=seen+[x]; if x!=2 {x}},0..5)
        let ys=skip(2,xs)
        let old=seen
        let a=take(1,ys)
        let next=seen
        let b=list(ys)
        [old,a,next,b,seen,skip(2,4..=2),skip(3,4..=2),skip(7,4..2),
         skip(2,#[3,1,5,4]),take(3,skip(10,5..)),
         match skip(0,1..) { LazySequence(_) { true } }]
    "#,
    );
}

#[test]
fn packed_ranges_keep_endpoints_and_aliases() {
    compare(
        r#"
        let a=list(129..=1)
        let b=take(260,-10..)
        let c=assoc(128,"value",a)
        let d=list(-2147483648..-2147483500)
        let e=take(150,2147483540..)
        [size(a),a[128],a[0],a[120..],b[127],b[-1],c[-1],d[0],e[149],
         size(list(0..128)),size(list(0..=128)),size(list(129..1)),size(take(8,128..0))]
    "#,
    );
}

#[test]
fn eager_text_maps_respect_service_identity_and_order() {
    compare(
        r#"
        let xs = ["StraßeΟΣ" * 120, "İΣ🇬🇧" * 100] * 128
        let loud = upper
        let mut calls = 0
        let upper = |x| { calls = calls + 1; calls }
        let numbered = map(upper, xs)
        let a = map(loud, xs)
        let b = map(lower, xs)
        let c = map(md5, xs)
        [calls, numbered[0], numbered[-1], md5(join("", a)),
         md5(join("", b)), md5(join("", c)), take(1, map(loud, seq(["a", nil])))]
    "#,
    );
}
