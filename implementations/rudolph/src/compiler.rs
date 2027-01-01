//! Lower expressions into Santa IR, then LLVM basic blocks. Values are opaque handles owned
//! by the active call frame. Each checked runtime call returns zero on a
//! non-local transfer, so LLVM branches straight to the common unwind exit.
use crate::{parse::*, schema::*};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    path::Path,
};
#[path = "compiler/analysis.rs"]
mod analysis;
#[path = "compiler/edits.rs"]
mod edits;
#[path = "compiler/fast.rs"]
mod fast;
#[path = "compiler/imports.rs"]
mod imports;
#[path = "compiler/ir.rs"]
mod ir;
#[path = "compiler/known.rs"]
mod known;
#[path = "compiler/parameters.rs"]
mod parameters;
#[path = "compiler/pipeline.rs"]
mod pipeline;
#[path = "compiler/scalar.rs"]
mod scalar;
type Vars = BTreeMap<String, Reg>;

#[derive(Default)]
pub(crate) struct Options<'a> {
    pub library: bool,
    pub core: bool,
    pub optimize: bool,
    // A one-shot solution validates tests but omits machine code for assertions.
    pub solve_only: bool,
    pub dump: Option<&'a mut String>,
    /// Receives the text of each import by the path in its diagnostics.
    pub imports: Option<&'a mut Vec<(String, String)>>,
    /// Embed the sources, with the name of the entry if it has one.
    pub embed: Option<Option<String>>,
}

pub fn compile(source: &str, library: bool, core: bool) -> Result<String, ParseError> {
    let options = Options {
        library,
        core,
        ..Options::default()
    };
    lower(source, options, None, &mut |_| None)
}

#[allow(dead_code)] // The build script only needs the general emitter.
pub fn standalone(source: &str) -> Result<String, ParseError> {
    let options = Options {
        optimize: true,
        ..Options::default()
    };
    lower(source, options, None, &mut |_| None)
}

#[allow(dead_code)]
pub fn listing(source: &str, dump: &mut String) -> Result<String, ParseError> {
    let options = Options {
        optimize: true,
        dump: Some(dump),
        ..Options::default()
    };
    lower(source, options, None, &mut |_| None)
}

/// Compile named source with a host-supplied dependency reader.
#[allow(dead_code)]
pub fn compile_with_resolver(
    source: &str,
    entry: &Path,
    core: bool,
    mut read: impl FnMut(&Path) -> Option<Vec<u8>>,
) -> Result<String, ParseError> {
    let options = Options {
        core,
        ..Options::default()
    };
    lower(source, options, Some(entry), &mut read)
}

pub(crate) fn lower(
    source: &str,
    options: Options,
    entry: Option<&Path>,
    read: &mut dyn FnMut(&Path) -> Option<Vec<u8>>,
) -> Result<String, ParseError> {
    let Options {
        library,
        core,
        optimize,
        solve_only,
        mut dump,
        imports: texts,
        embed,
    } = options;
    let (ast, imports) = parse_unit(source, 0)?;
    let positions = Positions::new(source);
    let mut c = Emitter {
        positions: &positions,
        data: Data {
            library,
            ..Data::default()
        },
        ..Default::default()
    };
    parameters::Plan::scan(&ast, &mut c, core || library)?;
    let mut linker = imports::Linker::new(entry, source.len(), positions.count(), read);
    let linked = linker.resolve(&mut c, entry, imports, 0);
    let files = linker.texts;
    if let (Ok(()), Some(name)) = (&linked, embed) {
        c.data.entry = name;
        c.data.texts = vec![source.to_owned()];
        c.data
            .texts
            .extend(files.iter().map(|(_, text)| text.clone()));
    }
    if let Some(texts) = texts {
        *texts = files;
    }
    linked?;
    let first_entry_body = c.code.len();
    if optimize {
        c.optimized = true;
        c.solve_only = solve_only;
        c.analysis = analysis::Analysis::infer(&ast, &c.repeated);
        c.prepare_calls(&ast);
        if let Some(s) = dump.as_deref_mut() {
            c.analysis.describe(s);
        }
    }
    c.data.root = c.unit(&ast);
    let prefix = if library { "santa_std" } else { "santa" };
    let mut ir = String::from("; santa-lang 2.0 native module\n");
    for op in ["sadd", "ssub", "smul"] {
        writeln!(
            ir,
            "declare {{i63,i1}} @llvm.{op}.with.overflow.i63(i63,i63)"
        )
        .unwrap();
    }
    if optimize {
        for op in ["sadd", "ssub", "smul"] {
            writeln!(
                ir,
                "declare {{i64,i1}} @llvm.{op}.with.overflow.i64(i64,i64)"
            )
            .unwrap();
        }
    }
    if !c.ranges.is_empty() {
        ir.push_str("declare i64 @st_parallel_range(i64, i64, i64, ptr)\n");
    }
    let mut imports = BTreeSet::new();
    let mut bodies = String::new();
    for body in &mut c.code[first_entry_body..] {
        if optimize {
            body.optimize(&c.shadows)
        }
    }
    let code = c.code.into_iter().enumerate();
    for (kind, id, body) in code
        .map(|(id, body)| ("body", id, body))
        .chain(
            c.ranges
                .into_iter()
                .enumerate()
                .map(|(id, body)| ("chunk", id, body)),
        )
        .chain(c.kernels.into_iter().map(|(id, body)| ("scalar", id, body)))
        .chain(
            c.direct_code
                .into_iter()
                .map(|(id, body)| ("direct", id, body)),
        )
    {
        let text = body.emit(id, kind, &mut imports, dump.as_deref_mut());
        // Without optimisation LLVM keeps every value in a stack slot.
        let frame = 256 + 8 * text.matches(" = ").count();
        c.data.frame = c.data.frame.max(frame);
        bodies.push_str(&text);
    }
    for name in imports {
        let args = ", i64".repeat(1 + arity(name));
        writeln!(ir, "declare i64 @st_{name}(ptr{args})").unwrap();
    }
    let json = serde_json::to_vec(&c.data).unwrap();
    write!(
        ir,
        "@{prefix}_data = constant [{} x i8] c\"",
        json.len() + 1
    )
    .unwrap();
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    ir.reserve(json.len() * 3 + bodies.len());
    for &b in &json {
        ir.push('\\');
        ir.push(HEX[(b >> 4) as usize] as char);
        ir.push(HEX[(b & 15) as usize] as char);
    }
    ir.push_str("\\00\"\n");
    write!(
        ir,
        "@{prefix}_code = constant [{} x ptr] [",
        c.data.functions.len()
    )
    .unwrap();
    for i in 0..c.data.functions.len() {
        if i > 0 {
            ir.push_str(", ")
        }
        write!(ir, "ptr @body{i}").unwrap();
    }
    ir.push_str("]\n");
    ir.push_str(&bodies);
    Ok(ir)
}

// Track only line boundaries and extra bytes of non-ASCII scalars.
// Multiple passes can query sites in any order without rescanning prefixes.
#[derive(Default)]
struct Positions {
    base: usize,
    // Lines of the files linked earlier, which make a site identify its file.
    above: usize,
    lines: Vec<usize>,
    extra: Vec<usize>,
}
impl Positions {
    fn new(source: &str) -> Self {
        let mut out = Self::default();
        let mut cr = false;
        let mut bom = true;
        for (i, c) in source.char_indices() {
            bom &= c == '\u{feff}';
            if c == '\r' || (c == '\n' && !cr) {
                out.lines.push(i + 1)
            }
            if c == '\n' && cr {
                *out.lines.last_mut().unwrap() = i + 1
            }
            cr = c == '\r';
            out.extra.extend(i + usize::from(!bom)..i + c.len_utf8());
        }
        out
    }
    fn count(&self) -> usize {
        self.lines.len() + 1
    }
    fn site(&self, at: usize) -> Site {
        // Synthetic body, item and list instructions use offset zero in every file.
        let at = at.saturating_sub(self.base);
        let n = self.lines.partition_point(|&p| p <= at);
        let start = if n == 0 { 0 } else { self.lines[n - 1] };
        let extra =
            self.extra.partition_point(|&p| p < at) - self.extra.partition_point(|&p| p < start);
        (((self.above + n) as u64 + 1) << 32) | ((at - start - extra + 1) as u64)
    }
}
impl Default for &Positions {
    fn default() -> Self {
        static EMPTY: Positions = Positions {
            base: 0,
            above: 0,
            lines: Vec::new(),
            extra: Vec::new(),
        };
        &EMPTY
    }
}
#[derive(Default)]
struct Emitter<'s> {
    modules: BTreeMap<String, usize>,
    positions: &'s Positions,
    data: Data,
    code: Vec<ir::Body>,
    kernels: Vec<(usize, ir::Body)>,
    ranges: Vec<ir::Body>,
    analysis: analysis::Analysis,
    targets: BTreeMap<String, usize>,
    direct_code: Vec<(usize, ir::Body)>,
    current: Builder,
    optimized: bool,
    solve_only: bool,
    shadows: BTreeSet<String>,
    repeated: BTreeSet<String>,
    bindings: Vec<(String, known::Binding)>,
    inline_scope: Option<usize>,
    direct: Option<String>,
    // During slow-path emission the input expression is already evaluated.
    // Keys are used for identity only, within this recursive traversal.
    evaluated: Vec<(*const Expr, Reg)>,
}
#[derive(Default)]
struct Builder {
    buf: ir::Body,
    next: usize,
    block: usize,
    lambda: bool,
    transfers: bool,
    pipeline: bool,
    parameters: Vars,
    mutable: Vars,
    plan: parameters::Plan,
    slots: Vec<String>,
}
fn arity(name: &str) -> usize {
    match name {
        "call3" | "transfer3" => 4,
        "assoc3" | "assoc_word" => 5,
        "fuse" => 6,
        _ => 3,
    }
}
type Reg = String;
type Edges = Vec<(Reg, usize)>;
fn binding_names(p: &Pattern, names: &mut Vec<String>) {
    match &p.kind {
        Pat::Name(x) | Pat::Rest(Some(x)) => names.push(x.clone()),
        Pat::List(xs) => {
            for x in xs {
                binding_names(x, names)
            }
        }
        Pat::Tag(_, x) => binding_names(x, names),
        Pat::Dict(xs, r) => {
            for (_, x) in xs {
                binding_names(x, names)
            }
            if let Some(x) = r {
                binding_names(x, names)
            }
        }
        _ => {}
    }
}
// These operands have no calls, spreads or bindings. Evaluating one cannot
// change a writable cell between its validation and a read-modify-write.
fn inert(e: &Expr) -> bool {
    match &e.kind {
        Kind::Name(_) | Kind::Lit(_) => true,
        Kind::List(xs) | Kind::Set(xs) => xs.iter().all(|a| !a.spread && inert(&a.expr)),
        Kind::Dict(xs) => xs.iter().all(|(k, v)| inert(k) && inert(v)),
        _ => false,
    }
}
fn candidate(p: &Pattern, e: &Expr) -> u64 {
    if !matches!(p.kind, Pat::Name(_)) {
        return 0;
    }
    match &e.kind {
        Kind::Lambda(..) => 1,
        Kind::Call(f, xs)
            if matches!(&f.kind,Kind::Name(s) if s=="memoize")
                && xs.len() == 1
                && !xs[0].spread
                && matches!(xs[0].expr.kind, Kind::Lambda(..)) =>
        {
            2
        }
        _ => 0,
    }
}
impl Emitter<'_> {
    // Plan::scan already validated every suite, including omitted tests.
    fn unit(&mut self, body: &[Expr]) -> Unit {
        let mut unit = Unit::default();
        let mut ordinary = vec![];
        for e in body {
            let Kind::Section(attr, name, suite) = &e.kind else {
                ordinary.push(e.clone());
                continue;
            };
            if name == "test" {
                if !self.solve_only {
                    let Kind::Block(items) = &suite.kind else {
                        unreachable!()
                    };
                    let mut t = self.unit(items);
                    t.slow = attr.is_some();
                    self.data.tests.push(t);
                }
                continue;
            }
            let slot = match name.as_str() {
                "input" => &mut unit.input,
                "part_one" => &mut unit.parts[0],
                "part_two" => &mut unit.parts[1],
                _ => unreachable!(),
            };
            *slot = Some(self.function(None, |c| c.expr(suite, false)));
        }
        unit.setup = self.function(None, |c| c.body(&ordinary, false));
        unit
    }
    fn function(&mut self, desc: Option<Function>, emit: impl FnOnce(&mut Self) -> Reg) -> usize {
        let id = self.code.len();
        self.code.push(ir::Body::default());
        let parent = std::mem::replace(
            &mut self.current,
            Builder {
                lambda: desc.is_some(),
                ..Builder::default()
            },
        );
        self.data.functions.push(desc.unwrap_or_default());
        let value = emit(self);
        self.current.buf.ret(value);
        let desc = &mut self.data.functions[id];
        if self.optimized && !self.current.pipeline {
            desc.row_cost = self.current.buf.row_cost();
        }
        desc.flat = self.current.plan.indexed && !self.current.transfers;
        desc.direct_each = self.current.plan.indexed
            && !self.current.transfers
            && matches!(
                desc.params.as_slice(),
                [(
                    Pattern {
                        kind: Pat::Name(_) | Pat::Wild,
                        ..
                    },
                    _
                )]
            );
        self.data.functions[id].slots = std::mem::take(&mut self.current.slots);
        self.code[id] = std::mem::replace(&mut self.current, parent).buf;
        id
    }
    fn fresh(&mut self) -> usize {
        self.current.next += 1;
        self.current.next
    }
    fn start(&mut self, b: usize) {
        self.current.buf.label(b);
        self.current.block = b
    }
    fn edge(&mut self, end: usize, edges: &mut Edges, value: Reg) {
        edges.push((value, self.current.block));
        self.current.buf.jump(end)
    }
    fn join(&mut self, end: usize, edges: Edges) -> Reg {
        self.start(end);
        let r = self.fresh();
        self.current.buf.phi(r, edges);
        format!("%r{r}")
    }
    fn branch_false(&mut self, value: &str, no: usize) {
        let yes = self.fresh();
        self.current.buf.branch(value, yes, no);
        self.start(yes)
    }
    fn op(&mut self, op: &'static str, at: usize, args: &[&str]) -> Reg {
        self.current.transfers |= matches!(op, "tail" | "transfer" | "transfer3");
        let r = self.fresh();
        let pos = if self.data.library {
            0
        } else {
            self.positions.site(at)
        };
        let binding = match op {
            "lookup" => self
                .data
                .names
                .get(args[0].parse::<usize>().unwrap())
                .cloned(),
            "capture" => self
                .current
                .slots
                .get(args[0].parse::<usize>().unwrap())
                .cloned(),
            _ => None,
        };
        self.current.buf.checked(r, op, pos, args, binding);
        self.current.block = r;
        format!("%r{r}")
    }
    fn name(&mut self, s: &str) -> String {
        let n = self.data.names.len();
        self.data.names.push(s.to_owned());
        n.to_string()
    }
    // A subpattern can reject a binding or force a lazy callback. Hidden
    // library frames keep the caller's site rather than an internal location.
    fn binding_sites(&mut self, p: &Pattern) {
        if self.data.library {
            return;
        }
        match &p.kind {
            Pat::Tag(_, child) => self.binding_sites(child),
            Pat::List(items) => {
                for child in items {
                    self.binding_sites(child);
                }
            }
            Pat::Dict(fields, _) => {
                for (_, child) in fields {
                    self.binding_sites(child);
                }
            }
            _ => return,
        }
        self.data
            .binding_sites
            .insert(p.start, self.positions.site(p.start));
    }
    fn pat(&mut self, p: &Pattern) -> String {
        let n = self.data.patterns.len();
        self.data.patterns.push(p.clone());
        n.to_string()
    }
    fn body(&mut self, items: &[Expr], tail: bool) -> Reg {
        let id = self.data.bodies.len();
        let mut ds = Vec::new();
        for (item, e) in items.iter().enumerate() {
            if let Kind::Let(m, p, x) = &e.kind {
                let mut names = Vec::new();
                binding_names(p, &mut names);
                ds.push(Declaration {
                    names,
                    item,
                    mutable: *m,
                    candidate: candidate(p, x) != 0,
                })
            }
        }
        self.data.bodies.push(ds);
        self.op("body", 0, &[&id.to_string()]);
        let mut v = "1".to_string();
        let base = self.bindings.len();
        for (i, e) in items.iter().enumerate() {
            if i != 0 {
                self.op("item", 0, &[&i.to_string()]);
            }
            v = if let Kind::Let(m, p, x) = &e.kind {
                let value = if self.current.plan.locals.contains(&p.start) {
                    // Keep this binder visible to the file-wide shadow check.
                    self.pat(p);
                    let Pat::Name(name) = &p.kind else {
                        unreachable!()
                    };
                    let value = self.expr(x, false);
                    let reg = if *m {
                        self.op("local", p.start, &[&value])
                    } else if self.optimized && self.current.plan.linear.contains(name) {
                        self.op("keep", p.start, &[&value, "1"])
                    } else {
                        self.op("keep", p.start, &[&value])
                    };
                    if *m {
                        self.current.mutable.insert(name.clone(), reg.clone());
                    } else {
                        self.current.parameters.insert(name.clone(), reg.clone());
                    }
                    reg
                } else {
                    self.declaration(*m, p, x, true)
                };
                if self.optimized && !m {
                    self.remember(p, x);
                }
                value
            } else {
                self.expr(e, tail && i + 1 == items.len())
            };
        }
        self.bindings.truncate(base);
        v
    }
    fn declaration(&mut self, m: bool, p: &Pattern, x: &Expr, direct: bool) -> Reg {
        self.binding_sites(p);
        let i = self.pat(p);
        let k = candidate(p, x);
        if k != 0 {
            let flags = k + if m { 4 } else { 0 } + if direct { 8 } else { 0 };
            self.op("reserve", p.start, &[&i, &flags.to_string()]);
        }
        if self.optimized && !m && k == 1 {
            if let Pat::Name(name) = &p.kind {
                self.direct = Some(name.clone());
            }
        }
        let v = self.expr(x, false);
        self.op(
            "bind",
            p.start,
            &[
                &i,
                &v,
                &((m as u8) + if k != 0 { 2 } else { 0 }).to_string(),
            ],
        )
    }
    // Restrict ownership transfers to operands that are consumed by
    // value. Borrowed scans and speculative guards retain the same input.
    fn consume(&mut self, e: &Expr) -> Reg {
        let value = self.expr(e, false);
        if let Kind::Name(n) = &e.kind {
            if self.optimized
                && self.current.plan.linear.contains(n)
                && self.current.parameters.get(n) == Some(&value)
            {
                return self.op("take", e.at, &[&value]);
            }
        }
        value
    }
    fn three(&mut self, args: &[Arg]) -> [Reg; 3] {
        std::array::from_fn(|i| self.consume(&args[i].expr))
    }
    fn items(&mut self, args: &[Arg], set: bool) -> Reg {
        let out = self.op(if set { "set" } else { "list" }, 0, &[]);
        for a in args {
            let v = self.expr(&a.expr, false);
            self.op(
                if a.spread { "spread" } else { "push" },
                a.start,
                &[&out, &v],
            );
        }
        out
    }
    fn lookup(&mut self, name: &str, at: usize) -> Reg {
        if let Some(v) = self.current.parameters.get(name) {
            return v.clone();
        }
        if let Some(slot) = self.current.mutable.get(name).cloned() {
            return self.op("read_local", at, &[&slot]);
        }
        self.access(name, at, false)
    }
    fn access(&mut self, name: &str, at: usize, write: bool) -> Reg {
        // Retain name metadata for enclosing closures and speculative passes.
        let i = self.name(name);
        if self.current.plan.capture(name) {
            let slots = &mut self.current.slots;
            let k = slots.iter().position(|s| s == name).unwrap_or_else(|| {
                slots.push(name.into());
                slots.len() - 1
            });
            return self.op(
                if write { "location" } else { "capture" },
                at,
                &[&k.to_string()],
            );
        }
        self.op(if write { "writable" } else { "lookup" }, at, &[&i])
    }
    fn short_call(&mut self, at: usize, f: &str, a: &str, b: &str, tail: bool) -> Reg {
        self.op(if tail { "transfer" } else { "call" }, at, &[f, a, b])
    }
    /// Full-width language integers on overflow, no rounding, no
    /// re-evaluation. In the common case no runtime calls or allocation
    /// intervene between arithmetic instructions.
    fn operator(&mut self, op: &str, at: usize, a: &str, b: &str) -> Reg {
        if matches!(op, "==" | "!=") && (a == "1" || b == "1") {
            let r = self.fresh();
            let pred = if op == "==" { "eq" } else { "ne" };
            writeln!(self.current.buf,"  %equal{r} = icmp {pred} i64 {a}, {b}\n  %r{r} = select i1 %equal{r}, i64 3, i64 2").unwrap();
            return format!("%r{r}");
        }
        let i = self.name(op);
        if matches!(op, "/" | "%") {
            let slow = self.fresh();
            let end = self.fresh();
            let x = self.untag(a, slow);
            let y = self.untag(b, slow);
            let value = self.division(op, &x, &y, slow);
            let result = self.tagged(&value, slow);
            let mut edges = vec![];
            self.edge(end, &mut edges, result);
            self.start(slow);
            let fallback = self.op("binary", at, &[&i, a, b]);
            self.edge(end, &mut edges, fallback);
            return self.join(end, edges);
        }
        let inst = match op {
            "+" => "sadd",
            "-" => "ssub",
            "*" => "smul",
            "==" => "eq",
            "!=" => "ne",
            "<" => "slt",
            "<=" => "sle",
            ">" => "sgt",
            ">=" => "sge",
            _ => return self.op("binary", at, &[&i, a, b]),
        };
        let tag = self.fresh();
        let slow = self.fresh();
        let end = self.fresh();
        let mut edges = vec![];
        writeln!(
            self.current.buf,
            "  %both{tag} = and i64 {a}, {b}
  %ints{tag} = icmp slt i64 %both{tag}, 0
  br i1 %ints{tag}, label %b{tag}, label %b{slow}"
        )
        .unwrap();
        self.start(tag);
        writeln!(
            self.current.buf,
            "  %x{tag} = trunc i64 {a} to i63
  %y{tag} = trunc i64 {b} to i63"
        )
        .unwrap();
        if matches!(op, "+" | "-" | "*") {
            let good = self.fresh();
            writeln!(self.current.buf,"  %pair{tag} = call {{i63,i1}} @llvm.{inst}.with.overflow.i63(i63 %x{tag}, i63 %y{tag})
  %overflow{tag} = extractvalue {{i63,i1}} %pair{tag}, 1
  br i1 %overflow{tag}, label %b{slow}, label %b{good}").unwrap();
            self.start(good);
            writeln!(
                self.current.buf,
                "  %small{tag} = extractvalue {{i63,i1}} %pair{tag}, 0
  %bits{tag} = zext i63 %small{tag} to i64
  %fast{tag} = or i64 %bits{tag}, -9223372036854775808"
            )
            .unwrap();
        } else {
            writeln!(
                self.current.buf,
                "  %cmp{tag} = icmp {inst} i63 %x{tag}, %y{tag}
  %fast{tag} = select i1 %cmp{tag}, i64 3, i64 2"
            )
            .unwrap();
        }
        self.edge(end, &mut edges, format!("%fast{tag}"));
        self.start(slow);
        let fallback = self.op("binary", at, &[&i, a, b]);
        self.edge(end, &mut edges, fallback);
        self.join(end, edges)
    }
    fn expr(&mut self, e: &Expr, tail: bool) -> Reg {
        if let Some((_, word)) = self
            .evaluated
            .iter()
            .rev()
            .find(|(x, _)| std::ptr::eq(*x, e))
        {
            return word.clone();
        }
        if self.optimized
            && (matches!(e.kind, Kind::Call(..))
                || matches!(&e.kind,Kind::Binary(op,..) if op=="|>"))
        {
            let slow = self.fresh();
            let checkpoint = self.save();
            let base = self.evaluated.len();
            if let Some(v) = self.pipeline(e, slow) {
                self.current.pipeline = true;
                let mut edges = vec![];
                let end = self.fresh();
                self.edge(end, &mut edges, v);
                self.start(slow);
                let v = self.ordinary(e, tail);
                self.evaluated.truncate(base);
                self.edge(end, &mut edges, v);
                return self.join(end, edges);
            }
            self.restore(checkpoint);
        }
        self.ordinary(e, tail)
    }
    // These expressions either transfer control or produce an ABI
    // Boolean. Never infer this from an observed argument type.
    fn truth_word(&mut self, e: &Expr, at: usize, v: &str, invert: bool) -> Reg {
        let boolean = match &e.kind {
            Kind::Lit(Literal::Bool(_)) => true,
            Kind::Unary(op, _) => op == "!",
            Kind::Binary(op, ..) => matches!(
                op.as_str(),
                "==" | "!=" | "<" | "<=" | ">" | ">=" | "&&" | "||"
            ),
            _ => false,
        };
        if !boolean {
            return self.op(if invert { "not" } else { "truth" }, at, &[v]);
        }
        if !invert {
            return v.to_string();
        }
        let r = self.fresh();
        writeln!(self.current.buf, "  %r{r} = sub i64 5, {v}").unwrap();
        format!("%r{r}")
    }
    fn ordinary(&mut self, e: &Expr, tail: bool) -> Reg {
        let at = e.at;
        match &e.kind {
            Kind::Section(..) => unreachable!("section outside a suite"),
            Kind::Hole => "4".into(),
            Kind::Import(name) => self.op("import", at, &[&self.modules[name].to_string()]),
            Kind::Lit(v) => {
                match v {
                    Literal::Nil => return "1".into(),
                    Literal::Bool(false) => return "2".into(),
                    Literal::Bool(true) => return "3".into(),
                    _ => {}
                }
                if let Literal::Int(n) = v {
                    if let Some(n) = n.parse::<u64>().ok().filter(|n| *n < (1u64 << 62)) {
                        return (n | (1 << 63)).to_string();
                    }
                }
                let i = self.data.literals.len();
                self.data.literals.push(v.clone());
                self.op("literal", at, &[&i.to_string()])
            }
            Kind::Name(n) | Kind::Operator(n) => self.lookup(n, at),
            Kind::List(args)
                if self.optimized && args.len() == 2 && args.iter().all(|x| !x.spread) =>
            {
                let a = self.consume(&args[0].expr);
                let b = self.consume(&args[1].expr);
                let op = if self.analysis.shape(e) == analysis::Shape::Pair {
                    "point"
                } else {
                    "pair"
                };
                self.op(op, at, &[&a, &b])
            }
            Kind::List(args) => self.items(args, false),
            Kind::Set(args) => self.items(args, true),
            Kind::Dict(items) => {
                let d = self.op("dict", at, &[]);
                for (k, v) in items {
                    let key = self.expr(k, false);
                    self.op("hash", k.start, &[&key]);
                    let value = self.expr(v, false);
                    self.op("put", k.start, &[&d, &key, &value]);
                }
                d
            }
            // An indexed function has no nested declarations or closures.
            // Its single-expression branches cannot change the environment.
            Kind::Block(items)
                if self.current.plan.indexed
                    && items.len() == 1
                    && !matches!(items[0].kind, Kind::Let(..)) =>
            {
                self.expr(&items[0], tail)
            }
            Kind::Block(items) => {
                self.op("enter", at, &[]);
                let v = self.body(items, tail);
                self.op("leave", at, &[]);
                v
            }
            Kind::Let(m, p, x) => self.declaration(*m, p, x, false),
            Kind::Assign(n, x) => {
                if let Some(slot) = self.current.mutable.get(n).cloned() {
                    let value = self.expr(x, false);
                    return self.op("write_local", at, &[&slot, &value]);
                }
                let slot = self.access(n, at, true);
                // Evaluate the ordinary target and operands in source order.
                // The transactional update is guarded by callable and storage
                // identity at runtime, including in shadowed scopes.
                if let Kind::Call(f, args) = &x.kind {
                    if matches!(&f.kind,Kind::Name(name) if name=="assoc")
                        && args.len() == 3
                        && args.iter().all(|a| !a.spread)
                        && matches!(&args[2].expr.kind,Kind::Name(name) if name==n)
                    {
                        let fun = self.expr(f, false);
                        let [k, v, xs] = self.three(args);
                        return self.op("assoc3", x.at, &[&slot, &fun, &k, &v, &xs]);
                    }
                }
                if let Kind::Binary(op, l, r) = &x.kind {
                    if op == "|>"
                        && matches!(&l.kind,Kind::Name(name) if name==n)
                        && matches!(&r.kind,Kind::Call(f,_) if matches!(&f.kind,Kind::Name(name) if name=="assoc"))
                    {
                        let source = self.expr(l, false);
                        let partial = self.expr(r, false);
                        return self.op("assoc_pipe", x.at, &[&slot, &partial, &source]);
                    }
                }
                if let Kind::Binary(op, l, r) = &x.kind {
                    if op == "+"
                        && matches!(&l.kind,Kind::Name(name) if name==n)
                        && matches!(r.kind, Kind::List(_) | Kind::Set(_) | Kind::Dict(_))
                        && inert(r)
                    {
                        let rhs = self.expr(r, false);
                        return self.op("extend", x.at, &[&slot, &rhs]);
                    }
                }
                let v = self.expr(x, false);
                self.op("assign", at, &[&slot, &v])
            }
            Kind::Unary(op, x) => {
                let v = self.expr(x, false);
                if op == "!" {
                    self.truth_word(x, at, &v, true)
                } else {
                    self.op("neg", at, &[&v])
                }
            }
            Kind::Binary(op, l, r) if matches!(&**op, "&&" | "||" | "??") => {
                let a = self.expr(l, false);
                let no = self.fresh();
                let end = self.fresh();
                let mut edges = vec![];
                let test = if op == "??" {
                    let n = self.fresh();
                    writeln!(
                        self.current.buf,
                        "  %nil{n} = icmp eq i64 {a}, 1\n  %r{n} = select i1 %nil{n}, i64 3, i64 2"
                    )
                    .unwrap();
                    format!("%r{n}")
                } else {
                    self.truth_word(l, at, &a, op == "||")
                };
                self.branch_false(&test, no);
                let b = self.expr(r, tail && op == "??");
                let result = if op == "??" {
                    b
                } else {
                    self.truth_word(r, at, &b, false)
                };
                self.edge(end, &mut edges, result);
                self.start(no);
                self.edge(
                    end,
                    &mut edges,
                    match &**op {
                        "&&" => "2".into(),
                        "||" => "3".into(),
                        _ => a,
                    },
                );
                self.join(end, edges)
            }
            Kind::Binary(op, l, r) => {
                let a = self.expr(l, false);
                // A known, unshadowed binary standard call on the RHS
                // would just allocate a partial and immediately fill it.
                // Evaluate the receiver first, preserving argument effects.
                if op == "|>" && self.optimized {
                    if let Kind::Call(f, args) = &r.kind {
                        if let (Kind::Name(n), [arg]) = (&f.kind, args.as_slice()) {
                            if !arg.spread
                                && !matches!(arg.expr.kind, Kind::Hole)
                                && !self.shadows.contains(n)
                                && matches!(
                                    n.as_str(),
                                    "map"
                                        | "filter"
                                        | "filter_map"
                                        | "flat_map"
                                        | "transform"
                                        | "each"
                                        | "find"
                                        | "find_map"
                                        | "count"
                                        | "reduce"
                                        | "any?"
                                        | "all?"
                                        | "get"
                                        | "take"
                                        | "skip"
                                        | "limit"
                                        | "into"
                                        | "push"
                                        | "join"
                                        | "sort"
                                        | "chunk"
                                        | "by"
                                        | "rotate"
                                        | "includes?"
                                        | "excludes?"
                                        | "split"
                                )
                            {
                                let fun = self.expr(f, false);
                                let v = self.consume(&arg.expr);
                                return self.short_call(at, &fun, &v, &a, tail);
                            }
                        }
                    }
                }
                let b = self.expr(r, false);
                if op == "|>" {
                    return self.short_call(at, &b, &a, "0", tail);
                }
                self.operator(op, at, &a, &b)
            }
            Kind::Backtick(n, name, l, r) => {
                let a = self.expr(l, false);
                let f = self.lookup(n, *name);
                let b = self.expr(r, false);
                self.short_call(at, &f, &a, &b, tail)
            }
            Kind::Index(l, r) => {
                // Scalar replacement of a nonescaping List. Keep evaluation
                // of discarded fields in order, including effects and errors.
                if self.optimized {
                    if let (Kind::List(xs), Kind::Lit(Literal::Int(n))) = (&l.kind, &r.kind) {
                        if xs.iter().all(|a| !a.spread) {
                            let index = n.parse::<usize>().ok();
                            let mut value = "1".to_string();
                            writeln!(self.current.buf, "  ; scalar replacement of list").unwrap();
                            for (i, arg) in xs.iter().enumerate() {
                                let v = self.expr(&arg.expr, false);
                                if index == Some(i) {
                                    value = v
                                }
                            }
                            return value;
                        }
                    }
                }
                let a = self.expr(l, false);
                let b = self.expr(r, false);
                self.op("get", at, &[&a, &b])
            }
            Kind::Range(l, r, inc) => {
                let a = self.expr(l, false);
                let b = r
                    .as_ref()
                    .map(|x| self.expr(x, false))
                    .unwrap_or("0".into());
                self.op("range", at, &[&a, &b, if *inc { "1" } else { "0" }])
            }
            Kind::Call(f, args) => {
                let fun = self.expr(f, false);
                // Zero is the unwind sentinel and cannot be a Santa argument.
                // Nil and explicit holes still have their own nonzero handles.
                if args.len() <= 2 && !args.iter().any(|arg| arg.spread) {
                    let mut words = [String::from("0"), String::from("0")];
                    for (arg, word) in args.iter().zip(&mut words) {
                        *word = self.consume(&arg.expr);
                    }
                    if self.optimized {
                        if let Some((value, slow)) = self
                            .guarded_call(f, &words[..args.len()])
                            .or_else(|| self.native_call(f, &fun, &words[..args.len()]))
                        {
                            let mut edges = vec![];
                            let end = self.fresh();
                            self.edge(end, &mut edges, value);
                            self.start(slow);
                            let fallback = self.short_call(at, &fun, &words[0], &words[1], tail);
                            self.edge(end, &mut edges, fallback);
                            return self.join(end, edges);
                        }
                    }
                    return self.short_call(at, &fun, &words[0], &words[1], tail);
                }
                if args.len() == 3 && args.iter().all(|a| !a.spread) {
                    let words = self.three(args);
                    let op = if tail { "transfer3" } else { "call3" };
                    let [a, b, c] = &words;
                    if self.optimized {
                        if let Some((value, slow)) = self
                            .guarded_call(f, &words)
                            .or_else(|| self.native_call(f, &fun, &words))
                        {
                            let mut edges = vec![];
                            let end = self.fresh();
                            self.edge(end, &mut edges, value);
                            self.start(slow);
                            let fallback = self.op(op, at, &[&fun, a, b, c]);
                            self.edge(end, &mut edges, fallback);
                            return self.join(end, edges);
                        }
                    }
                    return self.op(op, at, &[&fun, a, b, c]);
                }
                let xs = self.items(args, false);
                self.op(if tail { "tail" } else { "invoke" }, at, &[&fun, &xs])
            }
            Kind::Lambda(ps, b) => {
                let params = ps
                    .iter()
                    .map(|p| {
                        self.binding_sites(p);
                        (
                            p.clone(),
                            if self.data.library {
                                0
                            } else {
                                self.positions.site(p.start)
                            },
                        )
                    })
                    .collect();
                let plan = parameters::Plan::for_lambda(ps, b);
                let register_params = plan.register_params;
                let direct = self.direct.take();
                let target = direct.as_ref().and_then(|n| self.targets.get(n)).copied();
                let first = self.data.names.len();
                let id = self.function(
                    Some(Function {
                        name: "<lambda>".into(),
                        direct: target,
                        params,
                        register_params,
                        indexed: plan.indexed,
                        ..Function::default()
                    }),
                    |c| {
                        c.current.plan = plan;
                        if register_params {
                            let mut names = Vec::new();
                            for p in ps {
                                binding_names(p, &mut names);
                            }
                            for (i, n) in names.into_iter().enumerate() {
                                let v = c.op("parameter", at, &[&i.to_string()]);
                                c.current.parameters.insert(n, v);
                            }
                        }
                        c.packed_iteration(ps, b);
                        if let Some(name) = direct {
                            c.fast_tail(&name, ps, b);
                        }
                        // The outer lambda block already owns its frame.
                        if let Kind::Block(items) = &b.kind {
                            if items.len() == 1 && !matches!(items[0].kind, Kind::Let(..)) {
                                c.expr(&items[0], true)
                            } else {
                                c.body(items, true)
                            }
                        } else {
                            c.expr(b, true)
                        }
                    },
                );
                self.data.functions[id].captures = self.data.names[first..]
                    .iter()
                    .cloned()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                let kernel = if self.optimized {
                    self.specialize(id, ps, b)
                } else {
                    None
                };
                self.op(
                    "closure",
                    at,
                    &[&id.to_string(), kernel.as_deref().unwrap_or("0")],
                )
            }
            Kind::If(p, x, a, b) => {
                let sub = self.expr(x, false);
                let no = self.fresh();
                let end = self.fresh();
                let mut edges = vec![];
                let test = if let Some(p) = p {
                    self.binding_sites(p);
                    let i = self.pat(p);
                    self.op("iflet", p.start, &[&i, &sub])
                } else {
                    self.truth_word(x, at, &sub, false)
                };
                self.branch_false(&test, no);
                let yes = self.expr(a, tail);
                if p.is_some() {
                    self.op("leave", at, &[]);
                }
                self.edge(end, &mut edges, yes);
                self.start(no);
                let other = b.as_ref().map(|x| self.expr(x, tail)).unwrap_or("1".into());
                self.edge(end, &mut edges, other);
                self.join(end, edges)
            }
            Kind::Match(x, arms) => {
                let sub = self.expr(x, false);
                let probe = self.op("probe", at, &[&sub]);
                let end = self.fresh();
                let mut edges = vec![];
                for arm in arms {
                    let no = self.fresh();
                    self.binding_sites(&arm.pattern);
                    let i = self.pat(&arm.pattern);
                    let test = self.op("matches", arm.pattern.start, &[&i, &probe]);
                    self.branch_false(&test, no);
                    let guard = self.fresh();
                    if let Some(g) = &arm.guard {
                        let v = self.expr(g, false);
                        let t = self.truth_word(g, g.at, &v, false);
                        self.branch_false(&t, guard)
                    }
                    let v = self.expr(&arm.body, tail);
                    self.op("leave", at, &[]);
                    self.edge(end, &mut edges, v);
                    if arm.guard.is_some() {
                        self.start(guard);
                        self.op("leave", at, &[]);
                        writeln!(self.current.buf, "  br label %b{no}").unwrap();
                    }
                    self.start(no)
                }
                self.edge(end, &mut edges, "1".into());
                self.join(end, edges)
            }
            Kind::Return(x) => {
                let v = self.expr(x, self.current.lambda);
                self.op("return", at, &[&v])
            }
            Kind::Break(x) => {
                let v = self.expr(x, false);
                self.op("break", at, &[&v])
            }
        }
    }
}
