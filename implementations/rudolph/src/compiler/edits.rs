//! Speculate on a run of integer each iterations. The only visible effects
//! admitted here are in-bounds writes to one captured packed List, followed
//! optionally by a scalar assignment. Values and pending writes live in SSA.
//! All checks, even speculative reads on untaken branches, precede the first
//! write. Decline on any miss and execute the original body just once.
use super::*;

struct Edits<'a, 's> {
    c: &'a mut Emitter<'s>,
    slow: usize,
    list: String,
    location: Reg,
    scan: Option<String>,
    values: Vars,
    mutable: BTreeSet<String>,
    reads: Vars,
    writes: Vec<(Reg, Reg)>,
    captures: BTreeSet<String>,
    bulk: bool,
    addresses: Vars,
}

impl Emitter<'_> {
    pub(super) fn packed_iteration(&mut self, ps: &[Pattern], body: &Expr) {
        if !self.optimized
            || !self.current.plan.indexed
            || !self.clear("assoc")
            || !matches!(ps,[p] if matches!(p.kind,Pat::Name(_)|Pat::Wild))
        {
            return;
        }
        let items = match &body.kind {
            Kind::Block(items) => items.as_slice(),
            Kind::Assign(..) => std::slice::from_ref(body),
            _ => return,
        };
        let list = items.iter().find_map(|item| match &item.kind {
            Kind::Assign(n,x) if matches!(&x.kind,Kind::Call(f,_) if matches!(&f.kind,Kind::Name(s) if s=="assoc"))=>Some(n),
            _=>None,
        }).cloned().unwrap_or_default();
        if list.is_empty() {
            if !matches!(items.last().map(|e| &e.kind), Some(Kind::Assign(..))) {
                return;
            }
        } else if !self.current.plan.free(&list) {
            return;
        }
        let save = self.save();
        let slots = self.current.slots.len();
        let slow = self.fresh();
        let values = self.current.parameters.clone();
        let mut txn = Edits {
            c: self,
            slow,
            list,
            location: String::new(),
            scan: None,
            values,
            mutable: BTreeSet::new(),
            reads: Vars::new(),
            writes: vec![],
            captures: BTreeSet::new(),
            bulk: false,
            addresses: Vars::new(),
        };
        if txn.emit(items).is_none() {
            self.restore(save);
            self.current.slots.truncate(slots);
        }
    }
}

impl Edits<'_, '_> {
    fn slot(&mut self, name: &str) -> Option<Reg> {
        if !self.c.current.plan.free(name) {
            return None;
        }
        self.c.name(name);
        let slots = &mut self.c.current.slots;
        Some(
            slots
                .iter()
                .position(|s| s == name)
                .unwrap_or_else(|| {
                    slots.push(name.to_owned());
                    slots.len() - 1
                })
                .to_string(),
        )
    }
    fn check(&mut self, word: &str, sentinel: usize) {
        let r = self.c.fresh();
        writeln!(
            self.c.current.buf,
            "  %miss{r} = icmp eq i64 {word}, {sentinel}"
        )
        .unwrap();
        self.c.guard(&format!("%miss{r}"), self.slow);
    }
    fn select(&mut self, condition: &str, a: &str, b: &str) -> Reg {
        let r = self.c.fresh();
        writeln!(
            self.c.current.buf,
            "  %choice{r} = select i1 {condition}, i64 {a}, i64 {b}"
        )
        .unwrap();
        format!("%choice{r}")
    }
    fn cmp(&mut self, op: &str, a: &str, b: &str) -> Reg {
        let r = self.c.fresh();
        writeln!(self.c.current.buf, "  %test{r} = icmp {op} i64 {a}, {b}").unwrap();
        format!("%test{r}")
    }
    fn condition(&mut self, e: &Expr) -> Option<Reg> {
        let Kind::Binary(op, a, b) = &e.kind else {
            return None;
        };
        let pred = match op.as_str() {
            "&&" | "||" => {
                let a = self.condition(a)?;
                let b = self.condition(b)?;
                let r = self.c.fresh();
                let inst = if op == "&&" { "and" } else { "or" };
                writeln!(self.c.current.buf, "  %test{r} = {inst} i1 {a}, {b}").unwrap();
                return Some(format!("%test{r}"));
            }
            "==" => "eq",
            "!=" => "ne",
            "<" => "slt",
            ">" => "sgt",
            "<=" => "sle",
            ">=" => "sge",
            _ => return None,
        };
        let a = self.integer(a)?;
        let b = self.integer(b)?;
        Some(self.cmp(pred, &a, &b))
    }
    fn integer(&mut self, e: &Expr) -> Option<Reg> {
        let word = self.word(e)?;
        Some(self.c.untag(&word, self.slow))
    }
    // Keys are tagged integers. Validate each physical position on first
    // use, including positions that only occur as store destinations.
    fn read(&mut self, key: &str) -> Reg {
        if let Some(x) = self.reads.get(key) {
            return x.clone();
        }
        let x = if self.bulk {
            let pos = self.c.untag(key, self.slow);
            let out = self.cmp("uge", &pos, "%edit_len");
            self.c.guard(&out, self.slow);
            let r = self.c.fresh();
            writeln!(
                self.c.current.buf,
                "  %address{r} = getelementptr i32, ptr %edit_base, i64 {pos}
  %raw{r} = load i32, ptr %address{r}, align 4
  %null{r} = icmp eq i32 %raw{r}, -2147483648
  %signed{r} = sext i32 %raw{r} to i64
  %word{r} = or i64 %signed{r}, -9223372036854775808
  %read{r} = select i1 %null{r}, i64 1, i64 %word{r}"
            )
            .unwrap();
            self.addresses
                .insert(key.to_owned(), format!("%address{r}"));
            format!("%read{r}")
        } else {
            let mode = if self.scan.is_some() { "1" } else { "0" };
            let x = self.c.op("edit_load", 0, &[&self.location, key, mode]);
            self.check(&x, 4);
            x
        };
        self.reads.insert(key.to_string(), x.clone());
        x
    }
    fn word(&mut self, e: &Expr) -> Option<Reg> {
        use Kind::*;
        match &e.kind {
            Block(items) if items.len() == 1 => self.word(&items[0]),
            Lit(Literal::Int(n)) => {
                let n = n.parse::<u64>().ok().filter(|n| *n < (1 << 62))?;
                Some((n | (1 << 63)).to_string())
            }
            Lit(Literal::Nil) => Some("1".into()),
            Name(n) => {
                if let Some(v) = self.values.get(n) {
                    return Some(v.clone());
                }
                // Every capture in the bulk loop must already have been
                // resolved by its preheader. No runtime calls inside.
                if self.bulk || n == &self.list {
                    return None;
                }
                self.captures.insert(n.clone());
                let slot = self.slot(n)?;
                let v = self.c.op("edit_scalar", 0, &[&slot]);
                self.check(&v, 4);
                self.values.insert(n.clone(), v.clone());
                Some(v)
            }
            Index(xs, k) if self.list.is_empty() => {
                let Name(name) = &xs.kind else { return None };
                // Only a scalar accumulator is written. The source must
                // resolve to the same unshadowed binding on each access.
                match &self.scan {
                    Some(source) if source == name => (),
                    None if !self.bulk => {
                        self.location = self.slot(name)?;
                        self.scan = Some(name.clone());
                    }
                    _ => return None,
                }
                let key = self.word(k)?;
                Some(self.read(&key))
            }
            Index(xs, k) if matches!(&xs.kind,Name(n) if n==&self.list) => {
                let key = self.word(k)?;
                let mut x = self.read(&key);
                // Respect all preceding writes, including runtime key aliases.
                for i in 0..self.writes.len() {
                    let (k, v) = self.writes[i].clone();
                    let same = self.cmp("eq", &key, &k);
                    x = self.select(&same, &v, &x);
                }
                Some(x)
            }
            If(None, cond, t, Some(f)) => {
                let cond = self.condition(cond)?;
                let a = self.word(t)?;
                let b = self.word(f)?;
                Some(self.select(&cond, &a, &b))
            }
            Binary(op, a, b) if op == "??" => {
                let a = self.word(a)?;
                let b = self.word(b)?;
                let nil = self.cmp("eq", &a, "1");
                Some(self.select(&nil, &b, &a))
            }
            Binary(op, a, b) if matches!(op.as_str(), "+" | "-" | "*" | "/" | "%") => {
                let a = self.integer(a)?;
                let b = self.integer(b)?;
                let v = if op == "/" || op == "%" {
                    self.c.division(op, &a, &b, self.slow)
                } else {
                    self.c.checked(op, &a, &b, self.slow)
                };
                Some(self.c.tagged(&v, self.slow))
            }
            _ => None,
        }
    }
    fn statements(&mut self, items: &[Expr]) -> Option<Option<Reg>> {
        let mut last = None;
        for (i, e) in items.iter().enumerate() {
            match &e.kind {
                Kind::Let(m, p, x) => {
                    let Pat::Name(n) = &p.kind else { return None };
                    let v = self.word(x)?;
                    if *m {
                        self.mutable.insert(n.clone());
                    }
                    self.values.insert(n.clone(), v);
                }
                Kind::If(None, cond, yes, None) => {
                    let Kind::Block(xs) = &yes.kind else {
                        return None;
                    };
                    let [stmt] = xs.as_slice() else { return None };
                    let Kind::Assign(n, x) = &stmt.kind else {
                        return None;
                    };
                    if !self.mutable.contains(n) {
                        return None;
                    }
                    let cond = self.condition(cond)?;
                    let a = self.word(x)?;
                    let b = self.values[n].clone();
                    let v = self.select(&cond, &a, &b);
                    self.values.insert(n.clone(), v);
                }
                Kind::Assign(n, x) if n == &self.list => {
                    let Kind::Call(f, args) = &x.kind else {
                        return None;
                    };
                    if !matches!(&f.kind,Kind::Name(s) if s=="assoc")
                        || args.iter().any(|a| a.spread)
                    {
                        return None;
                    }
                    let [key, value, xs] = args.as_slice() else {
                        return None;
                    };
                    if !matches!(&xs.expr.kind,Kind::Name(s) if s==n) {
                        return None;
                    }
                    let key = self.word(&key.expr)?;
                    let value = self.word(&value.expr)?;
                    self.read(&key);
                    self.writes.push((key, value));
                    if self.writes.len() > 8 {
                        return None;
                    }
                }
                Kind::Assign(n, x) if i + 1 == items.len() => {
                    if !self.c.current.plan.free(n) {
                        return None;
                    }
                    last = Some(self.word(x)?);
                }
                _ => return None,
            }
        }
        Some(last)
    }
    fn emit(&mut self, items: &[Expr]) -> Option<()> {
        let first = self.c.op("edit_first", 0, &[]);
        self.check(&first, 4);
        if !self.list.is_empty() {
            writeln!(self.c.current.buf, "  ; staged packed edits").unwrap();
            let name = self.list.clone();
            let slot = self.slot(&name)?;
            let assoc = self.slot("assoc")?;
            let location = self.c.op("edit_guard", 0, &[&slot, &assoc]);
            self.check(&location, 1);
            self.location = location;
        }
        let mut target = "0".to_owned();
        let mut carried = None;
        if let Some(Kind::Assign(n, _)) = items.last().map(|e| &e.kind) {
            if n != &self.list {
                let slot = self.slot(n)?;
                target = self.c.op("edit_writable", 0, &[&slot]);
                self.check(&target, 1);
                carried = Some(n);
            }
        }
        // Generate one staged iteration first. This discovers all scalar
        // captures and supplies the fallback for shared or paged storage.
        let pos = self.c.current.buf.len();
        let pred = self.c.current.block;
        let last = self.statements(items)?;
        if let Some(source) = &self.scan {
            if carried == Some(source) {
                return None;
            }
        }
        for (key, value) in &self.writes {
            self.c.op("edit_store", 0, &[&self.location, key, value]);
        }
        if let Some(v) = last {
            self.c.op("edit_finish", 0, &[&target, &v]);
        }
        writeln!(self.c.current.buf, "  ret i64 1").unwrap();
        let staged = self.c.current.buf.split(pos);
        self.c.current.block = pred;

        let original = self.slow;
        let fallback = self.c.fresh();
        self.slow = fallback;
        self.bulk = true;
        self.values.clear();
        self.mutable.clear();
        self.reads.clear();
        self.writes.clear();
        writeln!(self.c.current.buf, "  ; whole integer each").unwrap();
        for name in std::mem::take(&mut self.captures) {
            let slot = self.slot(&name)?;
            let word = self.c.op("edit_scalar", 0, &[&slot]);
            self.check(&word, 4);
            self.values.insert(name, word);
        }
        let initial = carried
            .and_then(|n| self.values.insert(n.clone(), "%edit_acc".into()))
            .unwrap_or_else(|| "1".into());
        let end = self.c.op("edit_last", 0, &[]);
        let begin = self.c.untag(&first, fallback);
        let last = self.c.untag(&end, fallback);
        if !self.list.is_empty() || self.scan.is_some() {
            let mode = if self.scan.is_some() { "1" } else { "0" };
            let length = self.c.op("edit_length", 0, &[&self.location, mode]);
            let base = self.c.op("edit_dense", 0, &[&self.location, mode]);
            self.check(&base, 1);
            writeln!(
                self.c.current.buf,
                "  %edit_len = sub i64 {length}, 1
  %edit_base = inttoptr i64 {base} to ptr"
            )
            .unwrap();
        }
        // The only back edge follows fully validated stores. On a miss,
        // commit the preceding prefix and let each retry the failing index.
        let from = self.c.current.block;
        let head = self.c.fresh();
        let latch = self.c.fresh();
        let exit = self.c.fresh();
        self.slow = self.c.fresh();
        writeln!(
            self.c.current.buf,
            "  %edit_up = icmp sle i64 {begin}, {last}
  %edit_step = select i1 %edit_up, i64 1, i64 -1
  %edit_stop = add i64 {last}, %edit_step"
        )
        .unwrap();
        self.c.current.buf.jump(head);
        self.c.start(head);
        writeln!(
            self.c.current.buf,
            "  %edit_index = phi i64 [{begin}, %b{from}], [%edit_next, %b{latch}]
  %edit_acc = phi i64 [{initial}, %b{from}], [%edit_update, %b{latch}]
  %edit_arg = or i64 %edit_index, -9223372036854775808"
        )
        .unwrap();
        self.values.extend(
            self.c
                .current
                .parameters
                .keys()
                .map(|n| (n.clone(), "%edit_arg".into())),
        );
        let update = self.statements(items)?.unwrap_or_else(|| "1".into());
        let mut stores = Vec::new();
        for (key, v) in &self.writes {
            let r = self.c.fresh();
            // Nil alone may use the reserved i32::MIN representation.
            writeln!(
                self.c.current.buf,
                "  %nilval{r} = icmp eq i64 {v}, 1
  %sh{r} = shl i64 {v}, 1
  %wideval{r} = ashr i64 %sh{r}, 1
  %bias{r} = add i64 %wideval{r}, 2147483647
  %outside{r} = icmp ugt i64 %bias{r}, 4294967294
  %low{r} = trunc i64 %wideval{r} to i32
  %packed{r} = select i1 %nilval{r}, i32 -2147483648, i32 %low{r}"
            )
            .unwrap();
            self.c.guard(&format!("%outside{r}"), self.slow);
            stores.push((&self.addresses[key], r));
        }
        self.c.current.buf.jump(latch);
        self.c.start(latch);
        for (ptr, r) in stores {
            writeln!(
                self.c.current.buf,
                "  store i32 %packed{r}, ptr {ptr}, align 4"
            )
            .unwrap();
        }
        writeln!(
            self.c.current.buf,
            "  %edit_update = add i64 {update}, 0
  %edit_next = add i64 %edit_index, %edit_step
  %edit_done = icmp eq i64 %edit_next, %edit_stop
  br i1 %edit_done, label %b{exit}, label %b{head}"
        )
        .unwrap();
        self.c.start(self.slow);
        let none = self.cmp("eq", "%edit_index", &begin);
        self.c.guard(&none, fallback);
        let partial = self.c.current.block;
        writeln!(
            self.c.current.buf,
            "  %edit_prev = sub i64 %edit_index, %edit_step"
        )
        .unwrap();
        self.c.current.buf.jump(exit);
        self.c.start(exit);
        writeln!(
            self.c.current.buf,
            "  %edit_committed = phi i64 [{last}, %b{latch}], [%edit_prev, %b{partial}]
  %edit_out = phi i64 [%edit_update, %b{latch}], [%edit_acc, %b{partial}]"
        )
        .unwrap();
        self.c.op(
            "edit_complete",
            0,
            &["%edit_committed", &target, "%edit_out"],
        );
        writeln!(self.c.current.buf, "  ret i64 1").unwrap();
        self.c.start(fallback);
        self.c.current.buf.append(staged);
        self.c.start(original);
        Some(())
    }
}
