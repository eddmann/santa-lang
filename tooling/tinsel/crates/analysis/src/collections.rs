//! Transfer rules for operations whose contracts depend on more than tags.
use super::*;

impl<'a> Analyzer<'a> {
    pub(super) fn hashable(&mut self, key: &Ty<'a>, at: usize) -> bool {
        // §4 visits each List from left to right before the next sibling.
        // Lists can share their element detail, e.g. let b = [a, a].
        // A second traversal of the same slice cannot reveal an earlier error.
        let mut seen = HashSet::new();
        let mut stack = vec![std::slice::from_ref(key).iter()];
        while let Some(items) = stack.last_mut() {
            let Some(value) = items.next() else {
                stack.pop();
                continue;
            };
            if value.0 & !(DICT | FUN | STREAM) == 0 {
                let message = format!("Cannot use {} as a key or a Set member.", value.phrase());
                self.issue(at, "Hash", message);
                return false;
            }
            if let Some(children) = value.items() {
                if seen.insert(children.as_ptr()) {
                    stack.push(children.iter());
                }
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
    /// A subscript, or the function that takes the same arguments.
    pub(super) fn get(
        &mut self,
        key: &Ty<'a>,
        xs: &Ty<'a>,
        at: usize,
        name: Option<&str>,
    ) -> Ty<'a> {
        let mut mismatch = || match name {
            Some(name) => self.failure(at, "Type", name),
            None => {
                let missing = key.missing() + &xs.missing();
                let (key, xs) = (key.phrase(), xs.phrase());
                let message = format!("Cannot look up {key} in {xs}.{missing}");
                self.issue(at, "Type", message)
            }
        };
        if xs.0 & ITER == 0 {
            mismatch()
        } else if xs.0 & !(SET | DICT) == 0 {
            self.hashable(key, at);
            if let Some(Detail::Text(name)) = key.1.as_deref() {
                return Self::field(xs, name);
            }
        } else if xs.0 & (SET | DICT) == 0 {
            let slice = xs.0 & (LIST | STR) != 0 && key.0 & (BOUND | OPEN) != 0;
            if !slice && key.0 & INT == 0 {
                mismatch()
            }
            if let (Some(items), Some(i)) = (xs.items(), key.int()) {
                let i = if i < 0 { items.len() as i64 + i } else { i };
                let item = usize::try_from(i).ok().and_then(|i| items.get(i));
                return item.cloned().unwrap_or(ty(NIL));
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
                    self.failure(at, "Type", name)
                }
                if let (Some(i), Some(v)) = (first.int(), xs.items()) {
                    if i < -(v.len() as i64) {
                        self.failure(at, "Domain", name)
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
                self.failure(at, "Type", name)
            }
            "push" if xs.0 == SET => {
                self.hashable(first, at);
            }
            "push" if xs.0 == DICT => {
                if first.0 & LIST == 0 || first.items().is_some_and(|v| v.len() != 2) {
                    self.failure(at, "Pattern", name)
                } else if let Some(pair) = first.items() {
                    self.hashable(&pair[0], at);
                }
            }
            "reduce" if xs.items().is_some_and(|v| v.is_empty()) => self.failure(at, "Empty", name),
            "sum" if xs.items().is_some_and(|v| v.iter().any(|x| x.0 & NUM == 0)) => {
                self.failure(at, "Type", name)
            }
            "union" | "intersection" => {
                let groups = if args.len() == 1 {
                    if first.0 & LIST == 0 {
                        self.failure(at, "Type", name)
                    }
                    first.items().unwrap_or_default()
                } else {
                    args
                };
                if groups.iter().any(|x| x.0 & SEQUENCE == 0) {
                    self.failure(at, "Type", name)
                }
            }
            "vec_add" => {
                if let (Some(a), Some(b)) = (first.items(), xs.items()) {
                    if a.len() != b.len() {
                        self.failure(at, "Domain", name)
                    } else if a.iter().chain(b).any(|x| x.0 & NUM == 0) {
                        self.failure(at, "Type", name)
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
                        self.failure(at, "Domain", name);
                        return;
                    };
                    if first.truth() == Some(false) {
                        self.issue(at, code, "A `require` check failed.")
                    }
                }
            }
            _ => {}
        }
    }
}
