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
        "part_one: input + 1; test: { input: 2; part_one: 3 }",
    ] {
        assert!(codes(src).is_empty(), "{src}")
    }
}

#[test]
fn section_locations_and_order() {
    let at = |src: &str| {
        let found = check(src, false).diagnostics;
        (found[0].code, found[0].line, found[0].column)
    };
    assert_eq!(
        at("part_one: 1\n@slow test: { input: 2 }"),
        ("Section", 2, 7)
    );
    assert_eq!(at("if true { @slow test: {} }"), ("Section", 1, 17));
    // A mark matters only on a section that can go there.
    for (src, message) in [
        ("@slow other: 1", "`other` cannot go here."),
        (
            "@slow input: 1",
            "Only `test` can be marked, and only as `@slow`.",
        ),
    ] {
        assert_eq!(check(src, false).diagnostics[0].message, message)
    }
    // The entry's own sections are validated before its imports (§3.3).
    let src = "import \"./absent.santa\"\npart_one: 1\npart_one: 2";
    assert_eq!(at(src), ("Section", 3, 1));
}

#[test]
fn binding_failures() {
    assert_eq!(codes("let Integer(i) = false"), ["Type"]);
    assert_eq!(codes("let [a,b] = 2"), ["Pattern"]);
    assert_eq!(codes("let f = |Integer(x)| x; f(false)"), ["Type"]);
    // Nothing inside a pattern is tested once it has failed.
    assert_eq!(codes("let String([a]) = 5; a"), ["Type"]);
    assert_eq!(codes(r#"let [[a]] = "ab"; a"#), ["Pattern"]);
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
    // A rest keeps the kind and the known items of a List.
    assert!(codes("match [1,2,\"a\"] {[a,..r,z] {r[0]+1}}").is_empty());
    assert_eq!(codes("match [1,\"a\"] {[a,..r] {r[0]-1}}"), ["Type"]);
    assert_eq!(codes("let [a,..r]=[1]; r+1"), ["Type"]);
    // if let binds missing positions to nil, unlike match.
    assert_eq!(codes("if let [a,b]=[1] {a+b}"), ["Type"]);
}

#[test]
fn conditions_narrow_what_they_test() {
    // CHECKING.md's own example, guarded in every way the language offers.
    for src in [
        "[10, 5, 7] |> chunk(2) |> map(|[a, b]| if b == nil { a } else { a + b })",
        "[10, 5, 7] |> chunk(2) |> map(|[a, b]| if b != nil { a + b } else { a })",
        "[10, 5, 7] |> chunk(2) |> map(|[a, b]| match b { nil { a } n { a + n } })",
        "[10, 5, 7] |> chunk(2) |> map(|[a, b]| match a { _ if b == nil { a } _ { a + b } })",
        "[10, 5, 7] |> chunk(2) |> map(|[a, b]| { if b == nil { return a }; a + b })",
        "[10, 5, 7] |> chunk(2) |> map(|[a, b]| { b ?? { return a; }; a + b })",
        "[10, 5, 7] |> chunk(2) |> map(|[a, b]| { b != nil || { return a; }; a + b })",
        "[10, 5, 7] |> chunk(2) |> map(|[a, b]| if let x = b { a + x } else { a })",
        "[10, 5, 7] |> chunk(2) |> map(|[a, b]| if !(b == nil) { a + b } else { a })",
        "[10, 5, 7] |> chunk(2) |> map(|[a, b]| a + (b ?? 0))",
    ] {
        assert_eq!(codes(src), Vec::<&str>::new(), "{src}")
    }
    // Shapes and tags select a side, and an early exit leaves only the other.
    for src in [
        r#"let #{a, b} = #{"a": 1}; if b == nil { a } else { a + b }"#,
        "let [a, b] = [1]; if b != nil && b > 2 { a } else { 0 }",
        "let [a, b] = [1]; if b == nil || b > 2 { a } else { 0 }",
        r#"let f = |x| if number?(x) { x + 1 } else { size(x) }; [f(3), f("ab")]"#,
        r#"let f = |x| if x |> number? { x + 1 } else { size(x) }; [f(3), f("ab")]"#,
        r#"let f = |x| if let Integer(n) = x { n } else { size(x) }; [f(3), f("ab")]"#,
        "let f = |x| { if x == nil { return 0 }; x + 1 }; [f(nil), f(2)]",
        "let xs = [1]; if size(xs) > 1 { xs[1] + 1 } else { 0 }",
        r#"let p = #{"x": 1}; if includes?(p, "y") { p["y"] + 1 } else { 0 }"#,
        r#"let f = |x| if collection?(x) { size(x) } else { x + 1 }; [f(3), f("ab")]"#,
        r#"let f = |x| if !iterable?(x) { x + 1 } else { size(x) }; [f(3), f("ab")]"#,
        r#"let f = |x| match x { n if number?(n) { n + 1 } s { size(s) } }; [f(3), f("ab")]"#,
        "let f = |xs| match xs { [] { 0 } [x, ..r] { x } n { n + 1 } }; list(f([2]) .. 4)",
        "let f = |x| if x { 10 / x } else { 0 }; [f(0), f(2)]",
        "let f = |x| if x == true { 1 } else { x + 1 }; [f(true), f(2)]",
        "true && (let y = 5); y + 1",
    ] {
        assert_eq!(codes(src), Vec::<&str>::new(), "{src}")
    }
    // The side that runs is still checked, with what the condition says.
    for src in [
        "let f = |x| if x == nil { x + 1 } else { 0 }; f(nil)",
        "let [a, b] = [1]; if b == nil { a + b } else { 0 }",
        "let [a, b] = [1]; if b == nil || a { a + b } else { 0 }",
        "let f = |x| { if x == nil { return 1 }; x + nil }; f(2)",
        r#"let f = |x| if let String(_) = x { x - 1 } else { x }; f("a")"#,
        "let f = |x| if number?(x) { x } else { x + 1 }; f([])",
        "let f = |x| match x { n if n == nil { n + 1 } _ { 0 } }; f(nil)",
        "let f = |x, y| { x || { return 0; }; x + y }; f(1, nil)",
        "let f = |x| match x { [] { 0 } [-1] { 1 } [y] { y + 1 } }; f([nil])",
    ] {
        assert_eq!(codes(src), ["Type"], "{src}")
    }
    assert_eq!(
        codes("let f = |x| if x { 1 } else { 10 / x }; f(0)"),
        ["ZeroDivision"]
    );
}

#[test]
fn facts_do_not_outlive_their_condition() {
    // Each of these would be wrong if a fact leaked out of its branch, or if
    // only one of the operands that can end a chain were considered.
    for src in [
        "let f = |x| { if x == nil { 0 }; x ?? 1 }; f(2) + 1",
        "let f = |x, y| if x == nil && y == nil { 0 } else { (x ?? 0) + (y ?? 0) }; [f(nil, 1), f(1, nil)]",
        "let f = |x, y| if x == nil || y == nil { 0 } else { x + y }; [f(nil, 1), f(1, 2)]",
        "let f = |x| { let g = || { return 1 }; g(); x + 1 }; f(1)",
        "let mut x = nil; let set = || { x = 1 }; if x == nil { set(); x + 1 } else { 0 }",
        "let f = |x| match x { [y] if y == nil { 0 } [y] { y + 1 } }; [f([nil]), f([1])]",
        "let f = |x| if x { x + 1 } else { size(x) }; [f(1.5), f([])]",
        "let f = |x| if x != 1 && false { 0 } else { if x == 2 { 0 } else { x[0] } }; f(2)",
        "let f = |x| [{ if x != nil { return x }; x }, x[0]]; f(0)",
        "let f = |x| if x == nil || !number?(x) { match x { [y] { y + 1 } _ { 0 } } }; f([])",
    ] {
        assert_eq!(codes(src), Vec::<&str>::new(), "{src}")
    }
}

/// Every engine runs these programs without an error.
#[test]
fn a_declaration_that_may_not_run_keeps_both_values() {
    for src in [
        // An operand that is skipped changes nothing.
        r#"let x = 5; int("1") || (let x = nil); x + 1"#,
        r#"let x = 5; int("1") ?? (let x = nil); x + 1"#,
        r#"let mut n = 0; let c = int("1"); c || (let n = 5); n = 2; n"#,
        r#"let xs = [5]; let c = int("1"); c == 1 || (let xs = 3) == 3; xs[0] + size(xs)"#,
        r#"let c = int("0"); c == 1 && (let size = 5) == 5; size([1, 2])"#,
        // A condition can be about a variable it replaces before or after.
        r#"let x = nil; let r = if x == nil && (let x = 5) == int("5") { 1 } else { nil }; r + 1"#,
        r#"let x = nil; let r = if (let x = int("5")) == 5 && x != nil { 1 } else { nil }; r + 1"#,
        r#"let k = 5; match int("3") { _ if (let k = nil) != nil || k != nil { 1 } _ { k + 1 } }"#,
        // Subjects, initializers and further conditions are in this scope.
        r#"let c = int("1"); c == 1 && (match (let y = 5) { _ { 1 } }); y"#,
        "if let a = (let b = 5) { a }; b",
        "if false { 1 } else if (let y = 5) == 5 { 2 }; y",
        // Another declaration of a name does not undo a reservation.
        "let f = || g(); size([let g = 5]); let g = || 7; f()",
        "1 `max` (let max = 5)",
        "let f = |x| match x { 5 if ({ return 1 }) { 2 } 6 { 3 } }; f(7) ?? 4",
    ] {
        assert!(codes(src).is_empty(), "{src}")
    }
    for (src, code) in [
        ("let x = 5; size([let x = nil]); x + 1", "Type"),
        ("if let a = (let b = nil) { a }; b + 1", "Type"),
        ("if let a = 5 { a }; a", "Name"),
        ("match 5 { x if (let y = 3) == 4 { 1 } _ { y } }", "Name"),
    ] {
        assert_eq!(codes(src), [code], "{src}")
    }
}

#[test]
fn library_results_keep_only_true_evidence() {
    for src in [
        "chunk(abs(-2), [1, 2, 3])",
        r#""ab" * abs(-2)"#,
        "if abs(-1) == 1 { 5 } else { nil + 1 }",
        // A list holds a dictionary's entries, not its values.
        r##"let sizes = #{"a": [1], "b": [1, 2]} |> map(size) |> list; let [name, n] = first(sizes); n + 1"##,
        r#"let best = "a: xx" |> lines |> map(split(": ")) |> dict |> map(size) |> list |> first; best[0]"#,
        // Assignment can replace a mutable function before it is called.
        "let g = || f(1, 2); let mut f = |x| x; f = |a, b| a + b; g()",
        "let g = || f + 1; let mut f = |x| x; f = 3; g()",
    ] {
        assert_eq!(codes(src), Vec::<&str>::new(), "{src}")
    }
    let r = check(r##"#{"a": [1]} |> map(size) |> list"##, true);
    assert_eq!(r.types[1].message, "list  List<List>");
    // Nothing may match, and a group that took no part is nil.
    let r = check(r#""day 25" |> regex_match("[0-9]+") |> first"#, true);
    assert_eq!(r.types[1].message, "first  Nil | String");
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
    // What is left of a sequence does not begin with what was taken.
    for src in [
        r#"let [name, ..nums] = ["elf", 3, 4] |> seq; sum(nums)"#,
        "let [_, ..r] = seq([0, 1]); 10 / first(r)",
        "let [_, ..r] = seq([0, 1]) |> map(_ + 0); 10 / first(r)",
        r#"match seq(["x", 2, 3]) { [a, ..r] { sum(r) } }"#,
        "let [_, ..r] = chunk(2, seq([1, 2, 3])); r |> map(|[a, b]| if b == nil { a } else { a / 0 }) |> list",
    ] {
        assert!(codes(src).is_empty(), "{src}")
    }
    assert_eq!(
        codes("let [_, ..r] = seq([1, 0]); 10 / first(r)"),
        ["ZeroDivision"]
    );
    for src in [
        "join(\"/\",\"ab\")",
        "chunk(2,#[1,2])",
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
    assert_eq!(
        r.diagnostics[0].message,
        "Cannot use `+` on an Integer and nil. `len` is missing from a group of 1 item."
    );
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
    assert!(codes("let f = memoize(_ ?? f(1)); f(nil)").is_empty());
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
        ("size(#[[#{1:2}]])", "Hash"),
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
    for src in [
        "let f=|| g(); let g=|| 1; f()",
        // The nearest later declaration counts, but only for a lambda.
        "let h=|| {let f=|| g(); let g=|| 2; f()}; h(); let g=|| 3",
        "let h=|| {let r=g(); let g=|| 2; r}; let g=|| 3; h()",
    ] {
        assert!(codes(src).is_empty(), "{src}")
    }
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
    let read = |_: &std::path::Path| Ok(b"1\n\"\xff".to_vec());
    let entry = std::path::Path::new("/main.santa");
    let report = tinsel_check::check_with(r#"import "./lib.santa""#, Some(entry), &read, false);
    assert_eq!(
        report.diagnostics[0].message,
        "/lib.santa:2:2: The program is not valid UTF-8."
    );
    for lib in ["secret", "puts(42)", r#"read("file")"#] {
        let report = project(r#"let secret = 42; import "./lib.santa""#, lib);
        assert_eq!(report["diagnostics"][0]["code"], "Name");
    }
}

/// Seconds of work by this thread, which a busy machine does not stretch.
/// Linux counts them, and counts up to the present when the thread sleeps.
/// Elsewhere the time of day has to do.
fn clock() -> f64 {
    std::thread::sleep(std::time::Duration::from_millis(1));
    let count = std::fs::read_to_string("/proc/thread-self/schedstat");
    let spent = count.ok().and_then(|s| s.split(' ').next()?.parse().ok());
    spent.map_or_else(
        || {
            let now = std::time::SystemTime::now();
            now.duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs_f64()
        },
        |nanoseconds: f64| nanoseconds / 1e9,
    )
}
/// The best of a few runs.
fn cost(mut run: impl FnMut()) -> f64 {
    let time = || {
        let start = clock();
        run();
        clock() - start
    };
    std::iter::repeat_with(time)
        .take(3)
        .fold(f64::MAX, f64::min)
}

#[test]
fn closures_share_their_environment() {
    let source = |n: usize| -> String {
        let functions = (0..n).map(|i| format!("let f{i} = |x| x + {i}\n"));
        functions.collect()
    };
    let checked = |n| {
        let src = source(n);
        cost(|| assert!(codes(&src).is_empty()))
    };
    // Copying every visible name into each closure took some 60 times as long
    // and over a gigabyte for the larger program.
    let (small, large) = (checked(500), checked(4000));
    assert!(large < 24. * small + 0.05, "{small} then {large}");
    // Each one refers to those before it, which must not cost stack to release.
    // A browser has little.
    let src = source(20_000);
    let small_stack = std::thread::Builder::new().stack_size(512 << 10);
    let worker = small_stack.spawn(move || codes(&src));
    assert!(worker.unwrap().join().unwrap().is_empty());
}

#[test]
fn work_per_finding_and_call_is_limited() {
    let checked = |n: usize| {
        let lines = (0..n).map(|i| format!("let w{i} = qwert{i}x\n"));
        let src: String = lines.collect();
        cost(|| assert_eq!(codes(&src).len(), n))
    };
    let (small, large) = (checked(200), checked(3000));
    assert!(large < 40. * small + 0.05, "{small} then {large}");
    let mut src = "let a = 0\n".to_owned();
    let mut call = "abs".to_owned();
    for _ in 0..8 {
        src += &format!("let a = [{}]\n", ["a"; 64].join(", "));
        call = format!("map({call})")
    }
    assert!(codes(&format!("{src}{call}(a)")).is_empty());
    let nested: String = (0..5000).map(|_| "let a = [a]\n").collect();
    let types = check(&format!("let a = 1\n{nested}"), true).types;
    assert!(types.iter().all(|t| t.message.len() < 100));
}

#[test]
fn imports_in_functions_are_analyzed_once() {
    let checked = |depth: usize| {
        let mut files = serde_json::Map::new();
        for i in 0..depth {
            let next = format!("import \"./m{}.santa\"", i + 1);
            let text = format!("let a = || {next}\nlet b = || {next}\n[a, b]");
            files.insert(format!("m{i}.santa"), text.into());
        }
        files.insert(format!("m{depth}.santa"), "missing".into());
        let input = serde_json::json!({"entry": "m0.santa", "files": files}).to_string();
        cost(|| {
            let report = tinsel_check::check_files(input.as_bytes(), true).unwrap();
            // The finding survives although only the first path computes it.
            assert_eq!(report["diagnostics"][0]["code"], "Name", "{report}");
        })
    };
    let (small, large) = (checked(9), checked(18));
    assert!(large < 40. * small + 0.1, "{small} then {large}");
}
