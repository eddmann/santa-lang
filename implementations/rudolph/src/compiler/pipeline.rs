//! Fuse finite integer ranges and guarded List traversals whose callbacks neither observe nor
//! change external state. Every failed guard returns to the original expression
//! so big integers and errors (including callback stack traces) keep santa-lang 2.0 semantics.
use super::*;

#[derive(Clone, Copy)]
enum Stage<'a> {
    Map(&'a Expr),
    Filter(&'a Expr),
    Sum,
    Size,
    Reduce(&'a Expr),
    Count(&'a Expr),
    Find(&'a Expr),
    Fold(&'a Expr, &'a Expr),
    Each(&'a Expr),
}

impl<'a> Stage<'a> {
    // With a pipeline, the last argument comes from its left operand.
    fn call(name: &str, args: &'a [Arg]) -> Option<Self> {
        match (name, args) {
            ("sum", []) => Some(Self::Sum),
            ("size", []) => Some(Self::Size),
            ("reduce", [f]) if !f.spread => Some(Self::Reduce(&f.expr)),
            ("count", [f]) if !f.spread => Some(Self::Count(&f.expr)),
            ("find", [f]) if !f.spread => Some(Self::Find(&f.expr)),
            ("each", [f]) if !f.spread => Some(Self::Each(&f.expr)),
            ("fold", [seed, f]) if !seed.spread && !f.spread => {
                Some(Self::Fold(&seed.expr, &f.expr))
            }
            ("map", [f]) if !f.spread => Some(Self::Map(&f.expr)),
            ("filter", [f]) if !f.spread => Some(Self::Filter(&f.expr)),
            _ => None,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Map(_) => "map",
            Self::Filter(_) => "filter",
            Self::Sum => "sum",
            Self::Size => "size",
            Self::Reduce(_) => "reduce",
            Self::Count(_) => "count",
            Self::Find(_) => "find",
            Self::Each(_) => "each",
            Self::Fold(..) => "fold",
        }
    }
}

fn stages<'a>(e: &'a Expr, out: &mut Vec<Stage<'a>>) -> Option<()> {
    match &e.kind {
        Kind::Binary(op, left, right) if op == ">>" => {
            stages(left, out)?;
            stages(right, out)?;
        }
        Kind::Call(f, args) => {
            let Kind::Name(name) = &f.kind else {
                return None;
            };
            out.push(Stage::call(name, args)?);
        }
        Kind::Name(name) => out.push(Stage::call(name, &[])?),
        _ => return None,
    }
    Some(())
}

// Normalize nested calls, pipelines and compositions to traversal order.
fn source<'a>(e: &'a Expr, out: &mut Vec<Stage<'a>>) -> &'a Expr {
    match &e.kind {
        Kind::Binary(op, left, right) if op == "|>" => {
            let mut suffix = Vec::new();
            if stages(right, &mut suffix).is_none() {
                return e;
            }
            let input = source(left, out);
            out.extend(suffix);
            input
        }
        Kind::Call(fun, args) => {
            let Kind::Name(name) = &fun.kind else {
                return e;
            };
            let Some((input, rest)) = args.split_last() else {
                return e;
            };
            if input.spread {
                return e;
            }
            let Some(stage) = Stage::call(name, rest) else {
                return e;
            };
            let input = source(&input.expr, out);
            out.push(stage);
            input
        }
        _ => e,
    }
}

// An effectful source can be hoisted only along the left spine. For
// nested calls, arguments preceding the input must still run first.
fn first_operand(mut e: &Expr, source: &Expr) -> bool {
    while !std::ptr::eq(e, source) {
        match &e.kind {
            Kind::Binary(op, left, _) if op == "|>" => e = left,
            _ => return false,
        }
    }
    true
}

// The later Santa IR pass streams these producers straight into sum.
// Scanning their materialized output here would defeat that optimization.
fn streaming_producer(e: &Expr) -> bool {
    let callee = match &e.kind {
        Kind::Binary(op, _, rhs) if op == "|>" => match &rhs.kind {
            Kind::Call(f, _) => f,
            _ => rhs,
        },
        Kind::Call(f, _) => f,
        _ => return false,
    };
    matches!(&callee.kind,Kind::Name(n) if matches!(n.as_str(),"flat_map"|"transform"|"filter_map"|"map"|"filter"))
}

impl Emitter<'_> {
    fn projection(
        &mut self,
        callback: &Expr,
        value: &str,
        predicate: bool,
        slow: usize,
    ) -> Option<Reg> {
        match &callback.kind {
            Kind::Lambda(params, body) => {
                let [param] = params.as_slice() else {
                    return None;
                };
                let mut vars = Vars::new();
                match &param.kind {
                    Pat::Name(name) => {
                        vars.insert(name.clone(), value.into());
                    }
                    Pat::Wild => {}
                    _ => return None,
                }
                let body = match &body.kind {
                    Kind::Block(items) if items.len() == 1 => {
                        let only = &items[0];
                        if let Kind::Return(x) = &only.kind {
                            x.as_ref()
                        } else {
                            only
                        }
                    }
                    _ => body.as_ref(),
                };
                if predicate {
                    match &body.kind {
                        Kind::Lit(Literal::Bool(b)) => Some(b.to_string()),
                        Kind::Lit(Literal::Nil) => Some("false".into()),
                        Kind::If(..) | Kind::Block(_) => self.scalar_stage(body, &vars, true, slow),
                        _ => self.condition(body, &vars, slow),
                    }
                } else {
                    self.math(body, &vars, slow)
                }
            }
            Kind::Name(name)
                if matches!(name.as_str(), "id" | "abs" | "signum") && self.clear(name) =>
            {
                let tag = self.fresh();
                if predicate {
                    // For integers all three functions are falsey exactly at zero.
                    writeln!(self.current.buf, "  %pred{tag} = icmp ne i64 {value}, 0").unwrap();
                    return Some(format!("%pred{tag}"));
                }
                if name == "id" {
                    return Some(value.into());
                }
                writeln!(
                    self.current.buf,
                    "  %negative{tag} = icmp slt i64 {value}, 0"
                )
                .unwrap();
                if name == "abs" {
                    let neg = self.checked("-", "0", value, slow);
                    writeln!(
                        self.current.buf,
                        "  %project{tag} = select i1 %negative{tag}, i64 {neg}, i64 {value}"
                    )
                    .unwrap();
                } else {
                    writeln!(
                        self.current.buf,
                        "  %positive{tag} = icmp sgt i64 {value}, 0
  %pos{tag} = zext i1 %positive{tag} to i64
  %project{tag} = select i1 %negative{tag}, i64 -1, i64 %pos{tag}"
                    )
                    .unwrap();
                }
                Some(format!("%project{tag}"))
            }
            Kind::Name(n) if matches!(n.as_str(), "id" | "abs" | "signum") => None,
            _ => self.inline(callback, vec![value.into()], predicate, slow),
        }
    }

    // The number of terms times the sum of the first and last, halved.
    fn range_sum(&mut self, first: &str, last: &str, inclusive: bool, slow: usize) -> Reg {
        let r = self.fresh();
        writeln!(
            self.current.buf,
            "  ; fused range stages=0 sink=sum
  %up{r} = icmp sle i64 {first}, {last}
  %step{r} = select i1 %up{r}, i64 1, i64 -1"
        )
        .unwrap();
        // Both endpoints can fit even when their distance does not. In
        // descending order the difference can also be i64::MIN.
        let step = format!("%step{r}");
        let rise = self.checked("-", last, first, slow);
        let span = self.checked("*", &rise, &step, slow);
        let (count, end) = if inclusive {
            (self.checked("+", &span, "1", slow), last.to_owned())
        } else {
            (span, self.checked("-", last, &step, slow))
        };
        let ends = self.checked("+", first, &end, slow);
        let twice = self.checked("*", &count, &ends, slow);
        writeln!(self.current.buf, "  %half{r} = ashr exact i64 {twice}, 1").unwrap();
        self.tagged(&format!("%half{r}"), slow)
    }

    pub(super) fn pipeline(&mut self, e: &Expr, slow: usize) -> Option<Reg> {
        let mut ops = Vec::new();
        let range = source(e, &mut ops);
        if !ops.iter().all(|stage| self.clear(stage.name())) {
            return None;
        }
        let terminal = ops.pop()?;
        if matches!(terminal, Stage::Map(_) | Stage::Filter(_))
            || !ops
                .iter()
                .all(|stage| matches!(stage, Stage::Map(_) | Stage::Filter(_)))
        {
            return None;
        }
        let list = !matches!(range.kind, Kind::Range(..));
        let reduce = matches!(terminal, Stage::Reduce(_));
        if ops.is_empty()
            && (matches!(terminal, Stage::Size)
                || matches!(terminal, Stage::Sum) && streaming_producer(range))
        {
            return None;
        }
        // Short-circuiting a terminal find must not suppress a late
        // error in an eager producer. Ranges are lazy and may stop early.
        if list
            && (!ops.is_empty() && matches!(terminal, Stage::Find(_))
                || !first_operand(e, range)
                    && (!inert(range)
                        || matches!(terminal,Stage::Fold(seed,_) if !matches!(seed.kind,Kind::Lit(_)))))
        {
            return None;
        }
        let offset = self.current.buf.len();
        let before_scan = self.current.block;
        let entry = self.fresh();
        let source_word = format!("%input{entry}");
        let seed = |c: &mut Self| match terminal {
            Stage::Fold(seed, _) => c.input(seed, slow),
            Stage::Find(_) | Stage::Each(_) => Some("1".into()), // tagged nil
            _ => Some("0".into()),
        };
        // A nested call reads its seed before the bounds of its last argument.
        let early = (!first_operand(e, range)).then(|| seed(self));
        let (first, last, inclusive) = if list {
            self.start(entry);
            let len = self.op("scan", range.at, &[&source_word, "0", "0"]);
            ("0".to_owned(), self.untag(&len, slow), false)
        } else {
            let Kind::Range(lo, Some(hi), inc) = &range.kind else {
                return None;
            };
            (self.input(lo, slow)?, self.input(hi, slow)?, *inc)
        };
        if !list && ops.is_empty() && matches!(terminal, Stage::Sum) {
            return Some(self.range_sum(&first, &last, inclusive, slow));
        }
        let seed = early.unwrap_or_else(|| seed(self))?;
        let mut found = None;
        let mut flags = vec![];
        let origin = self.current.block;
        let head = self.fresh();
        let latch = self.fresh();
        let exit = self.fresh();
        let acc = format!("%acc{head}");
        let index = format!("%iter{head}");
        let sum = format!("%sum{head}");
        let kind = if list { "list" } else { "range" };
        let terminal_name = terminal.name();
        let count = ops.len();
        writeln!(
            self.current.buf,
            "  ; fused {kind} stages={count} sink={terminal_name}
  %up{head} = icmp sle i64 {first}, {last}
  %step{head} = select i1 %up{head}, i64 1, i64 -1
  br label %b{head}"
        )
        .unwrap();
        self.start(head);
        if reduce {
            writeln!(
                self.current.buf,
                "  %seen{head} = phi i1 [ false, %b{origin} ], [ %accepted{head}, %b{latch} ]"
            )
            .unwrap();
        }
        writeln!(
            self.current.buf,
            "  {index} = phi i64 [ {first}, %b{origin} ], [ %next{head}, %b{latch} ]
  {acc} = phi i64 [ {seed}, %b{origin} ], [ {sum}, %b{latch} ]
  %done{head} = icmp eq i64 {index}, {last}"
        )
        .unwrap();
        // Check exclusive ranges before entering the body. Inclusive ranges
        // always process the endpoint, even when a filter skips that item.
        if !inclusive {
            let work = self.fresh();
            writeln!(
                self.current.buf,
                "  br i1 %done{head}, label %b{exit}, label %b{work}"
            )
            .unwrap();
            self.start(work);
        }
        let mut value = if list {
            let word = self.op("scan", range.at, &[&source_word, &index, "1"]);
            self.untag(&word, slow)
        } else {
            index.clone()
        };
        let mut incoming = vec![];
        for op in ops {
            match op {
                Stage::Map(f) => value = self.projection(f, &value, false, slow)?,
                Stage::Filter(f) => {
                    let test = self.projection(f, &value, true, slow)?;
                    let yes = self.fresh();
                    incoming.push(format!("[ {acc}, %b{} ]", self.current.block));
                    if reduce {
                        flags.push(format!("[ %seen{head}, %b{} ]", self.current.block))
                    }
                    writeln!(
                        self.current.buf,
                        "  br i1 {test}, label %b{yes}, label %b{latch}"
                    )
                    .unwrap();
                    self.start(yes);
                }
                _ => unreachable!(),
            }
        }
        let total = match terminal {
            Stage::Sum => self.checked("+", &acc, &value, slow),
            Stage::Size => self.checked("+", &acc, "1", slow),
            Stage::Count(f) => {
                let test = self.projection(f, &value, true, slow)?;
                writeln!(self.current.buf, "  %add{head} = zext i1 {test} to i64").unwrap();
                self.checked("+", &acc, &format!("%add{head}"), slow)
            }
            Stage::Fold(_, f) | Stage::Reduce(f) => {
                let mut edges = vec![];
                let merge = self.fresh();
                if reduce {
                    let combine = self.fresh();
                    edges.push((value.clone(), self.current.block));
                    writeln!(
                        self.current.buf,
                        "  br i1 %seen{head}, label %b{combine}, label %b{merge}"
                    )
                    .unwrap();
                    self.start(combine);
                }
                let next = match &f.kind {
                    Kind::Operator(op) if matches!(op.as_str(), "+" | "-" | "*") => {
                        self.checked(op, &acc, &value, slow)
                    }
                    Kind::Operator(op) if matches!(op.as_str(), "/" | "%") => {
                        self.division(op, &acc, &value, slow)
                    }
                    _ => self.inline(f, vec![acc.clone(), value.clone()], false, slow)?,
                };
                if reduce {
                    self.edge(merge, &mut edges, next);
                    self.join(merge, edges)
                } else {
                    next
                }
            }
            Stage::Find(f) => {
                let test = self.projection(f, &value, true, slow)?;
                let hit = self.fresh();
                let miss = self.fresh();
                writeln!(
                    self.current.buf,
                    "  br i1 {test}, label %b{hit}, label %b{miss}"
                )
                .unwrap();
                self.start(hit);
                let word = self.tagged(&value, slow);
                writeln!(self.current.buf, "  br label %b{exit}").unwrap();
                found = Some((word, self.current.block));
                self.start(miss);
                acc.clone()
            }
            Stage::Each(f) => {
                // Only checked, effect-free arithmetic can be replayed.
                self.projection(f, &value, false, slow)?;
                acc.clone()
            }
            _ => unreachable!(),
        };
        incoming.push(format!("[ {total}, %b{} ]", self.current.block));
        if reduce {
            flags.push(format!("[ true, %b{} ]", self.current.block))
        }
        writeln!(self.current.buf, "  br label %b{latch}").unwrap();
        self.start(latch);
        if reduce {
            writeln!(
                self.current.buf,
                "  %accepted{head} = phi i1 {}",
                flags.join(", ")
            )
            .unwrap();
        }
        writeln!(
            self.current.buf,
            "  {sum} = phi i64 {}
  %next{head} = add i64 {index}, %step{head}",
            incoming.join(", ")
        )
        .unwrap();
        if inclusive {
            writeln!(
                self.current.buf,
                "  br i1 %done{head}, label %b{exit}, label %b{head}"
            )
            .unwrap();
        } else {
            writeln!(self.current.buf, "  br label %b{head}").unwrap();
        }
        let (result, predecessor) = if inclusive { (sum, latch) } else { (acc, head) };
        let answer = if let Some(hit) = found {
            self.join(exit, vec![hit, (result, predecessor)])
        } else {
            self.start(exit);
            if reduce {
                let flag = if inclusive { "accepted" } else { "seen" };
                let ok = self.fresh();
                writeln!(
                    self.current.buf,
                    "  br i1 %{flag}{head}, label %b{ok}, label %b{slow}"
                )
                .unwrap();
                self.start(ok);
            }
            if matches!(terminal, Stage::Each(_)) {
                result
            } else {
                self.tagged(&result, slow)
            }
        };
        if list {
            // Commit the source only after all stages have proved eligible.
            // A failed representation guard reuses the same input handle.
            let end = self.current.block;
            let body = self.current.buf.split(offset);
            self.current.block = before_scan;
            let word = self.expr(range, false);
            self.evaluated.push((range, word.clone()));
            writeln!(self.current.buf, "  {source_word} = add i64 {word}, 0").unwrap();
            self.current.buf.jump(entry);
            self.current.buf.append(body);
            self.current.block = end;
        }
        Some(answer)
    }
}
