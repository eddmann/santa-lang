use santa_dancer::{Config, Core, Event, Host, Program, STANDARD};

fn check(source: &str, expected: &str) {
    let code = Core::compile(source.as_bytes()).unwrap();
    assert_eq!(code.eval().unwrap().to_string(), expected);
}
fn error(source: &str, expected: &str) {
    let got = Core::compile(source.as_bytes())
        .and_then(|c| c.eval())
        .unwrap_err();
    assert_eq!(got.code, expected);
}
#[test]
fn lexical_positions() {
    let error = Core::compile("\u{feff}let n = \"🔭\"\r\n\tn[false]".as_bytes())
        .unwrap()
        .eval()
        .unwrap_err();
    assert_eq!((error.pos.line, error.pos.column), (2, 3));
    assert_eq!(error.code, "Type");
    assert_eq!(error.stack.len(), 1);
    let bad = Core::compile(b"1\r\nx=\xc3").err().unwrap();
    assert_eq!((bad.pos.line, bad.pos.column), (2, 3));
}
#[test]
fn static_order() {
    error("1/0; part_one: 1", "Section");
    error("input: 0; if false { let x = ; }", "Syntax");
    error("let f=|a,[b,..a]| nil", "Syntax");
    error("1/0; let [Unknown(x)] = []", "Syntax");
}
#[test]
fn required_binding_reports_first_failing_subpattern() {
    for (source, failing, code) in [
        ("let [Integer(x)] = []", "Integer", "Type"),
        ("let #{x: String(v)} = #{}", "String", "Type"),
        ("let List([#{x}]) = [1]", "#{x}", "Pattern"),
        (
            "let f=|[Integer(x)], y| x; f([false])(1)",
            "Integer",
            "Type",
        ),
        ("let f=|List([x, [y]])| y; f([1])", "[y]", "Pattern"),
        ("let [Integer(x), [y]] = [false, 0]", "Integer", "Type"),
        ("let [[x], Integer(y)] = [false, 0.1]", "[x]", "Pattern"),
    ] {
        let err = Core::compile(source.as_bytes())
            .unwrap()
            .eval()
            .unwrap_err();
        assert_eq!(err.code, code, "{source}");
        assert_eq!(
            err.pos.column as usize,
            source.find(failing).unwrap() + 1,
            "{source}"
        );
        assert_eq!(err.stack[0].1, err.pos);
    }
    let err = Core::compile(b"let f=map(42)\n  f([])")
        .unwrap()
        .eval()
        .unwrap_err();
    assert_eq!(err.code, "Type");
    assert_eq!((err.pos.line, err.pos.column), (2, 3));
}

#[test]
fn optional_patterns_fall_through_but_producer_errors_propagate() {
    check("if let [Integer(x)] = [] { x } else { 42 }", "42");
    check("match [false] { [Integer(x)] { x } _ { 42 } }", "42");
    check("let f=|Integer(x), y| x; let partial=f(false); 42", "42");
    error(
        "match map(|Integer(x)| x, seq([false])) { [a] { a } _ { 42 } }",
        "Type",
    );
    error(
        "if let [Integer(x)] = unfold(0, |_| 1/0) { x }",
        "ZeroDivision",
    );
    error(
        "let [Integer(x), y] = unfold(0, |i| if i == 0 { [false, 1] } else { 1/0 })",
        "Type",
    );
}

#[test]
fn register_lowering() {
    let code = Core::compile(b"let f=|x| if x == 0 {x} else { f(x-1) }; f(321)").unwrap();
    let dump = code.disassemble();
    for opcode in ["Closure(", "Branch(", "Binary(", "Tail(", "Call("] {
        assert!(dump.contains(opcode), "{dump}")
    }
    assert_eq!(code.eval().unwrap().to_string(), "0");
}
#[test]
fn forward_capture() {
    check(
        "let make=|n|{let a=|| b(); let b=|| n; a}; let p=make(23); let q=make(19); p()+q()",
        "42",
    );
    check("let f=||{let h=||x; let x=||1; h()()}; let x=||2; f()", "1");
    error("let f=|| g(); f(); let g=||nil", "Name");
}
#[test]
fn tail_partial_and_break() {
    check(
        "let a=|i,v| if i==0 {v} else {b(i-1)(v+1)}; let b=|i,v| a(i,v); a(10000,1)",
        "10001",
    );
    check(
        "breakable(|| { 1.. |> map(|i| { if i==4 { break 27 }; i }) |> list })",
        "27",
    );
}
#[test]
fn library_in_santa() {
    check("let numbers=lines >> filter_map(int); let total=numbers >> fold(0,+); total(\"15\\n?\\n27\")","42");
    check(
        "let values=[9007199254740993,9007199254740992.0]; [values[0] > values[1],-11/5,11 % -5]",
        "[true, -3, -4]",
    );
    check(
        "let d=#{ #[3,2]: nil, #[2,3]: 0 }; [keys(d),d[#[2,3]]]",
        "[[#[3, 2]], 0]",
    );
}
#[test]
fn effect_order() {
    error("let x=1; x = 1/0", "Immutable");
    error("#{ 1..: 1/0 }", "Hash");
    error("list(zip([], map(||nil,1..))); [..3,1/0]", "Type");
    check("let mut n=0; let xs=map(|i| {n=n+1;i},1..); match xs { [a, b] {nil} [x,..more] {[n,take(4,more),n]} }","[3, [2, 3, 4, 5], 5]");
}
#[test]
fn uncons_is_an_ordinary_definition() {
    check(
        "let uncons = |_| 7; [uncons([1]), first(#[4, 5]), fold(0, +, #[4, 5])]",
        "[7, 4, 9]",
    );
    error("match 1 { x if type(x) == \"Integer\" { 1 } }", "Name");
}
#[test]
fn graphemes_and_casing() {
    check("split(\"\", \"é🇮🇪क्ष👨‍🚒\")", r#"["é", "🇮🇪", "क्ष", "👨‍🚒"]"#);
    check("lower(\"ΟΣ ΟΣΑ\")", r#""ος οσα""#);
}
#[test]
fn regex_order() {
    check(r#"regex_match("((a)?b)+", "abb")"#, r#"["b", nil]"#);
    check(r#"regex_match_all("a*","a𐍈")"#, r#"["a", "", ""]"#);
    error(r#"regex_match("[a-b-c]", "")"#, "Regex");
    // Without groups the only element is the match, which can be empty.
    check(
        r#"[regex_match("[0-9]+","day 25"), regex_match("(?:a|b)*","cab"), regex_match("a","b"), regex_match("(a)|b","b")]"#,
        r#"[["25"], [""], [], [nil]]"#,
    );
    let nested = |n: usize| {
        format!(
            "regex_match(\"{}a{}\", \"a\") |> size",
            "(".repeat(n),
            ")".repeat(n)
        )
    };
    check(&nested(512), "512");
    error(&nested(513), "Resource");
}
#[test]
fn test_snapshots() {
    #[derive(Default)]
    struct Sink(Vec<String>);
    impl Host for Sink {
        fn event(&mut self, event: Event) {
            if let Event::EndTest(_, results, ok) = event {
                assert!(ok);
                for result in results.iter().flatten() {
                    self.0.push(result.actual.to_string());
                }
            }
        }
    }
    let p=Program::compile(b"let mut n=0; part_one: {n=7; input}; part_two: n; test: {input: {n=5; ||n}; part_one: input; part_two: 5}",false).unwrap();
    let mut sink = Sink::default();
    assert!(p
        .run(
            &mut sink,
            Config {
                test: true,
                ..Config::default()
            },
            STANDARD
        )
        .unwrap());
    assert_eq!(sink.0, ["<Function>", "5"]);
}

#[test]
fn sequence_join_and_chunk() {
    check(r#""é🇬🇧!" |> join("·")"#, r#""é·🇬🇧·!""#);
    check("#[3,1,3,2] |> chunk(2)", "[[3, 1], [2]]");
    error("chunk(0, #[])", "Domain");
    error(r#"join("", #{})"#, "Type");
}

#[test]
fn import_graph_is_eager_but_evaluation_is_lazy_and_per_store() {
    let mut reads = Vec::new();
    let source = br#"
        let mut n = 99
        if false { import "./dead.santa" }
        let f = || import "./lib/get.santa"
        [f() == import "./next.santa", f()(), f()(), n]
    "#;
    let code = Core::compile_with_resolver(source, Some("app/main.santa".as_ref()), |path| {
        reads.push(path.to_owned());
        Some(match path.to_str()? {
            "app/dead.santa" => b"1 / 0".to_vec(),
            "app/lib/get.santa" => br#"import ".././next.santa""#.to_vec(),
            "app/next.santa" => b"let mut n = 0; || { n = n + 1; n }".to_vec(),
            _ => return None,
        })
    })
    .unwrap();
    assert_eq!(reads.len(), 3);
    for _ in 0..2 {
        assert_eq!(code.eval().unwrap().to_string(), "[true, 1, 2, 99]");
    }
    assert_eq!(code.disassemble().matches("module ").count(), 3);
}

#[test]
fn imports_link_in_source_order_even_inside_sections() {
    let err = Program::compile_with_resolver(
        b"import \"./bad.santa\"\npart_one: import \"./missing.santa\"",
        false,
        Some("main.santa".as_ref()),
        |path| (path.to_str()? == "bad.santa").then(|| b"\nlet =".to_vec()),
    )
    .err()
    .unwrap();
    assert_eq!((err.code, err.pos.line), ("Syntax", 2));
}

#[test]
fn validate_sections_before_resolving_this_files_imports() {
    let entry = Some("main.santa".as_ref());
    let err = Program::compile_with_resolver(
        b"import \"./missing.santa\"\npart_one: 1\npart_one: 2",
        false,
        entry,
        |_| panic!("read a dependency before checking duplicate sections"),
    )
    .err()
    .unwrap();
    assert_eq!((err.code, err.pos.line), ("Section", 3));

    let err = Program::compile_with_resolver(b"import \"./lib.santa\"", false, entry, |path| {
        assert_eq!(path.to_str(), Some("lib.santa"));
        Some(b"import \"./missing.santa\"\npart_two: 42".to_vec())
    })
    .err()
    .unwrap();
    assert_eq!((err.code, err.pos.line), ("Section", 2));
}

fn reject_at(source: &str, code: &str, at: (u32, u32)) {
    let err = Program::compile(source.as_bytes(), false)
        .err()
        .unwrap_or_else(|| panic!("{source} should be rejected"));
    assert_eq!(
        (err.code, (err.pos.line, err.pos.column)),
        (code, at),
        "{source}"
    );
}
#[test]
fn the_earliest_section_violation_wins() {
    for (source, at) in [
        ("part_one: 1; test: ({ part_one: 1 })", (1, 14)),
        ("part_one: 1; @slow test: (({ part_one: 1 }))", (1, 14)),
        ("part_one: 1; test: { foo: 2 }", (1, 14)),
        ("part_one: 1; test: { test: { part_one: 1 } }", (1, 14)),
        ("part_one: 1; test: { input: 1; input: 2 }", (1, 14)),
        ("test: { part_one: 1; part_one: 2 }", (1, 9)),
        (
            "part_one: 1; test: { part_one: 1; foo: 2 }\nbad: 3",
            (1, 35),
        ),
        ("let f = || { part_one: 1 }\nbad: 1", (1, 14)),
        ("part_one: 1\npart_one: 2\ntest: 3", (2, 1)),
        ("test: { let x = { foo: 1 }; part_one: 1 }", (1, 19)),
        // The attribute is wrong, but the expectation is there.
        ("part_one: 1; test: { @slow part_one: 1 }", (1, 22)),
    ] {
        reject_at(source, "Section", at);
    }
}
#[test]
fn syntax_errors_name_the_unexpected_token() {
    for (source, column) in [
        (r#"match 1 { #{"a"} { 1 } }"#, 16),
        (r#"match 1 { -"a" { 1 } }"#, 12),
        ("match 1 { -nil { 1 } }", 12),
        (r#"let #{x: a, "z z"a: b} = 1"#, 18),
        ("size(..(_))", 9),
        ("\"a\\", 3),
        ("map |x| if x |> _ > 1 { 1 }", 14),
    ] {
        reject_at(source, "Syntax", (1, column));
    }
    // A complete subject or condition ends at a line break. A guard lies
    // within the braces of its match.
    reject_at("match f\n(1) { _ { 1 } }", "Syntax", (2, 1));
    check("(if size\n([1]) { 3 })", "3");
    check("match 1 { x if x == 1\n&& true { 2 } }", "2");
    check("1.. || true", "true");
}
#[test]
fn parentheses_do_not_move_a_diagnostic() {
    for (source, column) in [
        ("(zz)", 2),
        ("1 + (size(5))", 6),
        ("(size)(5)", 1),
        ("(+)([1], 3)", 2),
        ("(1 + 2)(3)", 1),
        ("let c = 1; if (c = 2) { 1 }", 16),
        ("#[1, (|x| x)]", 6),
        ("#{(|x| x): 1}", 3),
    ] {
        let err = Core::compile(source.as_bytes())
            .unwrap()
            .eval()
            .unwrap_err();
        assert_eq!(err.pos.column, column, "{source}");
    }
}
#[test]
fn braces_open_blocks_and_hash_brackets_open_sets() {
    check(
        "let x = 4; [{x}, {}, #[], #[x], #[2, ..[1, 2],]]",
        "[4, nil, #[], #[4], #[2, 1]]",
    );
    check("#[1\n-2, #[3]] + #[#{1: #[2]}[1]]", "#[-1, #[3], #[2]]");
    check(
        r#"["" + #["a"], if #[] { 1 } else { 2 }]"#,
        r##"["#[\"a\"]", 2]"##,
    );
    reject_at("{1, 2}", "Syntax", (1, 3));
    reject_at("# [1]", "Syntax", (1, 1));
    reject_at("let #[a] = 1", "Syntax", (1, 5));
    reject_at("match 1 { #[1] { 2 } }", "Syntax", (1, 11));
}
#[test]
fn nested_blocks_parse_once() {
    let nest = |inner: &str| format!("{}{inner}{}", "{ let a = ".repeat(60), "; a }".repeat(60));
    check(&nest("1"), "1");
    reject_at(&nest("1 1"), "Syntax", (1, 603));
}
#[test]
fn long_or_deep_source_is_a_resource_error() {
    // The library runs on its caller's stack. The command line reserves more.
    let run = std::thread::Builder::new().stack_size(64 << 20);
    run.spawn(long_or_deep_source).unwrap().join().unwrap();
}
fn long_or_deep_source() {
    let long = 300_000;
    for source in [
        format!("1{}", " + 1".repeat(long)),
        format!("id{}", "(1)".repeat(long)),
        format!("id{}", "[1]".repeat(long)),
        format!("id{}", " >> id".repeat(long)),
        format!("nil{}", " ?? nil".repeat(long)),
        format!("{}1", "let a = ".repeat(long)),
        format!("if 0 {{ 1 }}{}", " else if 0 { 1 }".repeat(long)),
        format!("|{}x{}| x", "[".repeat(long), "]".repeat(long)),
        "(".repeat(long),
        "{".repeat(long),
    ] {
        let err = Core::compile(source.as_bytes()).err().unwrap();
        assert_eq!(err.code, "Resource", "{}", &source[..20]);
    }
    check(&format!("1{}", " + 1".repeat(1500)), "1501");
}

#[test]
fn diagnostics_name_the_imported_file() {
    let run = |entry: &str, files: &'static [(&str, &str)]| {
        let source = files.iter().find(|f| f.0 == entry).unwrap().1;
        Core::compile_with_resolver(source.as_bytes(), Some(entry.as_ref()), |path| {
            let file = files.iter().find(|f| Some(f.0) == path.to_str())?;
            Some(file.1.as_bytes().to_vec())
        })
        .and_then(|core| core.eval())
        .unwrap_err()
    };
    let show = |e: santa_dancer::Error| {
        let at = |p| match e.file(p) {
            Some(file) => format!("{file}:{}:{}", p.line, p.column),
            None => format!("{}:{}", p.line, p.column),
        };
        let frames: Vec<_> = e
            .stack
            .iter()
            .map(|(n, p)| format!("{n} {}", at(*p)))
            .collect();
        format!("{} {} [{}]", e.code, at(e.pos), frames.join(", "))
    };
    // The top level of a module has no frame of its own.
    let files = &[
        ("app/main.santa", "let f = || import \"./lib/a.santa\"\nf()"),
        ("app/lib/a.santa", "\nimport \"../../b.santa\"(0)"),
        ("b.santa", "|x| 1 / x"),
    ];
    assert_eq!(
        show(run("app/main.santa", files)),
        "ZeroDivision ../b.santa:1:7 [<lambda> ../b.santa:1:7, f lib/a.santa:2:1, <top-level> 2:1]"
    );
    let files = &[
        ("main.santa", "\nlet f = || import \"./lib.santa\"\nf()"),
        ("lib.santa", "let x = 1\nx / 0"),
    ];
    let error = run("main.santa", files);
    assert!(error
        .to_string()
        .starts_with("ZeroDivision error in lib.santa, line 2, column 3: "));
    assert_eq!(
        show(error),
        "ZeroDivision lib.santa:2:3 [f lib.santa:2:3, <top-level> 3:1]"
    );
    // A static error, and an import that a dependency cannot resolve.
    let files = &[
        ("main.santa", "import \"./a.santa\""),
        ("a.santa", "import \"./b.santa\""),
        ("b.santa", "1 +"),
    ];
    assert_eq!(show(run("main.santa", files)), "Syntax b.santa:1:4 []");
    assert_eq!(
        show(run("main.santa", &files[..2])),
        "Import a.santa:1:1 []"
    );
}

#[test]
fn a_tail_call_into_the_library_keeps_its_caller() {
    for (source, frames) in [
        (
            "let f = |a| min(a, nil); f(1)",
            vec![("f", 13), ("<top-level>", 26)],
        ),
        (
            "let f = || { let r = breakable(|| upper(#[])); r }; f()",
            vec![("<lambda>", 35), ("f", 22), ("<top-level>", 53)],
        ),
        (
            "let f = |x| x(1); f(2)",
            vec![("f", 13), ("<top-level>", 19)],
        ),
        (
            "let f = |xs| map(|x| 1 / x, xs); f([0])",
            vec![("<lambda>", 24), ("f", 14), ("<top-level>", 34)],
        ),
    ] {
        for library in [STANDARD.to_vec(), [STANDARD, b"\n"].concat()] {
            let err = Program::compile(source.as_bytes(), false)
                .unwrap()
                .run(
                    &mut (),
                    Config {
                        optimized: true,
                        ..Config::default()
                    },
                    &library,
                )
                .unwrap_err();
            let stack: Vec<_> = err
                .stack
                .iter()
                .map(|(name, p)| (&**name, p.column))
                .collect();
            // Running the library source may also eliminate a caller's frame.
            if library == STANDARD || stack.len() == frames.len() {
                assert_eq!(stack, frames, "{source}");
            }
        }
    }
}
