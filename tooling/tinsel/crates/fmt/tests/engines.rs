//! The formatter verifies its output with its own parser, so a misreading
//! would go unnoticed. Compare with Rudolph's, which shares no code with it,
//! over the conformance sources and over random programs in awkward layouts.
use std::{fs, path::Path};
use tinsel_fmt::format;

#[path = "../../../../../implementations/rudolph/src/parse.rs"]
#[allow(dead_code)]
mod rudolph;

/// The tree without source offsets. They are the only bare integers in it, and
/// also name the parameters of placeholder functions, as in $12.
fn tree(source: &str) -> Option<String> {
    let text = format!("{:?}", rudolph::parse(source).ok()?);
    let mut holes = vec![];
    let mut out = String::new();
    let (mut quoted, mut escaped) = (false, false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted || !c.is_ascii_digit() {
            out.push(c)
        }
        if quoted && c == '$' {
            let mut id = String::new();
            while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                id.push(digit)
            }
            let known = holes.iter().position(|x| *x == id);
            out.push_str(&known.unwrap_or(holes.len()).to_string());
            if known.is_none() {
                holes.push(id)
            }
        }
        quoted ^= c == '"' && !escaped;
        escaped = quoted && c == '\\' && !escaped;
    }
    Some(out)
}
/// Whether the source was valid. Both parsers must agree on that.
fn compare(source: &str) -> bool {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let parsed = tinsel_syntax::parse(source);
    let before = tree(source);
    let error = parsed.as_ref().err();
    assert_eq!(error.is_none(), before.is_some(), "{error:?}\n{source}");
    if before.is_none() {
        return false;
    }
    let formatted = format(source).unwrap_or_else(|e| panic!("{e}\n{source}"));
    // The trees themselves are too large to be worth printing.
    assert!(before == tree(&formatted), "{source}\nbecame\n{formatted}");
    assert_eq!(format(&formatted).as_ref(), Ok(&formatted), "{source}");
    true
}

#[test]
fn conformance_sources_parse_alike() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../conformance");
    let mut count = 0;
    for area in ["core", "stdlib", "runner", "cli"] {
        for file in fs::read_dir(root.join(area)).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|x| x != "jsonl") {
                continue;
            }
            for line in fs::read_to_string(path).unwrap().lines() {
                let case: serde_json::Value = serde_json::from_str(line).unwrap();
                // Tinsel limits nesting, and reports a literal beyond binary64
                // while scanning. Neither is a difference in grammar.
                let source = case["source"].as_str().unwrap();
                if case["expect"]["error"] != "Numeric" && source.len() < 10_000 {
                    count += usize::from(compare(source));
                }
            }
        }
    }
    assert!(count > 1000, "{count}");
}

#[test]
fn random_programs_parse_alike() {
    let mut valid = 0;
    for seed in 1..=8000 {
        let mut g = Generator {
            state: seed * 0x9e37_79b9_7f4a_7c15,
            out: vec![],
            depth: 2 + (seed % 4) as usize,
        };
        g.body(1, 3, true);
        // formatting.rs covers `1.. || x`, which engines have settled apart.
        if g.out.windows(2).any(|w| w[0] == ".." && w[1] == "||") {
            continue;
        }
        valid += usize::from(compare(&g.layout()));
    }
    assert!(valid > 4000, "{valid}");
}

/// Emits tokens that mostly form programs, then spaces them at random.
struct Generator {
    state: u64,
    out: Vec<String>,
    depth: usize,
}
const LINE: &str = "\n";
const OPERATORS: [&str; 11] = ["+", "-", "*", "/", "%", "==", "!=", "<", "<=", ">", ">="];
const INFIX: [&str; 9] = ["&&", "||", "??", "|>", "|>", ">>", ">>", "..", "..="];
const NAMES: [&str; 9] = [
    "a",
    "b",
    "xs",
    "f",
    "ok?",
    "Integer",
    "test",
    "input",
    "a_name_long_enough_to_fill_a_line_quickly",
];
const ATOMS: [&str; 14] = [
    "0",
    "42",
    "1_000",
    "1.5",
    "\"\"",
    "\"x // y\"",
    "\"a\r\n b\"",
    "\"\\n\\\"{\"",
    "_",
    "_",
    "true",
    "false",
    "nil",
    "import \"./x.santa\"",
];
impl Generator {
    fn below(&mut self, n: usize) -> usize {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        (self.state >> 32) as usize % n
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn pick<'x>(&mut self, from: &[&'x str]) -> &'x str {
        from[self.below(from.len())]
    }
    fn put(&mut self, tokens: &[&str]) {
        self.out.extend(tokens.iter().map(|t| t.to_string()))
    }
    fn any(&mut self, from: &[&str]) {
        let token = self.pick(from);
        self.put(&[token])
    }
    fn body(&mut self, low: usize, high: usize, top: bool) {
        if self.chance(8) {
            self.put(&[";"])
        }
        let n = low + self.below(high - low + 1);
        for i in 0..n {
            self.item(top);
            if i + 1 < n || self.chance(25) {
                self.any(&[LINE, LINE, LINE, ";"]);
                if self.chance(20) {
                    self.any(&[LINE, ";"])
                }
            }
        }
    }
    fn item(&mut self, top: bool) {
        if self.chance(if top { 12 } else { 3 }) {
            if self.chance(30) {
                self.put(&["@", "slow"]);
                if self.chance(70) {
                    self.put(&[LINE])
                }
            }
            self.any(&["input", "test", "part_one"]);
            self.put(&[":"]);
            self.suite()
        } else {
            if self.chance(6) {
                self.any(&["return", "break"])
            }
            self.expr()
        }
    }
    fn block(&mut self) {
        self.nested(|g| {
            g.put(&["{"]);
            let high = if g.depth > 0 { 2 } else { 1 };
            let low = usize::from(!g.chance(20));
            g.body(low, high, false);
            g.put(&["}"])
        })
    }
    fn suite(&mut self) {
        if self.chance(50) {
            self.block()
        } else {
            self.expr()
        }
    }
    fn nested(&mut self, f: impl FnOnce(&mut Self)) {
        let depth = self.depth;
        self.depth = depth.saturating_sub(1);
        f(self);
        self.depth = depth
    }
    fn expr(&mut self) {
        self.nested(|g| {
            match g.below(100) {
                0..=9 => {
                    g.put(&["let"]);
                    if g.chance(30) {
                        g.put(&["mut"])
                    }
                    g.pattern(false);
                    g.put(&["="])
                }
                10..=13 => {
                    g.any(&NAMES);
                    g.put(&["="])
                }
                _ => {}
            }
            g.prefix();
            let peer = g.chance(50).then(|| g.operator());
            let mut more = if g.depth == 0 { 0 } else { 45 };
            while g.chance(more) {
                let op = peer.unwrap_or_else(|| g.operator());
                if g.chance(5) {
                    g.put(&["`", "f", "`"])
                } else {
                    g.put(&[op])
                }
                if op != ".." || g.chance(50) {
                    g.prefix()
                }
                more = 60
            }
        })
    }
    fn operator(&mut self) -> &'static str {
        if self.chance(50) {
            self.pick(&OPERATORS)
        } else {
            self.pick(&INFIX)
        }
    }
    fn prefix(&mut self) {
        while self.chance(10) {
            self.any(&["!", "-", "-"])
        }
        self.primary();
        while self.chance(if self.depth > 0 { 22 } else { 3 }) {
            match self.below(4) {
                0 | 1 => self.nested(|g| g.items("(", ")")),
                2 => {
                    self.put(&["["]);
                    self.expr();
                    self.put(&["]"])
                }
                _ => self.lambda(),
            }
        }
    }
    fn items(&mut self, open: &str, close: &str) {
        self.put(&[open]);
        let n = self.below(4);
        for i in 0..n {
            if self.chance(10) {
                self.put(&[".."])
            }
            self.expr();
            if i + 1 < n || self.chance(15) {
                self.put(&[","])
            }
        }
        self.put(&[close])
    }
    fn lambda(&mut self) {
        match self.below(10) {
            0 => self.put(&["||"]),
            1 => self.put(&["|", "|"]),
            _ => {
                self.put(&["|"]);
                let n = 1 + self.below(3);
                for i in 0..n {
                    if i + 1 == n && self.chance(10) {
                        self.put(&["..", "_"])
                    } else {
                        self.pattern(false)
                    }
                    if i + 1 < n || self.chance(10) {
                        self.put(&[","])
                    }
                }
                self.put(&["|"])
            }
        }
        self.nested(Self::suite)
    }
    fn primary(&mut self) {
        if self.depth == 0 || self.chance(45) {
            return match self.below(4) {
                0 | 1 => self.any(&NAMES),
                2 => self.any(&ATOMS),
                _ => self.any(&OPERATORS),
            };
        }
        self.nested(|g| match g.below(8) {
            0 => {
                g.put(&["("]);
                g.expr();
                g.put(&[")"])
            }
            1 => g.items("[", "]"),
            2 => g.items("{", "}"),
            3 => g.block(),
            4 => {
                g.put(&["#{"]);
                let n = g.below(4);
                for i in 0..n {
                    if g.chance(35) {
                        g.any(&NAMES)
                    } else {
                        g.expr();
                        g.put(&[":"]);
                        g.expr()
                    }
                    if i + 1 < n || g.chance(15) {
                        g.put(&[","])
                    }
                }
                g.put(&["}"])
            }
            5 => g.lambda(),
            6 => g.conditional(),
            _ => {
                g.put(&["match"]);
                g.expr();
                g.put(&["{"]);
                for _ in 0..g.below(4) {
                    g.pattern(true);
                    if g.chance(25) {
                        g.put(&["if"]);
                        g.expr()
                    }
                    g.block();
                    if g.chance(20) {
                        g.put(&[","])
                    }
                }
                g.put(&["}"])
            }
        })
    }
    fn conditional(&mut self) {
        self.put(&["if"]);
        if self.chance(20) {
            self.put(&["let"]);
            self.pattern(false);
            self.put(&["="])
        }
        self.expr();
        self.block();
        if self.chance(50) {
            self.put(&["else"]);
            if self.chance(30) {
                self.conditional()
            } else {
                self.block()
            }
        }
    }
    fn pattern(&mut self, matching: bool) {
        // Fresh names, since a pattern cannot bind one twice.
        let name = format!("p{}", self.out.len());
        let deep = self.depth > 0;
        self.nested(|g| match g.below(if matching { 12 } else { 10 }) {
            6 if deep => {
                g.any(&["Integer", "String", "Function"]);
                g.put(&["("]);
                g.pattern(matching);
                g.put(&[")"])
            }
            7 if deep => {
                g.put(&["["]);
                let n = g.below(4);
                for i in 0..n {
                    if i == 1 && g.chance(40) {
                        g.put(&["..", "_"])
                    } else {
                        g.pattern(matching)
                    }
                    if i + 1 < n || g.chance(10) {
                        g.put(&[","])
                    }
                }
                g.put(&["]"])
            }
            8 if deep => {
                g.put(&["#{"]);
                let n = g.below(4);
                for i in 0..n {
                    let key = format!("k{}", g.out.len());
                    if i + 1 == n && g.chance(30) {
                        g.put(&["..", &key])
                    } else if g.chance(40) {
                        g.put(&[&key])
                    } else {
                        g.put(&[&key, ":"]);
                        g.pattern(matching)
                    }
                    if i + 1 < n || g.chance(10) {
                        g.put(&[","])
                    }
                }
                g.put(&["}"])
            }
            10.. => {
                if g.chance(30) {
                    g.put(&["-"])
                }
                g.any(&["1", "2"]);
                if g.chance(50) {
                    g.any(&["..", "..="]);
                    g.put(&["7"])
                }
            }
            0 => g.put(&["_"]),
            _ => g.put(&[&name]),
        })
    }
    fn layout(&mut self) -> String {
        let (breaks, notes) = ([0, 0, 3, 10, 30], [0, 0, 3, 10]);
        let breaks = breaks[self.below(breaks.len())];
        let notes = notes[self.below(notes.len())];
        let mut source = String::new();
        let tokens = std::mem::take(&mut self.out);
        for (i, token) in tokens.iter().enumerate() {
            if self.chance(50) {
                source.push_str(self.pick(&[" ", "  ", "\t"]))
            }
            if self.chance(breaks) {
                source.push_str(self.pick(&["\n", "\n", "\r\n", "\n\n", "\n \n\n"]))
            }
            while self.chance(notes) {
                source.push_str(self.pick(&["//", "// c", " //\tc ", "//  é"]));
                source.push_str(self.pick(&["\n", "\n\n"]))
            }
            // Keep tokens apart that would otherwise merge.
            if i > 0 && merges(&tokens[i - 1], token) && !source.ends_with([' ', '\t', '\n']) {
                source.push(' ')
            }
            source.push_str(token)
        }
        source
    }
}
fn merges(a: &str, b: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || "_?\"".contains(c);
    let (Some(a), Some(b)) = (a.chars().last(), b.chars().next()) else {
        return false;
    };
    word(a) && word(b) || "|><=!?&./#".contains(a) && "|>=?&./{".contains(b)
}
