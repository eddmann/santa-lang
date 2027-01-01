//! Unboxed SSA for a pure region. A guard can discard the entire region
//! because only other pure entries can be called inside it.
use super::*;

#[derive(Clone)]
enum Value {
    Integer(Reg),
    Boolean(Reg),
}
type Locals = BTreeMap<String, Value>;

impl Value {
    fn number(self) -> Option<Reg> {
        match self {
            Self::Integer(n) => Some(n),
            _ => None,
        }
    }
    fn truth(self, c: &mut Emitter<'_>) -> Reg {
        match self {
            Self::Boolean(b) => b,
            Self::Integer(n) => c.compare("ne", &n, "0"),
        }
    }
}

struct Inputs {
    layout: ScalarLayout,
    lanes: usize,
    captures: bool,
    direct: bool,
}
impl Inputs {
    fn lane(&mut self) -> Option<Value> {
        if self.lanes == 4 {
            return None;
        }
        let lane = Value::Integer(format!("%a{}", self.lanes));
        self.lanes += 1;
        Some(lane)
    }
    fn bind(&mut self, p: &Pattern, vars: &mut Locals) -> Option<()> {
        match &p.kind {
            Pat::Wild => Some(()),
            Pat::Name(n) if !vars.contains_key(n) => {
                vars.insert(n.clone(), self.lane()?);
                Some(())
            }
            _ => None,
        }
    }
}

impl Emitter<'_> {
    fn compare(&mut self, pred: &str, x: &str, y: &str) -> Reg {
        let r = self.fresh();
        writeln!(self.current.buf, "  %cmp{r} = icmp {pred} i64 {x}, {y}").unwrap();
        format!("%cmp{r}")
    }
    fn scalar(
        &mut self,
        e: &Expr,
        vars: &Locals,
        inputs: &mut Inputs,
        slow: usize,
    ) -> Option<Value> {
        use Value::*;
        Some(match &e.kind {
            Kind::Lit(Literal::Int(n)) => Integer(n.parse::<i64>().ok()?.to_string()),
            Kind::Lit(Literal::Bool(b)) => Boolean(b.to_string()),
            Kind::Name(n) => {
                if let Some(value) = vars.get(n) {
                    return Some(value.clone());
                }
                if !inputs.captures {
                    return None;
                }
                if let Some(i) = inputs.layout.captures.iter().position(|v| v == n) {
                    return Some(Integer(format!(
                        "%a{}",
                        inputs.lanes - inputs.layout.captures.len() + i
                    )));
                }
                inputs.layout.captures.push(n.clone());
                inputs.lane()?
            }
            Kind::Call(f, args) if inputs.direct => {
                let Kind::Name(name) = &f.kind else {
                    return None;
                };
                if vars.contains_key(name) || args.iter().any(|a| a.spread) {
                    return None;
                }
                let id = *self.targets.get(name)?;
                if args.len() != self.analysis.signatures[&id].params.len() {
                    return None;
                }
                let mut lanes: [String; 4] = std::array::from_fn(|_| "0".into());
                for (arg, slot) in args.iter().zip(&mut lanes) {
                    *slot = self.scalar(&arg.expr, vars, inputs, slow)?.number()?;
                }
                let word = self.direct_word(id, "%remaining", &lanes);
                // A boolean or miss returns through the general dispatcher
                // instead of being silently reinterpreted as an integer.
                Integer(self.untag(&word, slow))
            }
            Kind::Block(items) => {
                let (last, prefix) = items.split_last()?;
                let mut locals = vars.clone();
                for item in prefix {
                    let Kind::Let(false, p, x) = &item.kind else {
                        return None;
                    };
                    let Pat::Name(n) = &p.kind else { return None };
                    let value = self.scalar(x, &locals, inputs, slow)?;
                    locals.insert(n.clone(), value);
                }
                self.scalar(last, &locals, inputs, slow)?
            }
            Kind::Unary(op, x) if op == "-" => {
                let a = self.scalar(x, vars, inputs, slow)?.number()?;
                Integer(self.checked("-", "0", &a, slow))
            }
            Kind::Unary(op, x) if op == "!" => {
                let a = self.scalar(x, vars, inputs, slow)?.truth(self);
                let r = self.fresh();
                writeln!(self.current.buf, "  %not{r} = xor i1 {a}, true").unwrap();
                Boolean(format!("%not{r}"))
            }
            // Branch as Santa does. The skipped operand can be a call that
            // searches as far as the whole program.
            Kind::Binary(op, x, y) if op == "&&" || op == "||" => {
                let a = self.scalar(x, vars, inputs, slow)?.truth(self);
                let from = self.current.block;
                let more = self.fresh();
                let end = self.fresh();
                let decided = op == "||";
                let (yes, no) = if decided { (end, more) } else { (more, end) };
                writeln!(self.current.buf, "  br i1 {a}, label %b{yes}, label %b{no}").unwrap();
                self.start(more);
                let b = self.scalar(y, vars, inputs, slow)?.truth(self);
                let other = self.current.block;
                self.current.buf.jump(end);
                self.start(end);
                writeln!(
                    self.current.buf,
                    "  %logical{end} = phi i1 [ {decided}, %b{from} ], [ {b}, %b{other} ]"
                )
                .unwrap();
                Boolean(format!("%logical{end}"))
            }
            Kind::Binary(op, x, y) => {
                if !matches!(
                    op.as_str(),
                    "+" | "-" | "*" | "/" | "%" | "==" | "!=" | "<" | ">" | "<=" | ">="
                ) {
                    return None;
                }
                let a = self.scalar(x, vars, inputs, slow)?;
                let b = self.scalar(y, vars, inputs, slow)?;
                let (a, b) = (a.number()?, b.number()?);
                match op.as_str() {
                    "+" | "-" | "*" => Integer(self.checked(op, &a, &b, slow)),
                    "/" | "%" => Integer(self.division(op, &a, &b, slow)),
                    _ => {
                        let pred = match op.as_str() {
                            "==" => "eq",
                            "!=" => "ne",
                            "<" => "slt",
                            ">" => "sgt",
                            "<=" => "sle",
                            ">=" => "sge",
                            _ => unreachable!(),
                        };
                        Boolean(self.compare(pred, &a, &b))
                    }
                }
            }
            Kind::If(None, cond, yes, Some(no)) => {
                let test = self.scalar(cond, vars, inputs, slow)?.truth(self);
                let left = self.fresh();
                let right = self.fresh();
                let end = self.fresh();
                writeln!(
                    self.current.buf,
                    "  br i1 {test}, label %b{left}, label %b{right}"
                )
                .unwrap();
                self.start(left);
                let a = self.scalar(yes, vars, inputs, slow)?;
                let from = self.current.block;
                self.current.buf.jump(end);
                self.start(right);
                let b = self.scalar(no, vars, inputs, slow)?;
                let other = self.current.block;
                self.current.buf.jump(end);
                self.start(end);
                let (ty, a, b) = match (a, b) {
                    (Integer(a), Integer(b)) => ("i64", a, b),
                    (Boolean(a), Boolean(b)) => ("i1", a, b),
                    _ => return None,
                };
                let r = self.fresh();
                writeln!(
                    self.current.buf,
                    "  %choice{r} = phi {ty} [ {a}, %b{from} ], [ {b}, %b{other} ]"
                )
                .unwrap();
                let name = format!("%choice{r}");
                if ty == "i1" {
                    Boolean(name)
                } else {
                    Integer(name)
                }
            }
            _ => return None,
        })
    }

    // Used by fused stages. Only the supplied lexical scope is visible.
    pub(super) fn scalar_stage(
        &mut self,
        body: &Expr,
        vars: &Vars,
        predicate: bool,
        slow: usize,
    ) -> Option<Reg> {
        let vars = vars
            .iter()
            .map(|(k, v)| (k.clone(), Value::Integer(v.clone())))
            .collect();
        let mut inputs = Inputs {
            layout: ScalarLayout::default(),
            lanes: 0,
            captures: false,
            direct: false,
        };
        let v = self.scalar(body, &vars, &mut inputs, slow)?;
        if predicate {
            Some(v.truth(self))
        } else {
            v.number()
        }
    }

    // Specializations are additional entry points. Their zero return means
    // "use the original function", never a Santa exception.
    pub(super) fn specialize(
        &mut self,
        id: usize,
        params: &[Pattern],
        body: &Expr,
    ) -> Option<String> {
        if params.is_empty() || params.len() > 4 {
            return None;
        }
        let mut inputs = Inputs {
            layout: ScalarLayout::default(),
            lanes: 0,
            captures: true,
            direct: false,
        };
        let mut vars = Locals::new();
        for p in params {
            match &p.kind {
                Pat::List(fields) => {
                    for field in fields {
                        inputs.bind(field, &mut vars)?
                    }
                }
                _ => inputs.bind(p, &mut vars)?,
            }
        }
        let parent = std::mem::take(&mut self.current);
        let slow = self.fresh();
        let value = self.scalar(body, &vars, &mut inputs, slow);
        let Some(value) = value else {
            self.current = parent;
            return None;
        };
        let code = self.finish_scalar(parent, value, slow);
        self.kernels.push((id, code));
        self.data.functions[id].scalar = Some(inputs.layout);
        Some(format!("ptrtoint (ptr @scalar{id} to i64)"))
    }
    fn finish_scalar(&mut self, parent: Builder, value: Value, slow: usize) -> ir::Body {
        let word = match value {
            Value::Integer(n) => self.tagged(&n, slow),
            Value::Boolean(b) => {
                writeln!(self.current.buf, "  %answer = select i1 {b}, i64 3, i64 2").unwrap();
                "%answer".into()
            }
        };
        self.finish_kernel(parent, word, slow)
    }

    // A scalar entry or range chunk returns zero only on a guard miss.
    pub(super) fn finish_kernel(&mut self, parent: Builder, word: Reg, slow: usize) -> ir::Body {
        let done = self.fresh();
        let mut edges = vec![];
        self.edge(done, &mut edges, word);
        self.start(slow);
        self.edge(done, &mut edges, "0".into());
        let result = self.join(done, edges);
        self.current.buf.ret(result);
        std::mem::replace(&mut self.current, parent).buf
    }
}

// Only self and earlier immutable declarations can be referenced without
// rechecking a captured binding inside the native call graph. Later functions
// can still be called at an ordinary site after their actual lookup succeeds.
impl Emitter<'_> {
    pub(super) fn prepare_calls(&mut self, ast: &[Expr]) {
        use analysis::Shape;
        for e in ast {
            let Kind::Let(false, p, x) = &e.kind else {
                continue;
            };
            let (Pat::Name(name), Kind::Lambda(ps, body)) = (&p.kind, &x.kind) else {
                continue;
            };
            let id = p.start;
            if self.analysis.functions.get(name) != Some(&id)
                || ps.is_empty()
                || ps.len() > 3
                || !ps.iter().all(|p| matches!(p.kind, Pat::Name(_)))
            {
                continue;
            }
            let sig = &self.analysis.signatures[&id];
            if !sig
                .params
                .iter()
                .all(|v| matches!(v, Shape::Integer | Shape::Bottom | Shape::Dynamic))
            {
                continue;
            }
            let mut inputs = Inputs {
                layout: ScalarLayout::default(),
                lanes: 0,
                captures: false,
                direct: true,
            };
            let mut vars = Locals::new();
            if !ps.iter().all(|p| inputs.bind(p, &mut vars).is_some()) {
                continue;
            }
            self.targets.insert(name.clone(), id);
            let parent = std::mem::take(&mut self.current);
            let slow = self.fresh();
            let work = self.fresh();
            writeln!(
                self.current.buf,
                "  %exhausted = icmp eq i64 %fuel, 0
  br i1 %exhausted, label %b{slow}, label %b{work}"
            )
            .unwrap();
            self.start(work);
            writeln!(self.current.buf, "  %remaining = sub i64 %fuel, 1").unwrap();
            if let Some(value) = self.scalar(body, &vars, &mut inputs, slow) {
                let code = self.finish_scalar(parent, value, slow);
                self.direct_code.push((id, code));
            } else {
                self.current = parent;
                self.targets.remove(name);
            }
        }
    }
    fn direct_word(&mut self, id: usize, fuel: &str, args: &[String; 4]) -> Reg {
        let r = self.fresh();
        let [a, b, c, d] = args;
        writeln!(
            self.current.buf,
            "  %direct{r} = call i64 @direct{id}(i64 {fuel}, i64 {a}, i64 {b}, i64 {c}, i64 {d})"
        )
        .unwrap();
        format!("%direct{r}")
    }
    pub(super) fn native_call(
        &mut self,
        f: &Expr,
        fun: &str,
        args: &[Reg],
    ) -> Option<(Reg, usize)> {
        let Kind::Name(name) = &f.kind else {
            return None;
        };
        let id = *self.targets.get(name)?;
        if args.len() != self.analysis.signatures[&id].params.len() {
            return None;
        }
        let slow = self.fresh();
        let mut lanes: [String; 4] = std::array::from_fn(|_| "0".into());
        for (slot, word) in lanes.iter_mut().zip(args) {
            *slot = self.untag(word, slow)
        }
        let fuel = self.op("target", f.at, &[fun, &id.to_string()]);
        let n = self.fresh();
        let attempt = self.fresh();
        writeln!(
            self.current.buf,
            "  %none{n} = icmp eq i64 {fuel}, 0
  br i1 %none{n}, label %b{slow}, label %b{attempt}"
        )
        .unwrap();
        self.start(attempt);
        let result = self.direct_word(id, &fuel, &lanes);
        let ok = self.fresh();
        let missed = self.fresh();
        writeln!(
            self.current.buf,
            "  %miss{n} = icmp eq i64 {result}, 0
  br i1 %miss{n}, label %b{missed}, label %b{ok}"
        )
        .unwrap();
        self.start(missed);
        self.op("missed", f.at, &[&id.to_string()]);
        self.current.buf.jump(slow);
        self.start(ok);
        Some((result, slow))
    }
}
