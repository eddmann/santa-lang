//! Guarded specializations for standalone executables. A failed type,
//! overflow, or division guard re-enters the original generated code from
//! its initial state, or for a loop from the iteration that failed. Only
//! effect-free, closed integer expressions qualify.
use super::*;
pub(super) struct Checkpoint {
    buf: usize,
    block: usize,
    names: usize,
}
struct Loop {
    header: usize,
    slow: usize,
    name: String,
    incoming: Vec<(Vec<Reg>, usize)>,
}
impl Emitter<'_> {
    pub(super) fn save(&self) -> Checkpoint {
        Checkpoint {
            buf: self.current.buf.len(),
            block: self.current.block,
            names: self.data.names.len(),
        }
    }
    pub(super) fn restore(&mut self, c: Checkpoint) {
        self.current.buf.truncate(c.buf);
        self.current.block = c.block;
        self.data.names.truncate(c.names)
    }
    pub(super) fn clear(&self, name: &str) -> bool {
        !self.shadows.contains(name)
    }
    // Branch on an i1, without a dynamic runtime truth conversion.
    pub(super) fn guard(&mut self, bad: &str, slow: usize) {
        let ok = self.fresh();
        writeln!(
            self.current.buf,
            "  br i1 {bad}, label %b{slow}, label %b{ok}"
        )
        .unwrap();
        self.start(ok)
    }
    pub(super) fn tagged(&mut self, value: &str, slow: usize) -> Reg {
        let r = self.fresh();
        writeln!(
            self.current.buf,
            "  %dist{r} = add i64 {value}, 4611686018427387904
  %wide{r} = icmp slt i64 %dist{r}, 0"
        )
        .unwrap();
        self.guard(&format!("%wide{r}"), slow);
        writeln!(
            self.current.buf,
            "  %tag{r} = or i64 {value}, -9223372036854775808"
        )
        .unwrap();
        format!("%tag{r}")
    }
    fn parameter(&mut self, name: &str, at: usize, slow: usize) -> Reg {
        let word = self.lookup(name, at);
        self.untag(&word, slow)
    }
    pub(super) fn untag(&mut self, word: &str, slow: usize) -> Reg {
        let r = self.fresh();
        writeln!(self.current.buf, "  %boxed{r} = icmp sge i64 {word}, 0").unwrap();
        self.guard(&format!("%boxed{r}"), slow);
        writeln!(
            self.current.buf,
            "  %bitsin{r} = shl i64 {word}, 1
  %in{r} = ashr i64 %bitsin{r}, 1"
        )
        .unwrap();
        format!("%in{r}")
    }
    pub(super) fn input(&mut self, e: &Expr, slow: usize) -> Option<Reg> {
        match &e.kind {
            Kind::Name(n) => Some(self.parameter(n, e.at, slow)),
            Kind::Unary(op, x) if op == "-" => {
                let a = self.input(x, slow)?;
                Some(self.checked("-", "0", &a, slow))
            }
            Kind::Lit(Literal::Int(n)) => Some(n.parse::<i64>().ok()?.to_string()),
            _ => None,
        }
    }
    pub(super) fn checked(&mut self, op: &str, a: &str, b: &str, slow: usize) -> Reg {
        let inst = match op {
            "+" => "sadd",
            "-" => "ssub",
            "*" => "smul",
            _ => unreachable!(),
        };
        let r = self.fresh();
        writeln!(
            self.current.buf,
            "  %res{r} = call {{i64,i1}} @llvm.{inst}.with.overflow.i64(i64 {a}, i64 {b})
  %ov{r} = extractvalue {{i64,i1}} %res{r}, 1
  %num{r} = extractvalue {{i64,i1}} %res{r}, 0"
        )
        .unwrap();
        self.guard(&format!("%ov{r}"), slow);
        format!("%num{r}")
    }
    pub(super) fn division(&mut self, op: &str, a: &str, b: &str, slow: usize) -> Reg {
        // LLVM signed division truncates toward zero. Guard its exceptional
        // cases first, then correct nonzero remainders with opposite signs.
        let r = self.fresh();
        writeln!(
            self.current.buf,
            "  %zero{r} = icmp eq i64 {b}, 0
  %min{r} = icmp eq i64 {a}, -9223372036854775808
  %negone{r} = icmp eq i64 {b}, -1
  %divov{r} = and i1 %min{r}, %negone{r}
  %baddiv{r} = or i1 %zero{r}, %divov{r}"
        )
        .unwrap();
        self.guard(&format!("%baddiv{r}"), slow);
        writeln!(
            self.current.buf,
            "  %rem{r} = srem i64 {a}, {b}
  %nonzero{r} = icmp ne i64 %rem{r}, 0
  %signs{r} = xor i64 {a}, {b}
  %opposite{r} = icmp slt i64 %signs{r}, 0
  %adjust{r} = and i1 %nonzero{r}, %opposite{r}"
        )
        .unwrap();
        if op == "/" {
            writeln!(
                self.current.buf,
                "  %quot{r} = sdiv i64 {a}, {b}
  %delta{r} = zext i1 %adjust{r} to i64
  %div{r} = sub i64 %quot{r}, %delta{r}"
            )
            .unwrap();
        } else {
            writeln!(
                self.current.buf,
                "  %plus{r} = add i64 %rem{r}, {b}
  %div{r} = select i1 %adjust{r}, i64 %plus{r}, i64 %rem{r}"
            )
            .unwrap();
        }
        format!("%div{r}")
    }
    pub(super) fn math(&mut self, e: &Expr, vars: &Vars, slow: usize) -> Option<Reg> {
        match &e.kind {
            Kind::Name(n) => vars.get(n).cloned().or_else(|| self.constant(n)),
            Kind::Call(fun, args) if !args.iter().any(|a| a.spread) => {
                let values = args
                    .iter()
                    .map(|a| self.math(&a.expr, vars, slow))
                    .collect::<Option<Vec<_>>>()?;
                self.inline(fun, values, false, slow)
            }
            Kind::Lit(Literal::Int(n)) => Some(n.parse::<i64>().ok()?.to_string()),
            Kind::Unary(op, x) if op == "-" => {
                let a = self.math(x, vars, slow)?;
                Some(self.checked("-", "0", &a, slow))
            }
            Kind::Binary(op, a, b) => {
                let a = self.math(a, vars, slow)?;
                let b = self.math(b, vars, slow)?;
                match op.as_str() {
                    "+" | "-" | "*" => Some(self.checked(op, &a, &b, slow)),
                    "/" | "%" => Some(self.division(op, &a, &b, slow)),
                    _ => None,
                }
            }
            Kind::Block(items) if items.len() == 1 => self.math(&items[0], vars, slow),
            Kind::If(..) | Kind::Block(_) => self.scalar_stage(e, vars, false, slow),
            _ => None,
        }
    }
    pub(super) fn condition(&mut self, e: &Expr, vars: &Vars, slow: usize) -> Option<Reg> {
        let r = self.fresh();
        if let Kind::Unary(op, x) = &e.kind {
            if op == "!" {
                let pred = self.condition(x, vars, slow)?;
                writeln!(self.current.buf, "  %test{r} = xor i1 {pred}, true").unwrap();
                return Some(format!("%test{r}"));
            }
        }
        if let Kind::Binary(op, a, b) = &e.kind {
            let cmp = match op.as_str() {
                "==" => "eq",
                "!=" => "ne",
                ">" => "sgt",
                "<" => "slt",
                ">=" => "sge",
                "<=" => "sle",
                _ => "",
            };
            if !cmp.is_empty() {
                let a = self.math(a, vars, slow)?;
                let b = self.math(b, vars, slow)?;
                writeln!(self.current.buf, "  %test{r} = icmp {cmp} i64 {a}, {b}").unwrap();
                return Some(format!("%test{r}"));
            }
        }
        let v = self.math(e, vars, slow)?;
        writeln!(self.current.buf, "  %test{r} = icmp ne i64 {v}, 0").unwrap();
        Some(format!("%test{r}"))
    }
    pub(super) fn fast_tail(&mut self, name: &str, ps: &[Pattern], body: &Expr) {
        let save = self.save();
        if self.tail_loop(name, ps, body).is_none() {
            self.restore(save)
        }
    }
    fn tail_loop(&mut self, name: &str, ps: &[Pattern], body: &Expr) -> Option<()> {
        if ps.is_empty() || !self.current.plan.register_params {
            return None;
        }
        let unsuitable = self.fresh();
        let slow = self.fresh();
        let header = self.fresh();
        let mut vars = Vars::new();
        let mut init = vec![];
        let mut registers = vec![];
        writeln!(self.current.buf, "  ; integer tail loop").unwrap();
        for (i, p) in ps.iter().enumerate() {
            let Pat::Name(n) = &p.kind else { return None };
            if n == name {
                return None;
            }
            init.push(self.parameter(n, p.start, unsuitable));
            let reg = format!("%loop{header}_{i}");
            registers.push(reg.clone());
            vars.insert(n.clone(), reg);
        }
        let mut lp = Loop {
            header,
            slow,
            name: name.into(),
            incoming: vec![(init, self.current.block)],
        };
        writeln!(self.current.buf, "  br label %b{header}").unwrap();
        self.start(header);
        let point = self.current.buf.len();
        self.tail_exit(body, &vars, &mut lp)?;
        if lp.incoming.len() == 1 {
            return None;
        }
        let mut phis = String::new();
        for (i, reg) in registers.iter().enumerate() {
            let inputs = lp
                .incoming
                .iter()
                .map(|(values, b)| format!("[ {}, %b{b} ]", values[i]))
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(phis, "  {reg} = phi i64 {inputs}").unwrap();
        }
        self.current.buf.insert_str(point, &phis);
        // Continue the ordinary body from the failed iteration. Starting over
        // would make every later iteration run up to the same failure again.
        self.start(slow);
        let states: Vec<_> = registers
            .iter()
            .enumerate()
            .map(|(i, reg)| self.op("resume", 0, &[&i.to_string(), reg]))
            .collect();
        let resumed = self.current.block;
        let ordinary = self.fresh();
        self.current.buf.jump(ordinary);
        self.start(unsuitable);
        self.current.buf.jump(ordinary);
        self.start(ordinary);
        for (p, state) in ps.iter().zip(states) {
            let Pat::Name(n) = &p.kind else {
                unreachable!()
            };
            let initial = self.current.parameters[n].clone();
            let word = self.fresh();
            self.current
                .buf
                .phi(word, vec![(state, resumed), (initial, unsuitable)]);
            self.current
                .parameters
                .insert(n.clone(), format!("%r{word}"));
        }
        Some(())
    }
    fn tail_exit(&mut self, e: &Expr, vars: &Vars, lp: &mut Loop) -> Option<()> {
        match &e.kind {
            Kind::Return(x) => self.tail_exit(x, vars, lp),
            Kind::Block(items) => {
                let (last, prefix) = items.split_last()?;
                let mut local = vars.clone();
                for e in prefix {
                    match &e.kind {
                        Kind::Let(false, p, x) => {
                            let Pat::Name(n) = &p.kind else { return None };
                            if n == &lp.name {
                                return None;
                            }
                            let value = self.math(x, &local, lp.slow)?;
                            local.insert(n.clone(), value);
                        }
                        Kind::If(None, cond, yes, None) if matches!(&yes.kind,Kind::Block(xs) if xs.len()==1 && matches!(xs[0].kind,Kind::Return(_))) =>
                        {
                            let c = self.condition(cond, &local, lp.slow)?;
                            let done = self.fresh();
                            let next = self.fresh();
                            writeln!(
                                self.current.buf,
                                "  br i1 {c}, label %b{done}, label %b{next}"
                            )
                            .unwrap();
                            self.start(done);
                            self.tail_exit(yes, &local, lp)?;
                            self.start(next)
                        }
                        _ => return None,
                    }
                }
                self.tail_exit(last, &local, lp)
            }
            Kind::If(None, x, yes, Some(no)) => {
                let c = self.condition(x, vars, lp.slow)?;
                let left = self.fresh();
                let right = self.fresh();
                writeln!(
                    self.current.buf,
                    "  br i1 {c}, label %b{left}, label %b{right}"
                )
                .unwrap();
                self.start(left);
                self.tail_exit(yes, vars, lp)?;
                self.start(right);
                self.tail_exit(no, vars, lp)
            }
            Kind::Call(f, args) if matches!(&f.kind,Kind::Name(n) if n==&lp.name) => {
                if args.len() != lp.incoming[0].0.len() {
                    return None;
                }
                let mut values = vec![];
                for a in args {
                    if a.spread {
                        return None;
                    }
                    values.push(self.math(&a.expr, vars, lp.slow)?)
                }
                lp.incoming.push((values, self.current.block));
                writeln!(self.current.buf, "  br label %b{}", lp.header).unwrap();
                Some(())
            }
            _ => {
                let v = self.math(e, vars, lp.slow)?;
                let tagged = self.tagged(&v, lp.slow);
                writeln!(self.current.buf, "  ret i64 {tagged}").unwrap();
                Some(())
            }
        }
    }
}
