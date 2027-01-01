use super::*;

fn one(input: &str) -> Expr {
    let mut items = parse(input).unwrap();
    assert_eq!(items.len(), 1);
    items.pop().unwrap()
}

#[test]
fn offsets_and_literal_bytes() {
    let source = "\u{feff}// ok\r\n\"雪\r\n\\t\\f\" + 12_3.4_5";
    let expr = one(source);
    assert_eq!(expr.start, source.find('"').unwrap());
    assert_eq!(expr.at, source.find('+').unwrap());
    assert_eq!(expr.end, source.len());
    let Kind::Binary(_, a, b) = expr.kind else {
        panic!()
    };
    assert_eq!(a.kind, Kind::Lit(Literal::Str("雪\r\n\t\u{c}".into())));
    assert_eq!(b.kind, Kind::Lit(Literal::Decimal(123.45)));
}

#[test]
fn lexical_boundaries() {
    for valid in ["foo? ?? false", "1??0", "_??0", "a??b", "1..2"] {
        parse(valid).unwrap();
    }
    for bad in [
        "1__0",
        "3_",
        "2?x",
        "1.2a",
        "1e-2",
        ".9",
        "_0",
        "_?",
        "_x",
        "λ",
        "\"\\0\"",
        "\u{feff}\u{feff}",
    ] {
        assert_eq!(parse(bad).unwrap_err().code, "Syntax", "{bad}");
    }
}

#[test]
fn static_failure_order() {
    let overflow = "9".repeat(400) + ".5";
    assert_eq!(parse(&overflow).unwrap_err().code, "Numeric");
    let bad = overflow + "; let [x, x] = []";
    assert_eq!(parse(&bad).unwrap_err().code, "Syntax");
    assert_eq!(parse(&(bad.clone() + "; $")).unwrap_err().at, bad.len() + 2);
    assert_eq!(parse("let x =").unwrap_err().at, 7);
}

#[test]
fn sets_blocks_and_statement_boundaries() {
    for (source, size) in [
        ("#[]", 0),
        ("#[1\n-2]", 1),
        ("#[x, ..y,\n]", 2),
        ("#[{}]", 1),
    ] {
        assert!(
            matches!(one(source).kind, Kind::Set(xs) if xs.len() == size),
            "{source}"
        );
    }
    for (source, size) in [
        ("{}", 0),
        ("{x}", 1),
        ("{1\n-2}", 2),
        ("{1 +\n2}", 1),
        ("{return 1}", 1),
    ] {
        assert!(
            matches!(one(source).kind, Kind::Block(xs) if xs.len() == size),
            "{source}"
        );
    }
    for (source, at) in [
        ("{1, 2}", 2),
        ("{..x}", 1),
        ("# [1]", 0),
        ("let #[x] = y", 4),
    ] {
        assert_eq!(parse(source).unwrap_err().at, at, "{source}");
    }
    assert_eq!(parse("1..\n2\r-\r\n3").unwrap().len(), 4);
    assert!(parse("[1\n2]").is_err());
    assert!(parse("1;\n |> sum").is_err());
}

#[test]
fn ranges_and_precedence() {
    let Kind::Binary(op, left, right) = one("1.. |> f >> g").kind else {
        panic!()
    };
    assert_eq!(op, "|>");
    assert!(matches!(left.kind, Kind::Range(_, None, false)));
    assert!(matches!(right.kind, Kind::Binary(ref op, ..) if op == ">>"));
    let Kind::Binary(_, a, b) = one("x || y ?? z ?? w").kind else {
        panic!()
    };
    assert!(matches!(a.kind, Kind::Binary(ref op, ..) if op == "||"));
    assert!(matches!(b.kind, Kind::Binary(ref op, ..) if op == "??"));
    let Kind::If(_, test, ..) = one("if 1.. { true }").kind else {
        panic!()
    };
    assert!(matches!(test.kind, Kind::Range(_, None, false)));
}

#[test]
fn a_subject_ends_at_a_line_break() {
    for (source, at) in [
        ("if 1\n== 1 { 2 }", 5),
        ("match f\n(1) { _ { 1 } }", 8),
        ("if let x = 1\n+ 1 { 2 }", 13),
        ("map |x| if x |> _ > 1 { 1 }", 13),
    ] {
        let err = parse(source).unwrap_err();
        assert_eq!((err.code, err.at), ("Syntax", at), "{source}");
    }
    for source in [
        "if 1\n|> id { 2 }",
        "if 1\n{ 2 }",
        "(if 1\n== 1 { 2 })",
        // A guard lies within the braces of its match.
        "match 1 { x if x == 1\n&& true { 2 } }",
        "match 1 { x if x\n== 1\n{ 2 } }",
        "match 1 { x if x ==\n1 { 2 } }",
    ] {
        parse(source).unwrap();
    }
}

#[test]
fn logical_operators_follow_an_open_range() {
    for source in ["1.. || true", "1.. && true"] {
        let Kind::Binary(_, left, _) = one(source).kind else {
            panic!("{source}")
        };
        assert!(matches!(left.kind, Kind::Range(_, None, false)));
    }
}

#[test]
fn minus_and_postfix() {
    for s in ["-()", "-(_, 2)", "(-)(a,b)", "-(x,)"] {
        assert!(matches!(one(s).kind, Kind::Call(..)), "{s}");
    }
    for s in ["-1", "-(x)", "-(x)[0]", "-(f(a,b))"] {
        assert!(matches!(one(s).kind, Kind::Unary(..)), "{s}");
    }
    assert_eq!(one("(-)(a,b)").at, 1);
}

#[test]
fn trailing_lambda_boundary() {
    let Kind::Binary(op, stage, _) = one("fold(0) |x,y| x+y |> f").kind else {
        panic!()
    };
    assert_eq!(op, "|>");
    let Kind::Call(_, args) = stage.kind else {
        panic!()
    };
    assert_eq!(args.len(), 2);
    assert!(matches!(args[1].expr.kind, Kind::Lambda(..)));
    let Kind::Call(callee, args) = one("(f(x)) |x| x >> sum").kind else {
        panic!()
    };
    assert!(matches!(callee.kind, Kind::Call(..)));
    assert_eq!(args.len(), 1);
}

#[test]
fn expansion_regions() {
    let Kind::Lambda(params, body) = one("_ |> filter(_ > 0) |> map(_ * _)").kind else {
        panic!()
    };
    assert_eq!(params.len(), 1);
    let Kind::Binary(_, _, stage) = body.kind else {
        panic!()
    };
    let Kind::Call(_, args) = stage.kind else {
        panic!()
    };
    assert!(matches!(&args[0].expr.kind, Kind::Lambda(ps, _) if ps.len()==2));
    let Kind::Call(_, args) = one("f((_))").kind else {
        panic!()
    };
    assert!(matches!(args[0].expr.kind, Kind::Hole));
    assert!(parse("f(..(_))").is_err());
    assert!(matches!(one("_[0]").kind, Kind::Lambda(..)));
    assert!(matches!(one("xs[_]").kind, Kind::Index(..)));
}

#[test]
fn pattern_modes_and_names() {
    parse("let [x,..ys,z]=[]; |_,_,.._| 1").unwrap();
    parse("match x { -8..=-1 { 1 } List([1,.._,nil]) if y { 2 } }").unwrap();
    for bad in [
        "let [1]=[]",
        "let Foo(y)=x",
        "let #{x:a,\"x\":b}=x",
        "let #{..r,y}=x",
        "|[x,..y],Integer(y)| x",
        "|..x,y| 1",
        "match 0 { [.._,.._] {0} }",
    ] {
        assert_eq!(parse(bad).unwrap_err().code, "Syntax", "{bad}");
    }
}

#[test]
fn section_suite_is_a_block() {
    let Kind::Section(attr, name, suite) = one("@slow\n test: { part_one: 42 }").kind else {
        panic!()
    };
    assert_eq!(attr.as_deref(), Some("slow"));
    assert_eq!(name, "test");
    assert!(matches!(suite.kind, Kind::Block(_)));
}
