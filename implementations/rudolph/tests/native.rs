//! Small end-to-end regression tests. Run against the real code generator,
//! linker and loader. No dependency on a conformance suite checkout.
use serde_json::{json, Value};
use std::process::Command;

fn run(program: &str, flags: &[&str], status: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_santa"))
        .args(["-o", "json", "-e", program])
        .args(flags)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(status), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn rudolph_identifies_itself_through_the_shared_cli() {
    let version = env!("CARGO_PKG_VERSION");
    let cli = env!("CARGO_BIN_EXE_santa");
    let text = Command::new(cli).arg("--version").output().unwrap();
    assert!(text.status.success());
    assert_eq!(
        String::from_utf8(text.stdout).unwrap().trim(),
        format!("Rudolph {version}")
    );
    let data = Command::new(cli)
        .args(["-o", "json", "-v"])
        .output()
        .unwrap();
    assert!(data.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&data.stdout).unwrap(),
        json!({"reindeer": "Rudolph", "version": version})
    );
}

#[test]
fn tinsel_forwards_commands_arguments_streams_and_status() {
    use std::{fs, io::Write, os::unix::fs::PermissionsExt, process::Stdio};
    let dir = tempfile::tempdir().unwrap();
    let cli = dir.path().join("santa");
    // Another test can start a process while this one still has a new
    // executable open, which keeps it busy. Let a child write it instead.
    let install = |from: &std::path::Path, to: &std::path::Path| {
        assert!(Command::new("cp")
            .args([from, to])
            .status()
            .unwrap()
            .success())
    };
    install(env!("CARGO_BIN_EXE_santa").as_ref(), &cli);
    let bin = dir.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let invoke = |command: &str| {
        Command::new(&cli)
            .env("PATH", &bin)
            .args([command, "--", "a file.santa"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let help = Command::new(&cli).arg("--help").output().unwrap();
    for command in ["fmt", "check"] {
        assert!(String::from_utf8_lossy(&help.stdout).contains(&format!("santa {command} ")));
        let missing = invoke(command).wait_with_output().unwrap();
        assert_eq!(missing.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&missing.stderr).contains("tinsel"));
    }
    for (folder, status) in [(bin.as_path(), 4), (dir.path(), 5)] {
        let helper = folder.join("tinsel");
        let script = format!(
            "#!/bin/sh\nread line\necho \"$# $1 $2 $3 $line\"\necho warning >&2\nexit {status}\n"
        );
        let draft = dir.path().join("draft");
        fs::write(&draft, script).unwrap();
        fs::set_permissions(&draft, fs::Permissions::from_mode(0o700)).unwrap();
        install(&draft, &helper);
        for command in ["fmt", "check"] {
            let mut child = invoke(command);
            child.stdin.take().unwrap().write_all(b"input\n").unwrap();
            let out = child.wait_with_output().unwrap();
            assert_eq!(out.status.code(), Some(status));
            assert_eq!(
                out.stdout,
                format!("3 {command} -- a file.santa input\n").as_bytes()
            );
            assert_eq!(out.stderr, b"warning\n");
        }
    }
}

#[test]
fn double_dash_runs_files_named_after_tools() {
    let dir = tempfile::tempdir().unwrap();
    for command in ["fmt", "check"] {
        std::fs::write(dir.path().join(command), "6 * 7").unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_santa"))
            .current_dir(dir.path())
            .args(["--", command])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, b"42\n");
    }
}

#[test]
fn promotion_and_guarded_dispatch() {
    let src = r#"let mut calls=0
    let next=|| { calls=calls+1; 4611686018427387903 }
    let v=next()+1
    [v, -v-1, 3000000000*3000000000, calls, 2*0.5, "a"+12, 42 > -1]"#;
    assert_eq!(
        run(src, &[], 0)["value"],
        r#"[4611686018427387904, -4611686018427387905, 9000000000000000000, 1, 1.0, "a12", true]"#
    )
}

#[test]
fn memo_and_location_isolation() {
    let src = "let mut count=1
    let f=memoize(|k| {count=count+k;count})
    input: f(2)
    part_one: [input,f(3),count]
    part_two: [f(2),count]";
    let doc = run(src, &[], 0);
    assert_eq!(doc["part_one"]["value"], "[3, 6, 6]");
    assert_eq!(doc["part_two"]["value"], "[3, 3]")
}

#[test]
fn library_compiles_as_ordinary_source() {
    let src = concat!(
        include_str!("../../../stdlib/standard.santa"),
        "\nlet fold=nil\n1..=5 |> map(_*2) |> sum"
    );
    assert_eq!(run(src, &[], 0)["value"], "30")
}

#[test]
fn forward_closure_survives_tail_transfer() {
    let src = "let even=|n| if n==0 {true} else {odd(n-1)}
    let odd=|n| if n==0 {false} else {even(n-1)}
    even(10000)";
    assert_eq!(run(src, &[], 0)["value"], "true")
}

#[test]
fn callback_origin() {
    let src = "let cb=|x| 4 / x\nmap(cb,[0])";
    let doc = run(src, &[], 2);
    assert_eq!(doc["location"], json!({"line":1,"column":14}));
    assert_eq!(doc["stack"][0]["function"], "cb")
}

#[test]
fn nested_pattern_and_spread_keep_their_own_demand_sites() {
    for (src, caller, token) in [
        ("id(..   unfold(0,|i| 1/0))", "<top-level>", ".."),
        (
            "let fetch=|[[x]]| x; fetch([unfold(0,|i| 1/0)])",
            "fetch",
            "[x]",
        ),
    ] {
        let doc = run(src, &[], 2);
        assert_eq!(doc["code"], "ZeroDivision");
        assert_eq!(doc["location"]["column"], src.find('/').unwrap() + 1);
        assert_eq!(doc["stack"][1]["function"], caller);
        assert_eq!(doc["stack"][1]["column"], src.find(token).unwrap() + 1);
    }
}

#[test]
fn binding_errors_point_at_the_first_failing_node() {
    for (src, node, code) in [
        ("let [Integer(x)] = []", "Integer", "Type"),
        ("let List([[x]]) = [0]", "[x]", "Pattern"),
        ("let #{x: Integer(n)} = #{}", "Integer", "Type"),
        ("let [.._, Integer(x)] = seq([])", "Integer", "Type"),
        (
            "let f = |[Integer(x)], y| x; f([false])(0)",
            "Integer",
            "Type",
        ),
        ("let f = |[[x]]| x; f([1])", "[x]", "Pattern"),
        (
            "let f = |Function(g), xs| g(xs); f(0, [])",
            "Function",
            "Type",
        ),
    ] {
        let doc = run(src, &[], 2);
        assert_eq!(doc["code"], code, "{src}");
        assert_eq!(
            doc["location"],
            json!({"line":1, "column":src.find(node).unwrap()+1}),
            "{src}"
        );
    }
}

#[test]
fn optional_tag_checks_and_delayed_arguments() {
    let src = r#"let f = |Integer(x), y| x + y
    let pending = f(false)
    let a = if let [Integer(x)] = seq([]) { x } else { 1 }
    let b = match [false] { [Integer(n)] { n } _ { 2 } }
    [a, b, match pending { Function(_) { true } }]"#;
    assert_eq!(run(src, &[], 0)["value"], "[1, 2, true]");
    let producer = "if let [Integer(x)] = unfold(0, |_| 1 / 0) { x } else { nil }";
    assert_eq!(run(producer, &[], 2)["code"], "ZeroDivision");
    let doc = run("let f = map(42)\nf([])", &[], 2);
    assert_eq!(doc["code"], "Type");
    assert_eq!(doc["location"], json!({"line":2, "column":1}));
}

#[test]
fn join_and_chunk_accept_sequences() {
    let src = r#"let groups = chunk(2)
    let combine = join("·")
    [combine("é🇬🇧!"), combine(""), groups(#[3, 1, 3, 2]), groups(#[])]"#;
    assert_eq!(
        run(src, &[], 0)["value"],
        r#"["é·🇬🇧·!", "", [[3, 1], [2]], []]"#
    );
    assert_eq!(run("chunk(0, #[])", &[], 2)["code"], "Domain");
    assert_eq!(run("chunk(0, #{})", &[], 2)["code"], "Type");
    assert_eq!(run(r#"join("-", #{})"#, &[], 2)["code"], "Type");
}

#[test]
fn terminating_unfold_handles_whole_traversals_and_limits() {
    let src = r#"let xs=unfold(0,|i| if i<4 { [i,i+1] })
    let [a,..mid,z]=xs
    [a, mid, z, xs[-2], xs[-5], [..xs], size(xs), sum(xs),
     list(limit(3,flat_map(repeat,3..4))), list(flat_map(|x| [x,x],xs))]"#;
    assert_eq!(
        run(src, &[], 0)["value"],
        "[0, [1, 2], 3, 2, nil, [0, 1, 2, 3], 4, 6, [3, 3, 3], [0, 0, 1, 1, 2, 2, 3, 3]]"
    );
    assert_eq!(run("bound([])", &[], 2)["code"], "Name");
    assert_eq!(run("unfold(_,id,0)", &[], 2)["code"], "Arity");
    assert_eq!(
        run(r#"require(true,"Unbounded")"#, &[], 2)["code"],
        "Domain"
    );
}

#[test]
fn cached_match_prefix_remembers_end() {
    let src = r#"let mut calls=0
    let xs=unfold(0,|i| { calls=calls+1; if i==0 { [nil,1] } })
    match xs {
      [_,_] { false }
      [..rest] { [list(rest), list(rest), calls] }
    }"#;
    assert_eq!(run(src, &[], 0)["value"], "[[nil], [nil], 2]");
}

#[test]
fn pull_order_preserves_callback_effects() {
    let src = r#"let mut n=0
    let xs=map(|x| { n=n+1; x },1..=4)
    [list(limit(0,xs)),n,list(zip(xs,[7,8])),n,list(skip(6,xs)),n,
      list(by(2,xs)),n,size(xs),n]"#;
    assert_eq!(
        run(src, &[], 0)["value"],
        "[[], 0, [[1, 7], [2, 8]], 3, [], 7, [1, 3], 11, 4, 15]"
    );
}

#[test]
fn concrete_size_respects_shadowing_and_custom_core_library() {
    let src = r#"let original=size; let size=|_| 99; [original([nil, false]),size([1])]"#;
    assert_eq!(run(src, &[], 0)["value"], "[2, 99]");
    let library = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(library.path(), "let size=|_| 55").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_santa-core"))
        .env("SANTA_CONFORMANCE_LIBRARY", library.path())
        .args(["-o", "json", "-e", "size([1])"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["value"],
        "55"
    );
}

#[test]
fn indexed_keys_preserve_first_key_and_persistent_tails() {
    let src = r#"let d=dict([[#[1,2],7], [1,9], [1.0,10], [nil,nil], [#[2,1],8]])
    let [entry,tail]=uncons(d)
    let changed=assoc(1,99,assoc(#[2,1],12,tail))
    let mut n=0
    let cached=memoize(|x| { n=n+1; n })
    [entry,keys(changed),d[1],tail[1],changed[1],d[1.0],includes?(d,nil),
      includes?(tail,#[1,2]),changed[#[1,2]],cached([#[1,2],-0.0]),cached([#[2,1],0.0])]"#;
    assert_eq!(
        run(src, &[], 0)["value"],
        "[[#[1, 2], 8], [1, 1.0, nil, #[2, 1]], 9, 9, 99, 10, true, false, 12, 1, 1]"
    );
    assert_eq!(run("includes?(#[1],[id])", &[], 2)["code"], "Hash");
}

#[test]
fn grapheme_views_compose_and_hash_as_text() {
    let src = r#"let s="Xá👩‍👩‍👦🇫🇷Z"
    let middle=s[1..-1]
    let [first,tail]=uncons(middle)
    [size(s),size(middle),first,tail[-1],list(tail),includes?(#["á"],first),middle[1..][0..1]]"#;
    assert_eq!(
        run(src, &[], 0)["value"],
        r#"[5, 3, "á", "🇫🇷", ["👩‍👩‍👦", "🇫🇷"], true, "👩‍👩‍👦"]"#
    );
}

#[test]
fn fast_and_ordinary_library_share_pull_and_break_boundaries() {
    let src = r#"let mut visits=[]
    let input=map(|x| { visits=visits+[x]; if x==4 {break 43}; x },1..)
    let xs=flat_map(|x| if x==2 { [] } else { [nil,x] },input)
    let y=reduce(|a,x| a+x,filter_map(id,xs))
    let z=fold(0,|a,x| if x==3 {break a} else {a+x},input)
    let w=breakable(|| count(id,input))
    let old=map
    let map=|_,_| 42
    [y,z,w,visits,map(id,[]),old(_+1,#{1:2,3:4}),filter_map(id,[false,nil,0]),
     list(limit(5,zip(cycle([1,2]),iterate(_+2,0)))), sum([9007199254740992,1,1,0.0])]"#;
    let result = run(src, &[], 0);
    let plain = concat!(include_str!("../../../stdlib/standard.santa"), "\n");
    let reference = run(&format!("{plain}{src}"), &[], 0);
    assert_eq!(result["value"], reference["value"]);
}

#[test]
fn register_parameters_and_lexical_slots() {
    let source = r#"
    let f=|x| [x, x==nil, x??"nil"]
    let mk=|x| |y| [x,y]
    let shadow=|x| { let x=x+1; x }
    let apply=|op| 1 `op` 2
    let args=|..xs| xs
    [f(nil),f(false),mk("a")("b"),shadow(8),apply(+),
     args(),args(nil),args(nil,false),args(..[2,3]),args(1,2,3)]"#;
    assert_eq!(
        run(source, &[], 0)["value"],
        r#"[[nil, true, "nil"], [false, false, false], ["a", "b"], 9, 3, [], [nil], [nil, false], [2, 3], [1, 2, 3]]"#
    );
    assert_eq!(
        run("let mut x=1; let f=|x| x=3; f(2)", &[], 2)["code"],
        "Immutable"
    );
}

#[test]
fn nested_bindings_preserve_order_padding_and_parameter_lifetime() {
    let src = r#"
    let mut visits = []
    let source = unfold(1, |n| { visits=visits+[n]; [n,n+1] })
    let select = |_, [a, [b, c]], [d, e]| {
        let copy = id(a)
        [copy,a,b,c,d,e]
    }
    let [a,..middle,b,c] = [1,2]
    let [x,y,..empty] = [4]
    [select(false,[[3],source],[9]),visits,a,middle,b,c,x,y,empty]
    "#;
    assert_eq!(
        run(src, &[], 0)["value"],
        "[[[3], [3], 1, 2, 9, nil], [1, 2], 1, [], nil, 2, 4, nil, []]"
    );
    assert_eq!(
        run("let f=|[a,[b,c]]| a; f([1])", &[], 2)["code"],
        "Pattern"
    );
}

#[test]
fn updates_preserve_aliases_and_evaluation_order() {
    let src = r#"
    let mut s=#[1]
    let original=s
    let first=s=s+#[2]
    s=s+#[3]
    let mut d=#{1:4}
    let saved=d
    d=d+#{1:5,2:8}
    let mut xs=[1]
    let before=xs
    xs=xs+[xs]
    let extend=|| {xs=[99]; 2}
    xs=xs+[extend()]
    [original,first,s,saved,d,before,xs]
    "#;
    assert_eq!(
        run(src, &[], 0)["value"],
        "[#[1], #[1, 2], #[1, 2, 3], #{1: 4}, #{1: 5, 2: 8}, [1], [1, [1], 2]]"
    );
}

#[test]
fn uncons_steps_through_storage_and_respects_shadowing() {
    let src = r#"let step=uncons
    let uncons=|_| 99
    let walk=|n,xs| if let [_,tail]=step(xs) { walk(n+1,tail) } else { n }
    [uncons([1]),step([1]),take(2,seq([1,2])),
     walk(0,set(0..20000)),walk(0,dict(zip(0..20000,0..)))]"#;
    let start = std::time::Instant::now();
    assert_eq!(
        run(src, &[], 0)["value"],
        "[99, [1, []], [1, 2], 20000, 20000]"
    );
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

#[test]
fn ordered_tail_compaction_and_reinsertion() {
    let src = r#"
    let d=dict(zip(0..200,0..200))
    let drop=|n,x| if n==0 {x} else {drop(n-1,uncons(x)[1])}
    let tail=drop(132,d)
    let next=tail+#{0:9,150:3}
    let s=set(0..200)
    let suffix=drop(132,s)
    [size(tail),tail[0],d[0],next[0],next[150],tail[150],keys(next)[-1],
     includes?(suffix,0),list(suffix+#[0])[-1],size(s),size(suffix)]
    "#;
    assert_eq!(
        run(src, &[], 0)["value"],
        "[68, nil, 0, 9, 3, 150, 0, false, 0, 200, 68]"
    );
}

#[test]
fn sum_defers_numeric_failures_until_validation() {
    let wide = "9".repeat(400);
    let source = format!("sum([{wide},-{wide},4])");
    assert_eq!(run(&source, &[], 0)["value"], "4");
    assert_eq!(
        run(&format!("sum([{wide},0.0])"), &[], 2)["code"],
        "Numeric"
    );
    assert_eq!(
        run(&format!("sum([{wide},0.0,false])"), &[], 2)["code"],
        "Type"
    );
    let src = r#"let mut count=0
    let numbers=map(|x| {count=count+1; x},seq([9007199254740992,1,-9007199254740992,0.5]))
    [sum(numbers),count]"#;
    assert_eq!(run(src, &[], 0)["value"], "[0.5, 4]");
}

#[test]
fn local_words_survive_calls_and_body_cleanup() {
    let src = r#"
    let f = |a| {
        let pair = [a, a+1]
        let copy = pair
        let big = 9223372036854775808
        let values = [pair, copy, id(pair), big, big+1]
        [values, pair]
    }
    let capture = |x| { let y = x+1; || y }
    let mutate = |x| { let y=x; let mut z=y; || { z=z+1; z } }
    let g=mutate(8)
    [f(1),capture(4)(),g(),g()]
    "#;
    assert_eq!(
        run(src, &[], 0)["value"],
        "[[[[1, 2], [1, 2], [1, 2], 9223372036854775808, 9223372036854775809], [1, 2]], 5, 9, 10]"
    );
    assert_eq!(
        run("let f=|n| {let a=n; a=2}; f(1)", &[], 2)["code"],
        "Immutable"
    );
}

#[test]
fn direct_calls_keep_partial_holes_spreads_and_effect_order() {
    let src = r#"
        let mut log = []
        let trace = |x| { log=log+[x]; x }
        let triple = |x,y,z| [x,y,z]
        let invoke = |n| triple(trace(n),trace(n+1),trace(n+2))
        let mut xs=[1,2,3]
        let change=|| {xs=[9,8,7];5}
        xs=assoc(0,change(),xs)
        [invoke(1),log,triple(1,_,3)(2),triple(1,..[2,3]),xs]
    "#;
    assert_eq!(
        run(src, &[], 0)["value"],
        "[[1, 2, 3], [1, 2, 3], [1, 2, 3], [1, 2, 3], [5, 8, 7]]"
    );
}

#[test]
fn each_visits_once_and_preserves_break_return_and_failure() {
    let src = r#"
        let mut log=[]
        5..=1 |> each |i| {
            if i==4 {return nil}
            if i==2 {break 99}
            let pair=[i,i]
            log=log+[pair]
        }
        1..1 |> each |i| {log=[]}
        log
    "#;
    assert_eq!(run(src, &[], 0)["value"], "[[5, 5], [3, 3]]");
    assert_eq!(
        run("let mut n=0; 0..4 |> each |i| {n=10/(i-2)}", &[], 2)["code"],
        "ZeroDivision"
    );
}

#[test]
fn compact_lists_widen_without_changing_keys_or_siblings() {
    let src = r#"
        let a=[1,2]
        let b=assoc(0,"x",a)
        let c=assoc(0,1,b)
        let d=assoc(0,9223372036854775808,a)
        let lookup=#{a: 42}
        let xs=[1,2,3,4,5,6,7]
        [a,b,c,d,lookup[c],xs[0..2],lookup[xs[0..2]],zip(a,b)]
    "#;
    assert_eq!(
        run(src, &[], 0)["value"],
        r#"[[1, 2], ["x", 2], [1, 2], [9223372036854775808, 2], 42, [1, 2], 42, [[1, "x"], [2, 2]]]"#
    );
}

#[test]
fn cache_reloads_input_and_checks_compiled_ir() {
    use std::fs;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let evaluate = |source: &str, hit: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_santa"));
        if hit {
            cmd.env("CC", dir.join("missing-linker"));
        }
        let result = cmd
            .current_dir(dir)
            .env("SANTA_RUDOLPH_CACHE", dir.join("cache"))
            .args(["-o", "json", "-e", source])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        serde_json::from_slice::<Value>(&result.stdout).unwrap()["value"].clone()
    };
    fs::write(dir.join("data"), "12").unwrap();
    assert_eq!(evaluate("int(read(\"data\"))", false), "12");
    fs::write(dir.join("data"), "34").unwrap();
    assert_eq!(evaluate("int(read(\"data\"))", true), "34");
    assert_eq!(evaluate("int(read(\"data\"))+1", false), "35");
    assert_eq!(fs::read_dir(dir.join("cache")).unwrap().count(), 2);
}

#[test]
fn jit_needs_neither_linker_nor_tempfile() {
    let dir = tempfile::tempdir().unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_santa"))
        .env_remove("SANTA_RUDOLPH_CACHE")
        .env("PATH", "/nonexistent")
        .env("CC", "/nonexistent")
        .env("CLANG", "/nonexistent")
        .env("TMPDIR", dir.path().join("absent"))
        .args(["-e", "[1,2,3] |> map(_ * 2) |> sum"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"12\n");
}

#[test]
fn coordinate_storage_widens_without_changing_live_keys_or_snapshots() {
    let src = r#"let rows = map(|i| [i,i+1], list(0..300))
    let table = dict(zip(rows,0..))
    let tail = fold(table, |t,_| uncons(t)[1], 0..168)
    let mixed = assoc([168.0,169], 40, assoc([0,1],42,tail))
    let changed = assoc(128, [-2147483648,nil], rows)
    [size(tail),size(mixed),first(keys(mixed)),mixed[[168,169]],mixed[[168.0,169]],
     table[[0,1]],tail[[0,1]],mixed[[0,1]],changed[128],rows[128],changed[255],
     changed[128..259][-1],size(set(rows))]"#;
    assert_eq!(
        run(src, &[], 0)["value"],
        "[132, 134, [168, 169], 168, 40, 0, nil, 42, [-2147483648, nil], [128, 129], [255, 256], [258, 259], 300]"
    );
}

#[test]
fn direct_recursion_respects_depth_and_forward_lookup() {
    let depth = "let depth=|n| if n==0 {0} else {1+depth(n-1)}; depth";
    assert_eq!(run(&format!("{depth}(1023)"), &[], 0)["value"], "1023");
    assert_eq!(run(&format!("{depth}(5000)"), &[], 2)["code"], "Resource");
    let src = "let first_fn=|x| later(x); first_fn(1); let later=|n| n+1";
    assert_eq!(run(src, &[], 2)["code"], "Name");
}

#[test]
fn integer_storage_is_invisible_at_both_word_boundaries() {
    let doc = run(
        r#"
        let hi = 9223372036854775807
        let lo = -9223372036854775808
        let d = #{[hi,lo]: "yes"}
        [hi+1, lo-1, lo / -1, lo % -1, -lo, d[[hi+1-1,lo-1+1]],
         hi < hi+1, lo-1 < lo, hi+1 == 9223372036854775808,
         bit_shift_right(bit_shift_left(-3,90),90), bit_shift_right(lo,65),
         hi / -2, hi % -2, lo / 3, lo % 3, size((hi-2)..=(hi+1))]
    "#,
        &[],
        0,
    );
    assert_eq!(
        doc["value"],
        r#"[9223372036854775808, -9223372036854775809, 9223372036854775808, 0, 9223372036854775808, "yes", true, true, true, -3, -1, -4611686018427387904, -1, -3074457345618258603, 1, 4]"#
    );
}

#[test]
fn flat_callbacks_preserve_lexical_state_and_earlier_arguments() {
    let doc = run(
        r#"
        let mut x=40
        let next=|n| {
            let mut x=x+n
            let pair=[x, x=x+1]
            if n {x=x+3}
            [pair,x]
        }
        let capture=|n| {let mut local=n; || {local=local+1; local}}
        let f=capture(8)
        let g=capture(4)
        [map(next,[1,0]),x,f(),g(),f()]
    "#,
        &[],
        0,
    );
    assert_eq!(
        doc["value"],
        "[[[[41, 42], 45], [[40, 41], 41]], 40, 9, 5, 10]"
    );
}

#[test]
fn pipeline_saturation_keeps_holes_shadows_and_order() {
    let doc = run(
        r#"
        let mut log=[]
        let mark=|x| {log=log+[x]; x}
        let xs=[mark(1)] |> push(mark(2))
        let append=3 |> push(_)
        let shadow=|push| [7] |> push(4)
        [xs,log,append([8]),shadow(|a| |b| [a,b])]
    "#,
        &[],
        0,
    );
    assert_eq!(doc["value"], "[[1, 2], [1, 2], [8, 3], [4, [7]]]");
}

#[test]
fn indexed_diagnostics_keep_unicode_and_physical_newlines() {
    let doc = run("\u{feff}let a=1\r\nlet b=2\r[\"🎄é\",1/0]", &[], 2);
    assert_eq!(doc["code"], "ZeroDivision");
    assert_eq!(doc["location"], json!({"line":3,"column":8}));
}

#[test]
fn cache_separates_solve_test_and_general_modes() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let source = "part_one: 42; test: {part_one: 42}";
    for hit in [false, true] {
        for mode in ["solve", "test", "general"] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_santa"));
            cmd.env("SANTA_RUDOLPH_CACHE", &cache)
                .env_remove("SANTA_RUDOLPH_GENERAL");
            if hit {
                cmd.env("CC", dir.path().join("no_linker"));
                cmd.env("TMPDIR", dir.path().join("no_temp"));
            }
            if mode == "test" {
                cmd.arg("-t");
            } else if mode == "general" {
                cmd.env("SANTA_RUDOLPH_GENERAL", "1");
            }
            let output = cmd.args(["-o", "json", "-e", source]).output().unwrap();
            assert!(output.status.success(), "{mode}: {output:?}");
            let result: Value = serde_json::from_slice(&output.stdout).unwrap();
            if mode == "test" {
                assert_eq!(result["tests"].as_array().unwrap().len(), 1);
            } else {
                assert_eq!(result["part_one"]["value"], "42");
            }
        }
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 3);
    }
}

#[test]
fn delayed_callbacks_report_the_consumer_but_contracts_keep_their_origin() {
    for exe in [
        env!("CARGO_BIN_EXE_santa"),
        env!("CARGO_BIN_EXE_santa-core"),
    ] {
        let error = |operation: &str, consumer: &str| {
            let source = format!("let make = |n| {operation}\nlet a = make(0..)\nlet force = || size({consumer})\nforce()");
            let output = Command::new(exe)
                .env("SANTA_CONFORMANCE_LIBRARY", "../../stdlib/standard.santa")
                .args(["-o", "json", "-e", &source])
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            serde_json::from_slice::<Value>(&output.stdout).unwrap()
        };
        for consumer in ["list(a)", "uncons(a)"] {
            let e = error("map(|x| 1 / x, n)", consumer);
            assert_eq!(e["code"], "ZeroDivision");
            assert_eq!(
                e["stack"],
                json!([
                    {"function":"<lambda>", "line":1, "column":26},
                    {"function":"force", "line":3, "column":21},
                    {"function":"<top-level>", "line":4, "column":1}
                ])
            );
            let e = error("flat_map(|x| x, n)", consumer);
            assert_eq!(e["code"], "Type");
            assert_eq!(e["location"], json!({"line":1, "column":16}));
        }
    }
}

#[test]
fn a_guard_lambda_sees_later_functions_of_its_body() {
    for (src, value) in [
        (
            "let mut h = nil; match 1 { y if (h = || g(y)) { nil } }; let g = |y| y + 4; h()",
            "5",
        ),
        (
            "let f = |a| { let mut k = nil
               match [a] { [b] if any?(|v| { k = || g(v + b); true }, [1]) { 0 } }
               let g = |n| n * 10
               k() }
             f(1)",
            "20",
        ),
        (
            "let mut h = nil; match 1 { y if false {0} _ if (h = || g()) { nil } }; let g = || 6; h()",
            "6",
        ),
    ] {
        assert_eq!(run(src, &[], 0)["value"], value, "{src}");
    }
    // An arm's own block still hides the later items of the enclosing Body.
    let src = "let mut h = nil; match 1 { _ { h = || g(); nil } }; let g = || 5; h()";
    assert_eq!(run(src, &[], 2)["code"], "Name");
}

#[test]
fn diagnostics_follow_evaluation_order_and_the_named_token() {
    for (src, column) in [
        ("fold(z, +, 1..q)", 6),
        ("1..q |> fold(z, +)", 4),
        ("fold(z, +, [1])", 6),
        ("1 `foo` 2", 4),
        ("1 ` foo ` 2", 5),
    ] {
        let doc = run(src, &[], 2);
        assert_eq!(doc["code"], "Name", "{src}");
        assert_eq!(doc["location"]["column"], column, "{src}");
    }
    let doc = run("let f = |a, b| 1 / b\n1 `f` 0", &[], 2);
    assert_eq!(doc["stack"][1]["column"], 3);
}

#[test]
fn a_hyphen_can_end_a_class_range() {
    let src = r#"[regex_match_all("[+--A]", "ab+-,1"), regex_match_all("[ --a-c]", "x-a c"),
        regex_match_all("[+--]", "a+-,"), regex_match_all("[a-]", "-ab")]"#;
    assert_eq!(
        run(src, &[], 0)["value"],
        r#"[["+", "-", ","], ["-", "a", " ", "c"], ["+", "-", ","], ["-", "a"]]"#
    );
    assert_eq!(
        run(r#"regex_match("[a-b-c]", "b")"#, &[], 2)["code"],
        "Regex"
    );
}
