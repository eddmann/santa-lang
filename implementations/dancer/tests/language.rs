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
            err.pos.column,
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
        "let d=#{ {3,2}: nil, {2,3}: 0 }; [keys(d),d[{2,3}]]",
        "[[{3, 2}], 0]",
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
fn graphemes_and_casing() {
    check("split(\"\", \"é🇮🇪क्ष👨‍🚒\")", r#"["é", "🇮🇪", "क्ष", "👨‍🚒"]"#);
    check("lower(\"ΟΣ ΟΣΑ\")", r#""ος οσα""#);
}
#[test]
fn regex_order() {
    check(r#"regex_match("((a)?b)+", "abb")"#, r#"["b", nil]"#);
    check(r#"regex_match_all("a*","a𐍈")"#, r#"["a", "", ""]"#);
    error(r#"regex_match("[a-b-c]", "")"#, "Regex");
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
    check("{3,1,3,2} |> chunk(2)", "[[3, 1], [2]]");
    error("chunk(0, {})", "Domain");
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
