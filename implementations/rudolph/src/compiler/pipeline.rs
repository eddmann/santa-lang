//! Fuse finite integer ranges and guarded List traversals whose callbacks neither observe nor
//! change external state. Every failed guard returns to the original expression
//! so big integers and errors (including callback stack traces) keep santa-lang 2.0 semantics.
use super::*;

#[derive(Clone, Copy)]
enum Stage<'a> {
    By(&'a Expr),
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
            ("by", [n]) if !n.spread => Some(Self::By(&n.expr)),
            ("map", [f]) if !f.spread => Some(Self::Map(&f.expr)),
            ("filter", [f]) if !f.spread => Some(Self::Filter(&f.expr)),
            _ => None,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::By(_) => "by",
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

enum Traversal<'a> {
    List {
        word: &'a str,
        at: usize,
        length: Reg,
    },
    Range {
        first: Reg,
        last: Reg,
        inclusive: bool,
    },
    Chunk {
        step: Reg,
    },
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

    fn fixed_bounds(&self, lo: &Expr, hi: &Expr) -> Option<(i64, i64)> {
        let known = |e| self.integer(e)?.parse::<i64>().ok();
        Some((known(lo)?, known(hi)?))
    }

    fn outline(&self, range: &Expr, ops: &[Stage], terminal: Stage) -> bool {
        // Only the syntactic + operator is known to be associative over
        // these checked Integers. Recognising a user fold by name could
        // change effects, grouping, control transfers or Decimal rounding.
        match terminal {
            Stage::Sum | Stage::Size | Stage::Count(_) => (),
            Stage::Fold(seed, f)
                if matches!(&f.kind, Kind::Operator(op) if op == "+")
                    && self.integer(seed).is_some() =>
            {
                ()
            }
            Stage::Reduce(f) if matches!(&f.kind, Kind::Operator(op) if op == "+") => (),
            _ => return false,
        }
        match &range.kind {
            // Signed steps and by require the runtime's endpoint alignment.
            Kind::Call(f, _) => matches!(&f.kind, Kind::Name(n) if n == "range" && self.clear(n)),
            Kind::Range(lo, Some(hi), inc) => {
                if matches!(ops.first(), Some(Stage::By(_))) {
                    return true;
                }
                // Bare sums and sizes already have closed forms. Keep short
                // static loops in the caller, avoiding an extra dispatch.
                if ops.is_empty() && matches!(terminal, Stage::Sum | Stage::Size) {
                    return false;
                }
                match self.fixed_bounds(lo, hi) {
                    Some((a, b)) => a.abs_diff(b) >= (RANGE_THRESHOLD - usize::from(*inc)) as u64,
                    _ => true,
                }
            }
            _ => false,
        }
    }

    // An isolated builder is the effect and dependency check. Projections
    // can only use the induction variable, their own scalar locals and
    // immutable compile-time facts. A rejected expression discards the whole
    // kernel. No frame, closure, collection or GC pointer crosses this ABI.
    fn range_kernel(&mut self, step: Reg, ops: &[Stage], terminal: Stage) -> Option<usize> {
        let parent = std::mem::take(&mut self.current);
        let slow = self.fresh();
        let result = self.traversal(Traversal::Chunk { step }, ops, terminal, "0".into(), slow);
        let Some(word) = result else {
            self.current = parent;
            return None;
        };
        let code = self.finish_kernel(parent, word, slow);
        let id = self.ranges.len();
        self.ranges.push(code);
        Some(id)
    }

    // Only complete, associative integer reductions can combine independent
    // chunks. A syntax range is exclusive or inclusive, in either direction.
    // The library's range(a,b,step) has an inclusive (possibly unaligned)
    // bound. The runtime validates its direction and aligns the last item.
    fn parallel_range(
        &mut self,
        range: &Expr,
        ops: &[Stage],
        terminal: Stage,
        slow: usize,
    ) -> Option<Reg> {
        let (first, last, inclusive, stride, ops) = match &range.kind {
            Kind::Range(lo, Some(hi), inc) => {
                // Only a leading by with a constant positive stride can skip
                // terms without suppressing callback errors or moving reads.
                let (stride, ops) = match ops {
                    [Stage::By(n), rest @ ..] => (self.integer(n)?.parse::<i64>().ok()?, rest),
                    _ => (1, ops),
                };
                if stride <= 0 {
                    return None;
                }
                let first = self.input(lo, slow)?;
                let last = self.input(hi, slow)?;
                let step = if let Some((a, b)) = self.fixed_bounds(lo, hi) {
                    if a <= b { stride } else { -stride }.to_string()
                } else {
                    let r = self.fresh();
                    writeln!(
                        self.current.buf,
                        "  %up{r} = icmp sle i64 {first}, {last}
  %stride{r} = select i1 %up{r}, i64 {stride}, i64 -{stride}"
                    )
                    .unwrap();
                    format!("%stride{r}")
                };
                (first, last, *inc, step, ops)
            }
            Kind::Call(_, args) => {
                let [a, b, step] = args.as_slice() else {
                    return None;
                };
                if a.spread || b.spread || step.spread {
                    return None;
                }
                (
                    self.input(&a.expr, slow)?,
                    self.input(&b.expr, slow)?,
                    true,
                    self.input(&step.expr, slow)?,
                    ops,
                )
            }
            _ => return None,
        };
        if !ops
            .iter()
            .all(|op| matches!(op, Stage::Map(_) | Stage::Filter(_)))
        {
            return None;
        }
        // Keep a fixed induction stride visible to LLVM when known. A
        // dynamic operand belongs to the caller and travels via the ABI.
        let step = if stride.starts_with('%') {
            "%step".into()
        } else {
            stride.clone()
        };
        let kernel = self.range_kernel(step, ops, terminal)?;
        let r = self.fresh();
        let mut edges = vec![];
        let end = self.fresh();
        let last = if inclusive {
            last
        } else {
            // Convert to an inclusive bound by one unit, not by the stride.
            // For unequal endpoints the adjustment towards first cannot wrap.
            let work = self.fresh();
            // A reduction has no identity on an empty input. Its normal
            // path raises Empty at the original call site. A chunk whose
            // filter rejects every term similarly asks for serial replay.
            let empty = if matches!(terminal, Stage::Reduce(_)) {
                slow
            } else {
                edges.push(("-9223372036854775808".into(), self.current.block));
                end
            };
            writeln!(
                self.current.buf,
                "  %empty{r} = icmp eq i64 {first}, {last}
  br i1 %empty{r}, label %b{empty}, label %b{work}"
            )
            .unwrap();
            self.start(work);
            writeln!(
                self.current.buf,
                "  %ascending{r} = icmp sgt i64 {stride}, 0
  %delta{r} = select i1 %ascending{r}, i64 -1, i64 1
  %bound{r} = add i64 {last}, %delta{r}"
            )
            .unwrap();
            format!("%bound{r}")
        };
        writeln!(self.current.buf,
            "  %total{r} = call i64 @st_parallel_range(i64 {first}, i64 {last}, i64 {stride}, ptr @chunk{kernel})
  %miss{r} = icmp eq i64 %total{r}, 0").unwrap();
        self.guard(&format!("%miss{r}"), slow);
        let mut word = format!("%total{r}");
        if !edges.is_empty() {
            self.edge(end, &mut edges, word);
            word = self.join(end, edges);
        }
        if let Stage::Fold(seed, _) = terminal {
            // Each chunk starts at zero. Include the seed exactly once,
            // even when every item was filtered out.
            let seed = self.integer(seed)?;
            let total = self.untag(&word, slow);
            let result = self.checked("+", &seed, &total, slow);
            word = self.tagged(&result, slow);
        }
        Some(word)
    }

    pub(super) fn pipeline(&mut self, e: &Expr, slow: usize) -> Option<Reg> {
        let mut ops = Vec::new();
        let range = source(e, &mut ops);
        if !ops.iter().all(|stage| self.clear(stage.name())) {
            return None;
        }
        let terminal = ops.pop()?;
        if self.outline(range, &ops, terminal) {
            return self.parallel_range(range, &ops, terminal, slow);
        }
        if matches!(terminal, Stage::By(_) | Stage::Map(_) | Stage::Filter(_))
            || !ops
                .iter()
                .all(|stage| matches!(stage, Stage::Map(_) | Stage::Filter(_)))
        {
            return None;
        }
        let list = !matches!(range.kind, Kind::Range(..));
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
        let source = if list {
            self.start(entry);
            let len = self.op("scan", range.at, &[&source_word, "0", "0"]);
            Traversal::List {
                word: &source_word,
                at: range.at,
                length: self.untag(&len, slow),
            }
        } else {
            let Kind::Range(lo, Some(hi), inclusive) = &range.kind else {
                return None;
            };
            let first = self.input(lo, slow)?;
            let last = self.input(hi, slow)?;
            if ops.is_empty() && matches!(terminal, Stage::Sum) {
                return Some(self.range_sum(&first, &last, *inclusive, slow));
            }
            Traversal::Range {
                first,
                last,
                inclusive: *inclusive,
            }
        };
        let seed = early.unwrap_or_else(|| seed(self))?;
        let answer = self.traversal(source, &ops, terminal, seed, slow)?;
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

    fn traversal(
        &mut self,
        source: Traversal,
        ops: &[Stage],
        terminal: Stage,
        seed: Reg,
        slow: usize,
    ) -> Option<Reg> {
        let reduce = matches!(terminal, Stage::Reduce(_));
        let (first, last, inclusive, list, step) = match source {
            Traversal::List { word, at, length } => {
                ("0".into(), length, false, Some((word, at)), None)
            }
            Traversal::Range {
                first,
                last,
                inclusive,
            } => (first, last, inclusive, None, None),
            Traversal::Chunk { step } => ("%first".into(), "%last".into(), true, None, Some(step)),
        };
        let count_chunk = step.is_some() && matches!(terminal, Stage::Count(_) | Stage::Size);
        let mut found = None;
        let mut flags = vec![];
        let origin = self.current.block;
        let head = self.fresh();
        let latch = self.fresh();
        let exit = self.fresh();
        let acc = format!("%acc{head}");
        let index = format!("%iter{head}");
        let sum = format!("%sum{head}");
        let kind = if list.is_some() { "list" } else { "range" };
        let terminal_name = terminal.name();
        let count = ops.len();
        writeln!(
            self.current.buf,
            "  ; fused {kind} stages={count} sink={terminal_name}"
        )
        .unwrap();
        let step = if let Some(step) = step {
            step
        } else {
            writeln!(
                self.current.buf,
                "  %up{head} = icmp sle i64 {first}, {last}
  %step{head} = select i1 %up{head}, i64 1, i64 -1"
            )
            .unwrap();
            format!("%step{head}")
        };
        self.current.buf.jump(head);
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
        let mut value = if let Some((word, at)) = list {
            let word = self.op("scan", at, &[word, &index, "1"]);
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
            Stage::Size | Stage::Count(_) => {
                let delta = if let Stage::Count(f) = terminal {
                    let test = self.projection(f, &value, true, slow)?;
                    writeln!(self.current.buf, "  %add{head} = zext i1 {test} to i64").unwrap();
                    format!("%add{head}")
                } else {
                    "1".into()
                };
                if count_chunk {
                    // At most one per term. The runtime checks that the
                    // inclusive length fits u64 before entering the kernel.
                    writeln!(
                        self.current.buf,
                        "  %items{head} = add nuw i64 {acc}, {delta}"
                    )
                    .unwrap();
                    format!("%items{head}")
                } else {
                    self.checked("+", &acc, &delta, slow)
                }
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
  %next{head} = add i64 {index}, {step}",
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
            if count_chunk {
                // An unsigned counter above i64::MAX must never be tagged
                // as a negative integer.
                writeln!(self.current.buf, "  %huge{head} = icmp slt i64 {result}, 0").unwrap();
                self.guard(&format!("%huge{head}"), slow);
            }
            if matches!(terminal, Stage::Each(_)) {
                result
            } else {
                self.tagged(&result, slow)
            }
        };
        Some(answer)
    }
}
