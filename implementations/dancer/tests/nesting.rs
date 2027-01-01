//! 1,024 nested calls of user functions work however the program makes them,
//! and endless nesting ends in a diagnostic before the native stack does.
use santa_dancer::{stack, Core};
use std::process::Command;

fn santa(source: &str) -> (Option<i32>, String, String) {
    let run = Command::new(env!("CARGO_BIN_EXE_santa"))
        .args(["-e", source])
        .output()
        .unwrap();
    (
        run.status.code(),
        String::from_utf8(run.stdout).unwrap(),
        String::from_utf8(run.stderr).unwrap(),
    )
}

// Bodies of a function f that counts down to zero. NEXT is a plain call of it.
const BODIES: &[&str] = &[
    "1 + NEXT",
    "map(f, [n - 1])[0] + 1",
    "fold(1, |a, x| a + f(x), [n - 1])",
    "1 + update(0, f, [n - 1])[0]",
    "1 + memoize(f)(n - 1)",
    "1 + (f >> id >> id >> id >> id >> id >> id >> id >> id)(n - 1)",
    "1 + second(iterate(f, n - 1))",
    "1 + first(iterate(f, n - 1) |> skip(1))",
    "1 + sum(take(1, filter(id, map(f, (n - 1)..=(n - 1)))) + [0])",
    "1 + first(zip(map(f, seq([n - 1])), 0..))[0]",
    "1 + (chunk(2, map(f, seq([n - 1]))) |> first)[0]",
    "1 + first(by(1, map(f, seq([n - 1]))))",
    "1 + (map(f, seq([0, n - 1])) |> skip(1) |> limit(1) |> first)",
    "1 + (0..1 |> map(|_| NEXT) |> by(1) |> scan(0, +) |> second)",
    "1 + (0..1 |> map(|_| NEXT) |> filter(|_| true) |> skip(0) |> limit(1) |> flat_map(|x| [x]) \
     |> filter_map(|x| x) |> seq |> by(1) |> chunk(1) |> scan(0, |_, x| x[0]) |> skip(1) |> first)",
    "{ let [[a, .._], .._] = map(|i| map(|j| NEXT, 1..), 1..); 1 + a }",
    "{ let mut r = 0; sort(|a, b| { r = 1 + NEXT; 0 }, [1, 2]); r }",
];

#[test]
fn a_thousand_nested_calls_work_however_they_are_made() {
    for body in BODIES {
        let body = body.replace("NEXT", "f(n - 1)");
        let source = format!("let f = |n| if n == 0 {{ 0 }} else {{ {body} }}; f(1023)");
        let (code, out, err) = santa(&source);
        assert_eq!((code, out.as_str()), (Some(0), "1023\n"), "{body}\n{err}");
    }
}

#[test]
fn endless_nesting_ends_in_resource() {
    let endless = BODIES.iter().map(|body| {
        let body = body.replace("NEXT", "f(n - 1)").replace("n - 1", "n + 1");
        format!("let f = |n| if n < 0 {{ 0 }} else {{ {body} }}; f(1)")
    });
    // Native work that nests by itself, next to every possible end of the stack.
    let ids = " >> id".repeat(60);
    let groups = |inner: &str, n: usize| "(".repeat(n) + inner + &")".repeat(n);
    let lists = |inner: &str, n: usize| "[".repeat(n) + inner + &"]".repeat(n);
    let native = [
        "#[d, 1][d]".to_string(),
        "size(\"\" + d)".into(),
        format!("regex_match(\"{}\", \"a\")", groups("a", 512)),
        format!(
            "match {} {{ {} {{ x }} }}",
            lists("1", 400),
            lists("x", 400)
        ),
    ]
    .map(|work| {
        format!(
            "let d = fold(#[1], |t, _| #[t], 0..198); \
             let f = |n| {{ {work}; 1 + (f{ids})(n + 1) }}; f(0)"
        )
    });
    let values = [
        "fold(1.., |s, _| map(id, s), 0..300000) |> first",
        "fold(1.., |s, _| seq(s), 0..300000) |> first",
        "fold(id, |f, _| f >> id, 0..300000)(1)",
    ]
    .map(String::from);
    for source in endless.chain(native).chain(values) {
        let (code, _, err) = santa(&source);
        assert_eq!(code, Some(2), "{source}\n{err}");
        assert!(err.starts_with("Resource error"), "{source}\n{err}");
        assert!(err.contains("too many nested calls."), "{source}\n{err}");
    }
}

// A failed arm observes two items, which the next arm puts back in front.
#[test]
fn a_sequence_can_be_matched_any_number_of_times() {
    let source = "let go = |s, n| if n == 0 { s } else { match s { [_, 5, .._] { 0 } \
                  [..all] { go(all, n - 1) } } }; go(1.. |> map(id), 300000) |> skip(3) |> first";
    assert_eq!(santa(source).1, "4\n");
}

#[test]
fn an_embedder_can_say_how_large_its_stack_is() {
    let depth = |bytes: Option<usize>| {
        let thread = std::thread::Builder::new().stack_size(bytes.unwrap_or(2 << 20));
        let run = move || {
            if let Some(bytes) = bytes {
                stack::size(bytes);
            }
            let core = Core::compile(b"let f = |n| 1 + f(n + 1); f(0)").unwrap();
            let error = core.eval().unwrap_err();
            assert_eq!(error.code, "Resource");
            error.stack.len()
        };
        thread.spawn(run).unwrap().join().unwrap()
    };
    let small = depth(None);
    assert!(small >= 30, "{small}");
    assert!(depth(Some(64 << 20)) > 2 * small);
}
