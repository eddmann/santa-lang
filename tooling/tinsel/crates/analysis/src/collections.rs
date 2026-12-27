//! Transfer rules for operations whose contracts depend on more than tags.
use super::*;

impl<'a> Analyzer<'a> {
    pub(super) fn hashable(&mut self, key: &Ty<'a>, at: usize) -> bool {
        if key.0 & !(DICT | FUN | STREAM) == 0 {
            self.issue(
                at,
                "Hash",
                format!("{} cannot be used as a key or Set member", key.describe()),
            );
            return false;
        }
        // Cap work on shared/nested list literals.
        if let Some(xs) = key.items() {
            if xs.iter().any(|x| x.0 & !(DICT | FUN | STREAM) == 0) {
                self.issue(at, "Hash", "list contains a non-hashable item");
                return false;
            }
        }
        true
    }
    pub(super) fn dictionary(&mut self, n: &'a Node, env: &mut Env<'a>) -> Ty<'a> {
        let mut fields = HashMap::new();
        let mut exact = true;
        for x in &n.kids {
            if x.kind == Entry {
                let key = self.region(&x.kids[0], env);
                if !self.hashable(&key, x.start) {
                    return unknown();
                }
                let val = self.region(last(x), env);
                if let Some(Detail::Text(name)) = key.1.as_deref() {
                    fields.insert(*name, val);
                } else {
                    exact = false
                }
            } else {
                fields.insert(self.word(x), self.region(x, env));
            }
        }
        if exact {
            detail(DICT, Detail::Fields { keys: fields })
        } else {
            ty(DICT)
        }
    }
    pub(super) fn field(dict: &Ty<'a>, name: &str) -> Ty<'a> {
        match dict.1.as_deref() {
            Some(Detail::Fields { keys }) => keys.get(name).cloned().unwrap_or_else(|| ty(NIL)),
            _ => unknown(),
        }
    }
    pub(super) fn get(&mut self, key: &Ty<'a>, xs: &Ty<'a>, at: usize) -> Ty<'a> {
        if xs.0 & ITER == 0 {
            self.issue(at, "Type", "indexing requires an iterable value")
        } else if xs.0 & !(SET | DICT) == 0 {
            self.hashable(key, at);
            if let Some(Detail::Text(name)) = key.1.as_deref() {
                return Self::field(xs, name);
            }
        } else if xs.0 & (SET | DICT) == 0 {
            let slice = xs.0 & (LIST | STR) != 0 && key.0 & (BOUND | OPEN) != 0;
            if !slice && key.0 & INT == 0 {
                self.issue(at, "Type", "expected an Integer index or a supported slice")
            }
            if let (Some(items), Some(i)) = (xs.items(), key.int()) {
                let i = if i < 0 { items.len() as i64 + i } else { i };
                return items.get(i as usize).cloned().unwrap_or(ty(NIL));
            }
        }
        unknown()
    }
    pub(super) fn validate_collection(&mut self, name: &str, args: &[Ty<'a>], at: usize) {
        let first = &args[0];
        let xs = args.last().unwrap();
        match name {
            "assoc" | "update" if xs.0 == LIST => {
                if first.0 & INT == 0 {
                    self.issue(at, "Type", "List updates require an Integer index")
                }
                if let (Some(i), Some(v)) = (first.int(), xs.items()) {
                    if i < -(v.len() as i64) {
                        self.issue(at, "Domain", "index precedes the start of the List")
                    }
                }
            }
            "assoc" | "update" if xs.0 == DICT => {
                self.hashable(first, at);
            }
            "includes?" | "excludes?" if first.0 == DICT || first.0 == SET => {
                self.hashable(xs, at);
            }
            "includes?" | "excludes?" if first.0 == STR && xs.0 & STR == 0 => {
                self.issue(at, "Type", "substring must be a String")
            }
            "push" if xs.0 == SET => {
                self.hashable(first, at);
            }
            "push" if xs.0 == DICT => {
                if first.0 & LIST == 0 || first.items().is_some_and(|v| v.len() != 2) {
                    self.issue(
                        at,
                        "Pattern",
                        "Dictionary entries must be two-element Lists",
                    )
                } else if let Some(pair) = first.items() {
                    self.hashable(&pair[0], at);
                }
            }
            "reduce" if xs.items().is_some_and(|v| v.is_empty()) => {
                self.issue(at, "Empty", "cannot reduce an empty input")
            }
            "sum" if xs.items().is_some_and(|v| v.iter().any(|x| x.0 & NUM == 0)) => {
                self.issue(at, "Type", "sum encountered a non-numeric item")
            }
            "union" | "intersection" => {
                let groups = if args.len() == 1 {
                    if first.0 & LIST == 0 {
                        self.issue(at, "Type", format!("{name} expects a List of sequences"))
                    }
                    first.items().unwrap_or_default()
                } else {
                    args
                };
                if groups.iter().any(|x| x.0 & SEQUENCE == 0) {
                    self.issue(
                        at,
                        "Type",
                        format!("{name} requires a Sequence for each group"),
                    )
                }
            }
            "vec_add" => {
                if let (Some(a), Some(b)) = (first.items(), xs.items()) {
                    if a.len() != b.len() {
                        self.issue(at, "Domain", "vectors have different lengths")
                    } else if a.iter().chain(b).any(|x| x.0 & NUM == 0) {
                        self.issue(at, "Type", "vectors must contain numbers")
                    }
                }
            }
            "require" => {
                if let Some(Detail::Text(code)) = xs.1.as_deref() {
                    let Some(code) = [
                        "Type",
                        "Arity",
                        "Pattern",
                        "Domain",
                        "Empty",
                        "Hash",
                        "Numeric",
                        "ZeroDivision",
                        "Regex",
                    ]
                    .into_iter()
                    .find(|s| s == code) else {
                        self.issue(at, "Domain", "unsupported require error code");
                        return;
                    };
                    if first.truth() == Some(false) {
                        self.issue(at, code, "require condition is false")
                    }
                }
            }
            _ => {}
        }
    }
}
