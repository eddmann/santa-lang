use tinsel_analysis::analyze;

#[test]
fn hash_errors_follow_nested_list_order() {
    for (key, kind) in [
        ("[[id], #{}]", "a function"),
        ("[#{}, [id]]", "a Dictionary"),
        ("[0, [[id]]]", "a function"),
    ] {
        for source in [format!("#[{key}]"), format!("#{{{key}: 1}}")] {
            let (tokens, tree) = tinsel_syntax::parse(&source).unwrap();
            let report = analyze(&source, &tokens, &tree, false);
            assert_eq!(report.diagnostics.len(), 1, "{source}");
            let d = &report.diagnostics[0];
            assert_eq!(d.code, "Hash");
            assert_eq!(
                d.message,
                format!("Cannot use {kind} as a key or a Set member.")
            );
        }
    }
}

#[test]
fn nested_shared_lists_are_visited_once() {
    let mut source = "let k0 = [1]; ".to_string();
    for n in 0..40 {
        source += &format!("let k{} = [k{n}, k{n}]; ", n + 1);
    }
    source += "#[k40]";
    let (tokens, tree) = tinsel_syntax::parse(&source).unwrap();
    assert!(analyze(&source, &tokens, &tree, false)
        .diagnostics
        .is_empty());
}
