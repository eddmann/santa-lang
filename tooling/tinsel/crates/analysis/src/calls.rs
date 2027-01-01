use super::*;

impl<'a> Analyzer<'a> {
    pub(super) fn apply(&mut self, fun: Ty<'a>, args: Vec<Option<Ty<'a>>>, at: usize) -> Ty<'a> {
        let Some(f) = fun.function() else {
            if fun.0 & FUN == 0 {
                self.issue(
                    at,
                    "Type",
                    format!("Cannot call {}.{}", fun.phrase(), fun.missing()),
                )
            }
            return unknown();
        };
        let mut f = f.clone();
        let (accepted, given) = (f.remaining(), args.len());
        let mut supplied = args.into_iter();
        for slot in &mut f.slots {
            if slot.is_none() {
                *slot = supplied.next().flatten()
            }
        }
        f.slots.extend(supplied);
        if !f.variadic && f.slots.len() > f.min {
            self.issue(at, "Arity", words::arity(f.name(), accepted, given));
            return unknown();
        }
        if f.remaining() > 0 {
            return detail(FUN, Detail::Callable(f));
        }
        let args: Vec<_> = f.slots.into_iter().flatten().collect();
        if self.depth >= 10 || self.calls == 0 {
            return unknown();
        }
        self.calls -= 1;
        self.depth += 1;
        let result = match f.target {
            Target::Forward(_) => unknown(),
            Target::Lambda(n, env) if self.budget > 0 => {
                self.budget -= 1;
                self.lambda(n, &env, &args)
            }
            Target::Lambda(..) => unknown(),
            Target::Compose(first, next) => {
                let v = self.apply(first, args.into_iter().map(Some).collect(), at);
                self.apply(next, vec![Some(v)], at)
            }
            Target::Named(name) => self.named(name, &args, at),
        };
        self.depth -= 1;
        result
    }
    pub(super) fn operator(&mut self, op: &str, a: &Ty<'a>, b: &Ty<'a>, at: usize) -> Ty<'a> {
        if matches!(op, "==" | "!=") {
            return a
                .equals(b)
                .map_or(ty(BOOL), |same| boolean(same == (op == "==")));
        }
        if matches!(op, "<" | "<=" | ">" | ">=") {
            if let (Some(x), Some(y)) = (a.int(), b.int()) {
                let value = match op {
                    ">" => x > y,
                    "<" => x < y,
                    ">=" => x >= y,
                    _ => x <= y,
                };
                return boolean(value);
            }
            if !(a.0 & NUM != 0 && b.0 & NUM != 0 || a.0 & b.0 & STR != 0) {
                self.misuse(at, op, &[a, b])
            }
            return ty(BOOL);
        }
        let mut tags = 0;
        if a.0 & INT != 0 && b.0 & INT != 0 {
            tags |= INT
        }
        if op != "%" && a.0 & NUM != 0 && b.0 & NUM != 0 && (a.0 | b.0) & DEC != 0 {
            tags |= DEC
        }
        match op {
            "+" => tags |= (a.0 & STR) | (a.0 & b.0 & (LIST | SET | DICT)),
            "-" => tags |= a.0 & b.0 & SET,
            "*" if b.0 & INT != 0 => tags |= a.0 & (LIST | STR),
            _ => {}
        }
        if tags == 0 {
            self.misuse(at, op, &[a, b]);
            return unknown();
        }
        if matches!(op, "/" | "%") && b.int() == Some(0) {
            self.issue(at, "ZeroDivision", "Cannot divide by zero.")
        }
        if op == "*" && a.0 & !(LIST | STR) == 0 && b.int().is_some_and(|x| x < 0) {
            self.failure(at, "Domain", op)
        }
        ty(tags)
    }

    /// An operator on operands it does not accept.
    pub(super) fn misuse(&mut self, at: usize, op: &str, operands: &[&Ty<'a>]) {
        let types: Vec<_> = operands.iter().map(|x| x.phrase()).collect();
        let missing: String = operands.iter().map(|x| x.missing()).collect();
        let either = types[0].starts_with("either");
        let types = types.join(if either { ", and " } else { " and " });
        self.issue(
            at,
            "Type",
            format!("Cannot use `{op}` on {types}.{missing}"),
        )
    }
    /// A failure inside a library function or an operator.
    pub(super) fn failure(&mut self, at: usize, code: &'static str, name: &str) {
        let problem = match code {
            "Type" => "got a value of the wrong type",
            "Pattern" => "got a value of the wrong shape",
            "Domain" => "got a value out of range",
            _ => "needs at least one item",
        };
        self.issue(at, code, format!("`{name}` {problem}."))
    }

    fn named(&mut self, name: &str, args: &[Ty<'a>], at: usize) -> Ty<'a> {
        if name == "puts" {
            return ty(NIL);
        }
        if name == "read" {
            if args[0].0 & STR == 0 {
                self.issue(
                    at,
                    "Type",
                    words::argument(name, &json!(["String"]), &args[0]),
                )
            }
            return ty(STR | NIL);
        }
        let Some(spec) = CATALOG.get(name) else {
            return self.operator(name, &args[0], &args[1], at);
        };
        for (i, arg) in args.iter().enumerate() {
            let field = spec["parameters"].get(i).unwrap_or(&spec["rest"]);
            let tags = field["accept"]
                .as_array()
                .unwrap()
                .iter()
                .fold(0, |v, s| v | tag(s.as_str().unwrap()));
            if arg.0 & tags == 0 {
                self.issue(at, "Type", words::argument(name, &field["accept"], arg));
                return unknown();
            }
        }
        let result = ty(spec["result"]
            .as_str()
            .unwrap()
            .split(" | ")
            .fold(0, |acc, s| acc | tag(s)));
        let first = &args[0];
        let xs = args.last().unwrap();
        match name {
            "chunk" | "by" if first.int().is_some_and(|n| n <= 0) => {
                self.failure(at, "Domain", name)
            }
            "skip" | "take" | "limit" | "combinations" if first.int().is_some_and(|n| n < 0) => {
                self.failure(at, "Domain", name)
            }
            "bit_shift_left" | "bit_shift_right" if xs.int().is_some_and(|n| n < 0) => {
                self.failure(at, "Domain", name)
            }
            "range" => {
                if xs.int() == Some(0)
                    || matches!((first.int(),args[1].int(),xs.int()),(Some(a),Some(b),Some(s)) if a!=b && (a<b)!=(s>0))
                {
                    self.failure(at, "Domain", name)
                }
            }
            "sum" | "join" | "size" | "list" | "last" | "reverse" if xs.0 == OPEN => self.issue(
                at,
                "Unbounded",
                format!("`{name}` needs a limit, because an open range never ends."),
            ),
            _ => {}
        }
        self.validate_collection(name, args, at);
        let lazy = xs.0 & !STREAM == 0;
        let eager = xs.0 & STREAM == 0;
        if let Some(tags) = predicate(name) {
            return match (first.0 & tags, first.0 & !tags) {
                (0, _) => boolean(false),
                (_, 0) => boolean(true),
                _ => result,
            };
        }
        match name {
            "includes?" | "excludes?" => first
                .contains(xs)
                .map_or(result, |found| boolean(found == (name == "includes?"))),
            "size" => match xs.1.as_deref() {
                Some(Detail::Items(items)) => detail(INT, Detail::Int(items.len() as i64)),
                Some(Detail::Fields { keys }) => detail(INT, Detail::Int(keys.len() as i64)),
                _ => result,
            },
            "id" | "memoize" => first.clone(),
            "into" => ty(first.0 & (STR | LIST | SET | DICT)),
            "get" => self.get(first, xs, at, Some(name)),
            "ints" => element(LIST, ty(INT)),
            "lines" | "split" => element(LIST, ty(STR)),
            // A group that took no part is nil.
            "regex_match" => element(LIST, ty(STR | NIL)),
            "range" => element(LAZY, ty(INT)),
            "seq" | "list" => {
                let out = if name == "seq" { LAZY } else { LIST };
                if name == "seq" && matches!(xs.1.as_deref(), Some(Detail::Deferred(..))) {
                    return xs.clone();
                }
                if let Some(items) = self.demand(xs, 64, at) {
                    return detail(out, Detail::Items(items));
                }
                element(out, xs.entry())
            }
            "first" | "second" => {
                let count = if name == "first" { 1 } else { 2 };
                if let Some(items) = self.demand(xs, count, at) {
                    return items.get(count - 1).cloned().unwrap_or(ty(NIL));
                }
                if xs.0 == OPEN {
                    return ty(INT);
                }
                ty(xs.item().0 | NIL)
            }
            "take" if xs.0 == STR => ty(STR),
            "take" if xs.0 & STR == 0 => {
                if let Some(n) = first.int().and_then(|n| usize::try_from(n).ok()) {
                    if let Some(items) = self.demand(xs, n, at) {
                        return list(items);
                    }
                }
                element(LIST, xs.item())
            }
            "map" if lazy => detail(LAZY, Detail::Deferred(xs.clone(), first.clone())),
            "map" if eager => {
                if let Some(items) = xs.items() {
                    return list(
                        items
                            .iter()
                            .map(|item| self.apply(first.clone(), vec![Some(item.clone())], at))
                            .collect(),
                    );
                }
                let mut tags = xs.0 & (SET | DICT | LIST);
                if xs.0 & STR != 0 {
                    tags |= LIST
                }
                // Unknown length includes empty. Infer on a hypothetical element
                // without issuing a callback diagnostic for a call that may never happen.
                let item = self.hypothetical(first, xs.item(), at);
                element(tags, item)
            }
            "chunk" if xs.0 == STR => element(LIST, ty(STR)),
            "chunk" if lazy || eager && xs.0 & STR == 0 => {
                let out = if lazy { LAZY } else { LIST };
                if let (Some(n), Some(items)) = (first.int().filter(|n| *n > 0), xs.items()) {
                    if let Ok(size) = usize::try_from(n) {
                        let groups = items.chunks(size).map(|g| list(g.to_vec())).collect();
                        return detail(out, Detail::Items(groups));
                    }
                }
                element(out, element(LIST, xs.item()))
            }
            "abs" => match first.int().and_then(i64::checked_abs) {
                Some(i) => detail(INT, Detail::Int(i)),
                None => ty(first.0 & NUM),
            },
            _ => result,
        }
    }
    fn hypothetical(&mut self, fun: &Ty<'a>, item: Ty<'a>, at: usize) -> Ty<'a> {
        let saved = std::mem::take(&mut self.diagnostics);
        let result = self.apply(fun.clone(), vec![Some(item)], at);
        self.diagnostics = saved;
        result
    }
    // Only inspect known positions. Deferred callbacks stay dormant until
    // their consumer actually needs a particular prefix.
    fn demand(&mut self, xs: &Ty<'a>, count: usize, at: usize) -> Option<Vec<Ty<'a>>> {
        if count == 0 {
            return Some(vec![]);
        }
        match xs.1.as_deref() {
            Some(Detail::Items(v)) => Some(v.iter().take(count).cloned().collect()),
            Some(Detail::Deferred(src, f)) => {
                let items = self.demand(src, count, at)?;
                Some(
                    items
                        .into_iter()
                        .map(|x| self.apply(f.clone(), vec![Some(x)], at))
                        .collect(),
                )
            }
            _ => None,
        }
    }
}
