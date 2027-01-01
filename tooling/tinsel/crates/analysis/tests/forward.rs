use tinsel_analysis::analyze;
use tinsel_diagnostics::Report;

fn check(source: &str) -> Report {
    let (tokens, tree) = tinsel_syntax::parse(source).unwrap();
    analyze(source, &tokens, &tree, false)
}

#[test]
fn earlier_patterns_block_later_function_reservations() {
    for binding in [
        "[f] = [|| 0]",
        "mut [f] = [|| 0]",
        "#{f} = #{\"f\": || 0}",
        "#{key: [Function(f)]} = #{\"key\": [|| 0]}",
        "[_, ..f] = [1, 2]",
        "#{..f} = #{}",
        "Function(f) = || 0",
    ] {
        let source = format!("let g = || f(); let {binding}; let f = || 1; g()");
        let report = check(&source);
        let found: Vec<_> = report
            .diagnostics
            .iter()
            .map(|d| (d.code, d.line, d.column))
            .collect();
        assert_eq!(found, [("Name", 1, 12)], "{source}");
    }
}

#[test]
fn dictionary_keys_and_tag_names_are_not_declarations() {
    for binding in [
        "#{f: x} = #{\"f\": 1}",
        "#{\"f\": x} = #{\"f\": 1}",
        "[_, x] = [1, 2]",
    ] {
        let source = format!("let g = || f(); let {binding}; let f = || 1; g()");
        assert!(check(&source).diagnostics.is_empty(), "{source}");
    }
    assert!(
        check("let g = || List(); let List(x) = []; let List = || 1; g()")
            .diagnostics
            .is_empty()
    );
}

#[test]
fn visible_and_first_function_bindings_still_win() {
    for source in [
        "let f = || 1; let g = || f(); let [f] = [2]; g()",
        "let g = || f(); let f = || 1; let [f] = [2]; g()",
    ] {
        assert!(check(source).diagnostics.is_empty(), "{source}");
    }
}

#[test]
fn a_local_binding_stops_forward_lookup_at_the_nearest_lambda() {
    for binding in ["f = 0", "[f] = [0]", "#{x: f} = #{}"] {
        let src = format!(
            "let outer = || {{ let g = || f(); let {binding}; g() }}; let f = || 1; outer()"
        );
        let report = check(&src);
        let found: Vec<_> = report
            .diagnostics
            .iter()
            .map(|d| (d.code, d.line, d.column))
            .collect();
        assert_eq!(found, [("Name", 1, 29)], "{src}");

        // A direct read is outside the inner lambda and can still use outer's capture.
        let src = format!(
            "let outer = || {{ let value = f(); let {binding}; value }}; let f = || 1; outer()"
        );
        assert!(check(&src).diagnostics.is_empty(), "{src}");
    }
}

#[test]
fn a_shadowed_memoize_cannot_enable_forward_lookup_through_groups() {
    for call in ["memoize(|| 1)", "(memoize)(|| 1)"] {
        let src = format!("let g = || f(); let [memoize] = [id]; let f = {call}; g()");
        let report = check(&src);
        assert_eq!(report.diagnostics.len(), 1, "{src}");
        assert_eq!(report.diagnostics[0].code, "Name");
        assert_eq!(report.diagnostics[0].column, 12);

        let src = format!("let g = || f(); let f = {call}; g()");
        assert!(check(&src).diagnostics.is_empty(), "{src}");
    }
}
