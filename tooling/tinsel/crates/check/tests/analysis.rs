use tinsel_check::check;

fn codes(src: &str) -> Vec<&'static str> {
    check(src, true)
        .diagnostics
        .into_iter()
        .map(|d| d.code)
        .collect()
}

#[test]
fn scope_and_sections() {
    for (source, code) in [
        ("unknown(2)", "Name"),
        ("let x=1; x=3", "Immutable"),
        ("input: 1; input: 2", "Section"),
        ("test: { part_one: 2 }", "Section"),
        ("input: 1; let f=|| input; part_one: f()", "Name"),
        ("if false { part_one: 1 }", "Section"),
        ("let [x,x]=[1,2]", "Syntax"),
        ("let f=|| later; let later=10", "Name"),
    ] {
        assert_eq!(codes(source), [code], "{source}")
    }
    for src in [
        "let mut x=1; x=3",
        "let even=|n| if n {odd(n-1)} else {true}; let odd=|n| !even(n); even(3)",
        "let rotate=|a,b,c| c; rotate(1,2,3)",
        "input: 42; part_one: input; @slow test: {input: 2; part_one: 2}",
        "let f=|x| match x {Integer(i) {i+2} _ {nil}}; f(false)",
        "if let Integer(x) = false { x+2 }",
        "if false { missing }",
    ] {
        assert!(codes(src).is_empty(), "{src}")
    }
}

#[test]
fn binding_failures() {
    assert_eq!(codes("let Integer(i) = false"), ["Type"]);
    assert_eq!(codes("let [a,b] = 2"), ["Pattern"]);
    assert_eq!(codes("let f = |Integer(x)| x; f(false)"), ["Type"]);
    assert_eq!(codes("let [x, ..mid, y, z]=[1,2]; x+y"), ["Type"]);
    assert!(codes("let [x, ..mid, y, z]=[1,2]; x+z").is_empty());
}

#[test]
fn match_arms_see_only_values_they_accept() {
    for src in [
        // The length selects the arm, so no position is missing.
        r#"let instr=|i| match i {["add",a,b] {a+b} ["neg",a] {-a}}; [["add",1,2],["neg",3]] |> map(instr)"#,
        "match [1] {[a,b] {a+b} [a] {a+1}}",
        "match [1,2,3] {[a,..r] {a+1}}",
        "match [1] {[a,..m,z] {a+z} _ {0}}",
        "let total=|xs| match xs {[] {0} [x,..r] {x+total(r)}}; total([1,2,3])",
        "match #{\"a\": 1} {#{b} {b+1} #{a} {a+1}}",
        // Earlier arms have already dealt with these values.
        "let f=|x| match x {nil {0} n {n+1}}; [f(nil),f(2)]",
        "let f=|x| match x {nil {0} _ {x+1}}; [f(nil),f(2)]",
        "let f=|x| match x {Integer(n) {n+1} s {size(s)}}; [f(1),f(\"ab\")]",
        "let f=|x| match x {List(xs) {size(xs)} n {n+1}}; [f([1]),f(2)]",
        "match 5 {0..3 {1} 5 {2} _ {1+nil}}",
        "match \"a\" {\"b\" {1+nil} \"a\" {1}}",
        "1+match 2 {Integer(n) {n}}",
        "1+match true {true {1} false {nil}}",
        "match [1] {xs if false {xs+1}}",
    ] {
        assert_eq!(codes(src), Vec::<&str>::new(), "{src}")
    }
    // Arms that can run are still checked.
    for src in [
        r#"let f=|i| match i {["add",a,b] {a+b} _ {0}}; f(["add",1,nil])"#,
        "match [1,\"a\"] {[a,b] {a+b}}",
        "let f=|x| match x {nil if false {0} n {n+1}}; f(nil)",
        "let f=|x| match x {[] {0} n {n+1}}; f([2])",
        "match 2 {Integer(n) if n>5 {1} n {n+nil}}",
        "1+match 2 {3 {1}}",
    ] {
        assert_eq!(codes(src), ["Type"], "{src}")
    }
    // if let binds missing positions to nil, unlike match.
    assert_eq!(codes("if let [a,b]=[1] {a+b}"), ["Type"]);
}

#[test]
fn partials_and_holes() {
    for src in [
        "chunk(0)",
        "join(3)",
        "map(+, [1,2])",
        "flat_map(chunk(3))",
        "map(|| 42, [])",
        "join(_, [1,2])(\"/\")",
        "let f=_ * _; f(1)(2)",
        "let f=|a,..more| a; f(1,2,3)",
        "let f= _ |> map(_ + 1) |> sum; f([2])",
        "let f=|x| x; f(..[1])",
        "let f=|x|x; f(2)",
        "fold(0) |acc,x| acc+x",
    ] {
        assert_eq!(codes(src), Vec::<&str>::new(), "{src}")
    }
    for (src, code) in [
        ("chunk(0)([])", "Domain"),
        ("chunk(0, #{})", "Type"),
        ("join(3)([])", "Type"),
        ("let f = _ * _; f(1,2,3)", "Arity"),
        ("2(1)", "Type"),
        ("let f = |x| x; f(..[1,2])", "Arity"),
        ("join(_, [1])(1,2)", "Arity"),
        ("let f = + >> abs; f(1,2,3)", "Arity"),
        ("map(|| 42, [1])", "Arity"),
    ] {
        assert_eq!(codes(src), [code], "{src}")
    }
}

#[test]
fn sequences_and_demand() {
    for src in [
        "join(\"/\",\"ab\")",
        "chunk(2,{1,2})",
        "1.. |> chunk(2) |> take(2)",
        "seq([1,false]) |> map(|Integer(x)|x) |> first",
        "seq([1,false]) |> map(|Integer(x)|x) |> take(0)",
        "zip(1..,[1,2]) |> list",
        "[10,5,7,3] |> chunk(2) |> map(|[start,len]| start+len)",
    ] {
        assert!(codes(src).is_empty(), "{src}")
    }
    assert_eq!(codes("sum(1..)"), ["Unbounded"]);
    assert_eq!(
        codes("seq([1,false]) |> map(|Integer(x)|x) |> second"),
        ["Type"]
    );
    let r = check(
        "[10,5,7] |> chunk(2) |> map(|[start,len]| start + len)",
        true,
    );
    assert_eq!(r.diagnostics.len(), 1);
    assert!(r.diagnostics[0].message.contains("Nil"));
}

#[test]
fn pipeline_types_and_unicode_locations() {
    let r = check("\"Time: 7 15\" |> ints |> join(\"\") |> int", true);
    let messages: Vec<_> = r.types.iter().map(|t| t.message.as_str()).collect();
    assert_eq!(
        messages,
        ["ints  List<Integer>", "join  String", "int  Nil | Integer"]
    );
    let e = check("\u{feff}1\r\n\"🎄\"; missing", false)
        .diagnostics
        .remove(0);
    assert_eq!((e.line, e.column), (2, 6));
}

#[test]
fn recursive_memoization_and_guarded_shifts() {
    for src in [
        "let fib=memoize |n| if n<2 {n} else {fib(n-1)+fib(n-2)}; fib(8)",
        "let shift=|m,d| if d<0 {bit_shift_right(m,-d)} else {bit_shift_left(m,d)}; [shift(1,-2),shift(1,2)]",
        "let boom=|x|1/0; seq([1]) |> map(boom) |> take(0)",
        "if let Integer(n)=false { missing }",
    ]{assert!(codes(src).is_empty(),"{src}")}
    assert_eq!(
        codes("let boom=|x|1/0; seq([1]) |> map(boom) |> first"),
        ["ZeroDivision"]
    );
    assert_eq!(codes("bit_shift_left(1,-2)"), ["Domain"]);
    assert_eq!(codes("let memoize=id; let f=memoize |x| f(x)"), ["Name"]);
}

#[test]
fn previews_are_non_executing_and_do_not_commit_diagnostics() {
    let src = r#"let double=|Integer(x)| x*2
let parse=lines >> map(ints >> join("") >> int)
let invalid=chunk(0)
let emit=|msg|puts(msg)
let effect=|| read("file")
let forever=|| forever()
"#;
    let r = check(src, true);
    assert!(r.diagnostics.is_empty());
    assert_eq!(r.diagnostics, check(src, false).diagnostics);
    assert!(r
        .types
        .iter()
        .any(|f| f.message == "double  Function (1 open) → Integer"));
    assert!(r
        .types
        .iter()
        .any(|f| f.message == "parse  Function (1 open) → List<Nil | Integer>"));
    assert!(r
        .types
        .iter()
        .any(|f| f.message == "invalid  Function (1 open)"));
}

#[test]
fn collection_constraints() {
    for (src, code) in [
        ("#{#{}:1/0}", "Hash"),
        ("size({[#{1:2}]})", "Hash"),
        ("[1,2][_]", "Type"),
        ("sum([1,false])", "Type"),
        ("reduce(+, [])", "Empty"),
        ("assoc(-2,0,[1])", "Domain"),
        ("update(#{},id,#{})", "Hash"),
        ("vec_add([true],[1,2])", "Domain"),
        ("require(true,\"Unsupported\")", "Domain"),
        ("require(false,\"Pattern\")", "Pattern"),
        ("let #{x: Integer(x)} = #{}", "Type"),
        (
            "let f=|#{point: [Integer(x)]}|x; f(#{\"point\":[false]})",
            "Type",
        ),
    ] {
        assert_eq!(codes(src), [code], "{src}")
    }
    assert!(codes("let #{x: Integer(x)} = #{\"x\":3}; x+1").is_empty());
    assert!(codes("let [Integer(x)] = into([], [1])").is_empty());
}

#[test]
fn forward_uses_require_initialization() {
    for src in [
        "let f=|| g(); f(); let g=|| 1",
        "let f=|| g; f(); let g=|| 1",
        "let f=|| {g=|| 0}; f(); let mut g=|| 1",
        "let f=if true {|| g()}; let g=|| 3; f()",
    ] {
        assert_eq!(codes(src), ["Name"], "{src}")
    }
    assert!(codes("let f=|| g(); let g=|| 1; f()").is_empty());
}

fn project(entry: &str, lib: &str) -> serde_json::Value {
    let input = serde_json::json!({
        "entry": "main.santa",
        "files": {
            "main.santa": entry,
            "sub/wrapper.santa": "import \".././lib.santa\"",
            "lib.santa": lib
        }
    });
    tinsel_check::check_files(input.to_string().as_bytes(), true).unwrap()
}

#[test]
fn imported_dictionary() {
    let lib = r#"let double = |Integer(x)| x * 2; #{double, "nil_value": nil}"#;
    let result = project(
        r#"let #{double: f, nil_value} = import "./sub/wrapper.santa"; let answer = f(21)"#,
        lib,
    );
    assert_eq!(result["diagnostics"], serde_json::json!([]));
    assert!(result["types"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["message"] == "answer  Integer"));
    for source in [
        r#"let #{missing} = import "./lib.santa""#,
        r#"let m = import "./lib.santa"; let #{missing: renamed} = m"#,
        r#"import "./lib.santa"["missing"]"#,
    ] {
        let report = project(source, lib);
        assert_eq!(report["diagnostics"], serde_json::json!([]), "{report}");
    }
    let fallback = project(
        r#"let #{missing, nil_value} = import "./lib.santa"; let age = missing ?? nil_value ?? 42"#,
        lib,
    );
    assert_eq!(fallback["diagnostics"], serde_json::json!([]));
    assert!(fallback["types"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["message"] == "missing  Nil"));
    let misuse = project(r#"let #{missing} = import "./lib.santa"; missing + 1"#, lib);
    assert_eq!(misuse["diagnostics"][0]["code"], "Type");
    let result = project(
        r#"let #{double} = import "./lib.santa"; double(false)"#,
        lib,
    );
    assert_eq!(result["diagnostics"][0]["code"], "Type");
    assert!(result["diagnostics"][0]["message"]
        .as_str()
        .unwrap()
        .starts_with("lib.santa:1:"));
    assert!(codes("let #{absent} = #{}").is_empty());
}

#[test]
fn module_resolution_and_isolation() {
    assert_eq!(codes(r#"import "./lib.santa""#), ["Import"]);
    for source in ["let import = 1", "import x", r#"import("./lib.santa")"#] {
        assert_eq!(codes(source), ["Syntax"]);
    }
    for (lib, code) in [
        (r#"import "./sub/wrapper.santa""#, "Import"),
        (r#"import "../lib.santa""#, "Import"),
        ("if true { part_one: 1 }", "Section"),
        ("let =", "Syntax"),
    ] {
        let report = project(r#"false && import "./lib.santa""#, lib);
        assert_eq!(report["diagnostics"][0]["code"], code, "{report}");
    }
    for lib in ["secret", "puts(42)", r#"read("file")"#] {
        let report = project(r#"let secret = 42; import "./lib.santa""#, lib);
        assert_eq!(report["diagnostics"][0]["code"], "Name");
    }
}
