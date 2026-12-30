use tinsel_fmt::{format, format_bytes};

fn golden(before: &str, expected: &str) {
    let actual = format(before).unwrap_or_else(|e| panic!("{before:?}: {e}"));
    assert_eq!(actual, expected, "input {before:?}");
    assert_eq!(format(&actual).unwrap(), actual);
}

#[test]
fn documented_examples_are_canonical() {
    for doc in [
        include_str!("../../../../../language/writing.md"),
        include_str!("../../../../../language/formatting.md"),
    ] {
        let mut count = 0;
        for block in doc.split("```santa\n").skip(1) {
            let source = block.split_once("```").unwrap().0;
            golden(source, source);
            count += 1;
        }
        assert!(count > 0);
    }
}

#[test]
fn reference_library_is_canonical() {
    let source = include_str!("../../../../../stdlib/standard.santa");
    golden(source, source);
}
#[test]
fn bytes_and_locations() {
    golden("", "\n");
    golden("\u{feff} \t \r\n\r\n", "\n");
    golden("  42\r\n\r\n", "42\n");
    golden(
        "let x=\"  \r\n\t\\n\r   \n  \"\r\n",
        "let x = \"  \r\n\t\\n\r   \n  \"\n",
    );
    golden("let x=1_000.0_5; x??0", "let x = 1_000.0_5\nx ?? 0\n");
    let err = format_bytes(b"\xef\xbb\xbf1\r\n\"\xc3\xa9\" \xff").unwrap_err();
    assert_eq!((err.line, err.column), (2, 5));
    let err = format("\"🎁\"\rlet n = #").unwrap_err();
    assert_eq!((err.line, err.column), (2, 9));
}
#[test]
fn width_in_scalars() {
    for n in [87, 88, 89] {
        let word = "雪".repeat(n - 4);
        let input = format!("[\"{word}\"]");
        let expected = if n <= 88 {
            format!("{input}\n")
        } else {
            format!("[\n  \"{word}\",\n]\n")
        };
        golden(&input, &expected);
    }
    let long = "a".repeat(100);
    golden(&long, &format!("{long}\n"));
}
#[test]
fn separators_and_groups() {
    golden(
        "let x=10;let y=20;(x+y);",
        "let x = 10\nlet y = 20\n(x + y)\n",
    );
    golden("let a={1;}", "let a = { 1 }\n");
    golden("let a={1\n-2}", "let a = {\n  1\n  -2\n}\n");
    golden("let a={1-\n2}", "let a = { 1 - 2 }\n");
    golden("let a=#[1\n-2]", "let a = #[1 - 2]\n");
    golden("let a={;};let b=#[ ]", "let a = {}\nlet b = #[]\n");
    golden("let x=1\n\n\nlet y=2", "let x = 1\n\nlet y = 2\n");
    golden("(true||false)&&false", "(true || false) && false\n");
    golden("x;[y];(f);-1", "x\n[y]\n(f)\n-1\n");
}
#[test]
fn spacing_and_ranges() {
    golden("a`f`b+ -x*y", "a `f` b + -x * y\n");
    golden(
        "let mut x=1;x=x+1;!even?(x)",
        "let mut x = 1\nx = x + 1\n!even?(x)\n",
    );
    golden("let b=1..;2", "let b = 1..\n2\n");
    golden("xs [ (i+1) ..= k ] [ -1 ]", "xs[(i + 1)..=k][-1]\n");
    golden(
        "[-(_ ,1), (-)(a,b), -(x), sort(>), f(_,_), ..xs]",
        "[-(_, 1), (-)(a, b), -(x), sort(>), f(_, _), ..xs]\n",
    );
    golden("flag? ??false", "flag? ?? false\n");
}
#[test]
fn trailing_commas_and_calls() {
    golden("let xs=[1,2,3,]", "let xs = [\n  1,\n  2,\n  3,\n]\n");
    golden("f(x,)", "f(\n  x,\n)\n");
    golden(
        "map(f,[1,2,])",
        "map(\n  f,\n  [\n    1,\n    2,\n  ],\n)\n",
    );
    golden("let d=#{a,b:[1,2],}", "let d = #{\n  a,\n  b: [1, 2],\n}\n");
    golden("#[..xs]", "#[..xs]\n");
    golden("#[1,2,]", "#[\n  1,\n  2,\n]\n");
    golden("f(  )(a,b)", "f()(a, b)\n");
    golden("let f=|x,y,|x+y", "let f = |\n  x,\n  y,\n| x + y\n");
}
#[test]
fn pipes_and_callbacks() {
    golden("let y=x|>f|>g", "let y = x |> f |> g\n");
    golden("xs\n |>map(abs)\n |>sum", "xs |> map(abs) |> sum\n");
    golden("xs|>map(_+1)|>sum", "xs |> map(_ + 1) |> sum\n");
    golden("a|>b|>c|>d", "a\n  |> b\n  |> c\n  |> d\n");
    golden("xs|>map(|x|x)|>sum", "xs\n  |> map(|x| x)\n  |> sum\n");
    golden("xs|>map |x|x|>sum", "xs\n  |> map |x| x\n  |> sum\n");
    golden("xs|>map(|x|x)", "xs |> map(|x| x)\n");
    golden("xs|>f\n//step\n|>g", "xs\n  |> f\n  // step\n  |> g\n");
    golden("xs|>map(f,)|>sum", "xs\n  |> map(\n    f,\n  )\n  |> sum\n");
    let name = "x".repeat(70);
    golden(
        &format!("let a={name}|>f|>g"),
        &format!("let a = {name} |> f |> g\n"),
    );
    golden(
        &format!("let ab={name}|>f|>g"),
        &format!("let ab =\n  {name}\n    |> f\n    |> g\n"),
    );
    golden("xs\n |> map(f)", "xs |> map(f)\n");
    golden(
        "let f=lines>>map(int)>>sum",
        "let f = lines >> map(int) >> sum\n",
    );
    golden(
        "map(|x|{let y=x+1;y})",
        "map(\n  |x| {\n    let y = x + 1\n    y\n  },\n)\n",
    );
    golden(
        "xs|>map |x|{let y=x+1;y}|>sum",
        "xs\n  |> map |x| {\n    let y = x + 1\n    y\n  }\n  |> sum\n",
    );
    golden("let f=|x| |y| x+y", "let f = |x| |y| x + y\n");
    golden("let f=||0;f | | 3", "let f = || 0\nf | | 3\n");
}
#[test]
fn branches_and_patterns() {
    golden("if x{1}else{2}", "if x { 1 } else { 2 }\n");
    golden(
        "if x{1}else if y{2}else{3}",
        "if x {\n  1\n} else if y {\n  2\n} else {\n  3\n}\n",
    );
    golden(
        "match x{Integer(n)if n>0{n},-2..=0{0},_{-1},}",
        "match x {\n  Integer(n) if n > 0 { n }\n  -2..=0 { 0 }\n  _ { -1 }\n}\n",
    );
    golden(
        "let #{k:[x,..xs],..rest,}=v",
        "let #{\n  k: [x, ..xs],\n  ..rest,\n} = v\n",
    );
    golden(
        "if let [x,t]=uncons(xs){x}else{nil}",
        "if let [x, t] = uncons(xs) { x } else { nil }\n",
    );
}
#[test]
fn sections() {
    golden(
        "input:1;part_one:input|>f|>g;@slow test:{input:1;part_one:2}",
        "input: 1\n\npart_one: input |> f |> g\n\n@slow\ntest: {\n  input: 1\n  part_one: 2\n}\n",
    );
    golden("part_one:{42}", "part_one: { 42 }\n");
}
#[test]
fn comment_attachment() {
    golden("1//hello", "1  // hello\n");
    golden("//  grid\n//    +--+\n//", "//  grid\n//    +--+\n//\n");
    golden("[a// item\n,b]", "[\n  a,  // item\n  b,\n]\n");
    golden("[\n//inside\n]", "[\n  // inside\n]\n");
    golden("x\n//step\n|>f", "x\n  // step\n  |> f\n");
    golden("let x=\"//no\"//yes", "let x = \"//no\"  // yes\n");
}
#[test]
fn invalid_input_including_unreachable_syntax() {
    for bad in [
        "a b",
        "let x = ;",
        "1__0",
        "1.0a",
        "_bad",
        "\"\\q\"",
        "[1 2]",
        "[1,.._]",
        "x(..(_))",
        "let [a, a]=xs",
        "let f=|x,[x]|x",
        "let f=|..x,y|x",
        "let #{x:a,\"x\":b}=d",
        "if false { let Unknown(x)=1 }",
        "match x { [..a,..b] {0} }",
        "if let mut x=1 {x}",
        "{1\n-2,3}",
        "{1, 2}",
        "{..xs}",
        "# [1]",
        "#[1}",
        "let #[a] = xs",
        "1 +",
        "a??",
    ] {
        assert!(format(bad).is_err(), "accepted {bad:?}");
    }
}

#[test]
fn numeric_literals_are_checked_without_execution() {
    let huge = "9".repeat(400);
    golden(&huge, &format!("{huge}\n"));
    assert!(format(&format!("{huge}.0")).is_err());
    golden("1/0", "1 / 0\n");
}

#[test]
fn a_minus_before_a_group_stays_a_negation() {
    // The comma between lambda parameters does not make an argument list, so
    // breaking the group must not add a trailing comma.
    golden(
        "-(xs |> fold(0) |acc, x| {\nlet y = acc + x\ny\n})",
        "-(\n  xs\n    |> fold(0) |acc, x| {\n      let y = acc + x\n      y\n    }\n)\n",
    );
    golden(
        "-([1,2]|>reduce|a,b|a+b)",
        "-([1, 2] |> reduce |a, b| a + b)\n",
    );
    // These are calls to the subtraction operator.
    golden("-(|a,b|a,1)", "-(|a, b| a, 1)\n");
    golden("-(..xs)", "-(..xs)\n");
}

#[test]
fn comments_after_assignment() {
    golden("let a= //why\n42", "let a =  // why\n  42\n");
}

#[test]
fn import_is_a_primary_expression() {
    golden(
        r#"let #{double,score:total}=import"./lib.santa";import "./fn.santa"(2)"#,
        "let #{double, score: total} = import \"./lib.santa\"\nimport \"./fn.santa\"(2)\n",
    );
    assert!(format("import variable").is_err());
    assert!(format("let import = 42").is_err());
}

#[test]
fn blank_lines_only_where_a_layout_can_keep_them() {
    // An operator decides where its blank line goes.
    golden(
        "let ok = (\n  a\n\n  && b\n)",
        "let ok = (\n  a &&\n\n    b\n)\n",
    );
    golden(
        "let f = xs |>\n\n  map(g)",
        "let f =\n  xs\n\n    |> map(g)\n",
    );
    golden("x * [\n\n]", "x * []\n");
    golden("[] ?? f(\n\n)", "[] ?? f()\n");
    // It belongs to the next item on either side of a separator, and is
    // dropped next to the delimiters.
    golden("[\n\n1\n\n,2\n\n]", "[\n  1,\n\n  2,\n]\n");
    golden("[\n\n1,2]", "[1, 2]\n");
    golden(
        "match x{1{2}\n\n,3{4}}",
        "match x {\n  1 { 2 }\n\n  3 { 4 }\n}\n",
    );
    // A detached comment keeps the blank lines it had.
    golden(
        "[1\n// a\n\n// b\n, 2]",
        "[\n  1,\n  // a\n\n  // b\n  2,\n]\n",
    );
    golden("x\n// a\n\n// b\ny", "x\n// a\n\n// b\ny\n");
}

#[test]
fn comments_on_both_sides_of_a_separator() {
    golden("[1 // a\n, // b\n2]", "[\n  1,  // a\n  // b\n  2,\n]\n");
    golden(
        "match x{1{2}// a\n,// b\n2{3}}",
        "match x {\n  1 { 2 }  // a\n  // b\n  2 { 3 }\n}\n",
    );
    golden(";// a\nx", "// a\nx\n");
}

#[test]
fn tokens_that_would_merge() {
    golden("! ==", "! ==\n");
    golden("[.. ==]", "[.. ==]\n");
    golden("!!=", "!!=\n");
}

#[test]
fn line_breaks_and_grammar_choices() {
    // An open range is an operand of a following ||.
    golden("1..||true", "1.. || true\n");
    golden("1..&&true", "1.. && true\n");
    golden("if 1..||x{2}", "if 1.. || x { 2 }\n");
    // A complete subject ends at a line break outside delimiters.
    for (bad, inside) in [
        ("if a\n&& b {1}", "(if a && b { 1 })\n"),
        (
            "match a\n- 1 {_ {1}}",
            "(\n  match a - 1 {\n    _ { 1 }\n  }\n)\n",
        ),
        ("if let x = a\n+ 1 {x}", "(if let x = a + 1 { x })\n"),
    ] {
        assert!(format(bad).is_err(), "accepted {bad:?}");
        golden(&format!("({bad})"), inside);
    }
    golden("if a\n|> b {1}", "if a |> b { 1 }\n");
    // A guard always sits inside the braces of its match.
    golden(
        "match 1{x if x==1\n&& true{2}}",
        "match 1 {\n  x if x == 1 && true { 2 }\n}\n",
    );
    // An unbraced trailing lambda ends before a pipe.
    assert!(format("map |x| if x |> _ > 1 {1}").is_err());
    golden("map |x| (if x |> f {1})", "map |x| (if x |> f { 1 })\n");
    // A name on its own line is complete, so nothing can follow it.
    for bad in [
        "let mut x = 1\nx\n= 4",
        "part_one\n: 4",
        "{a\n: 4}",
        "let #{_} = #{}",
        "let #{a, ..r, _} = #{}",
    ] {
        assert!(format(bad).is_err(), "accepted {bad:?}");
    }
    golden("let x\n= 4", "let x = 4\n");
    golden("(x\n= 4)", "(x = 4)\n");
    golden("#{a\n: 4}", "#{a: 4}\n");
}

#[test]
fn an_empty_test_is_an_empty_block() {
    golden("test:{\n\n}", "test: {}\n");
    golden("test:{part_one:1}", "test: {\n  part_one: 1\n}\n");
}
