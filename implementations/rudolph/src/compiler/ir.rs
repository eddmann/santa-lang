//! Santa IR between resolution and LLVM. A checked instruction defines one
//! Santa word and has an implicit unwind edge. Its normal successor has the
//! same number as the result. Scalar islands contain target-specific SSA
//! (overflow intrinsics, guards and specialized loops) and are opaque barriers.
use super::*;
#[derive(Default)]
pub(super) struct Body(Vec<Inst>);
enum Inst {
    Checked(Call),
    Label(usize),
    Jump(usize),
    Branch(Reg, usize, usize),
    Phi(usize, Edges),
    Return(Reg),
    Scalar(String),
}
struct Call {
    dst: usize,
    op: &'static str,
    site: Site,
    args: Vec<Reg>,
    binding: Option<String>,
}
impl Call {
    /// These helper contracts always return a valid word. All operations
    /// that can report Santa errors or transfer control stay checked.
    fn infallible(&self) -> bool {
        matches!(
            self.op,
            "body"
                | "item"
                | "enter"
                | "leave"
                | "literal"
                | "parameter"
                | "resume"
                | "keep"
                | "local"
                | "read_local"
                | "write_local"
                | "take"
                | "probe"
                | "closure"
                | "truth"
                | "not"
                | "nil"
                | "list"
                | "set"
                | "dict"
                | "point"
                | "pair"
                | "reserve"
                | "put"
                | "target"
                | "missed"
                | "scan"
                | "assign"
        )
    }

    fn output(&self) -> Reg {
        format!("%r{}", self.dst)
    }
}
impl Write for Body {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        // Keep each fragment separate so rollback and loop phi insertion
        // operate on instruction boundaries, never on partial strings.
        self.0.push(Inst::Scalar(s.into()));
        Ok(())
    }
    fn write_fmt(&mut self, args: std::fmt::Arguments<'_>) -> std::fmt::Result {
        self.write_str(&args.to_string())
    }
}
impl Body {
    // Ordinary branches are acyclic. Exclude pipelines at the emitter and
    // reject native tail loops (resume), packed edits and direct calls
    // (target) here. Only checked dispatch can start another activation.
    // No imports, break, spreads, unbounded builders or implicit hashing.
    pub fn row_cost(&self) -> usize {
        for inst in &self.0 {
            if let Inst::Checked(call) = inst {
                if !matches!(
                    call.op,
                    "body"
                        | "item"
                        | "enter"
                        | "leave"
                        | "literal"
                        | "take"
                        | "local"
                        | "read_local"
                        | "write_local"
                        | "keep"
                        | "capture"
                        | "location"
                        | "lookup"
                        | "writable"
                        | "assign"
                        | "reserve"
                        | "bind"
                        | "iflet"
                        | "closure"
                        | "point"
                        | "pair"
                        | "list"
                        | "push"
                        | "range"
                        | "get"
                        | "truth"
                        | "not"
                        | "nil"
                        | "neg"
                        | "binary"
                        | "parameter"
                        | "call"
                        | "transfer"
                        | "call3"
                        | "transfer3"
                        | "invoke"
                        | "tail"
                        | "return"
                ) {
                    return 0;
                }
            }
        }
        self.len()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn split(&mut self, n: usize) -> Self {
        Self(self.0.split_off(n))
    }
    pub fn append(&mut self, mut body: Self) {
        self.0.append(&mut body.0)
    }
    pub fn truncate(&mut self, n: usize) {
        self.0.truncate(n)
    }
    pub fn insert_str(&mut self, n: usize, s: &str) {
        self.0.insert(n, Inst::Scalar(s.into()))
    }
    pub fn label(&mut self, b: usize) {
        self.0.push(Inst::Label(b))
    }
    pub fn jump(&mut self, b: usize) {
        self.0.push(Inst::Jump(b))
    }
    pub fn branch(&mut self, v: &str, t: usize, f: usize) {
        self.0.push(Inst::Branch(v.into(), t, f))
    }
    pub fn phi(&mut self, r: usize, e: Edges) {
        self.0.push(Inst::Phi(r, e))
    }
    pub fn ret(&mut self, v: Reg) {
        self.0.push(Inst::Return(v))
    }
    pub fn checked(
        &mut self,
        dst: usize,
        op: &'static str,
        site: Site,
        args: &[&str],
        binding: Option<String>,
    ) {
        self.0.push(Inst::Checked(Call {
            dst,
            op,
            site,
            args: args.iter().map(|s| s.to_string()).collect(),
            binding,
        }))
    }

    // Only a direct temporary flowing to a unary consumer is eligible. The
    // sole intervening operation allowed is an immutable standard lookup.
    // No user call, control edge, binding, or spread may cross this boundary.
    pub fn optimize(&mut self, shadows: &BTreeSet<String>) {
        let mut known = BTreeMap::new();
        let mut out = Vec::with_capacity(self.len());
        for mut inst in self.0.drain(..) {
            if let Inst::Checked(c) = &mut inst {
                match c.op {
                    "get" => c.op = "index_word",
                    "assoc3" => c.op = "assoc_word",
                    "lookup" | "capture" => {
                        if let Some(n) = &c.binding {
                            if !shadows.contains(n) {
                                known.insert(c.output(), n.clone());
                            }
                        }
                    }
                    "call" | "transfer" => {
                        let [fun, arg, second] = c.args.as_slice() else {
                            unreachable!()
                        };
                        if let Some(n) = known.get(fun).cloned() {
                            if matches!(
                                n.as_str(),
                                "map" | "filter" | "filter_map" | "flat_map" | "transform"
                            ) {
                                // A one-argument call may be a partial. Its
                                // actual slots are checked before traversal.
                                if second == "0" {
                                    known.insert(c.output(), n);
                                }
                            } else if second == "0"
                                && matches!(n.as_str(), "sum" | "min" | "max" | "size")
                            {
                                let skip = usize::from(
                                    matches!(out.last(),Some(Inst::Checked(prev)) if prev.output()==*fun && matches!(prev.op,"lookup"|"capture")),
                                );
                                if let Some(i) = out.len().checked_sub(1 + skip) {
                                    if let Inst::Checked(p) = &out[i] {
                                        if p.op == "call" && p.output() == *arg {
                                            if let Some(producer) =
                                                known.get(&p.args[0]).filter(|s| {
                                                    matches!(
                                                        s.as_str(),
                                                        "map"
                                                            | "filter"
                                                            | "filter_map"
                                                            | "flat_map"
                                                            | "transform"
                                                    )
                                                })
                                            {
                                                c.binding = Some(format!("{producer} -> {n}"));
                                                c.args = vec![
                                                    p.site.to_string(),
                                                    p.args[0].clone(),
                                                    p.args[1].clone(),
                                                    p.args[2].clone(),
                                                    fun.clone(),
                                                    usize::from(c.op == "transfer").to_string(),
                                                ];
                                                c.op = "fuse";
                                                out.remove(i);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            out.push(inst)
        }
        self.0 = out;
    }

    pub fn emit(
        self,
        id: usize,
        kind: &str,
        imports: &mut BTreeSet<&'static str>,
        mut listing: Option<&mut String>,
    ) -> String {
        let args = match kind {
            "direct" => "i64 %fuel, i64 %a0, i64 %a1, i64 %a2, i64 %a3",
            "chunk" => "i64 %first, i64 %last, i64 %step",
            "scalar" => "i64 %a0, i64 %a1, i64 %a2, i64 %a3",
            _ => "ptr %frame",
        };
        let mut text = format!("define internal i64 @{kind}{id}({args}) {{\nb0:\n");
        if let Some(s) = listing.as_deref_mut() {
            writeln!(s, "{kind} {id} {{\nb0:").unwrap()
        }
        for inst in self.0 {
            if let Some(s) = listing.as_deref_mut() {
                match &inst {
                    Inst::Checked(c) => writeln!(
                        s,
                        "  {} = {}({}){} @{}{}\nb{}:",
                        c.output(),
                        c.op,
                        c.args.join(", "),
                        c.binding
                            .as_ref()
                            .map(|n| format!(" [{n}]"))
                            .unwrap_or_default(),
                        c.site,
                        if c.infallible() { "" } else { " !unwind" },
                        c.dst
                    ),
                    Inst::Label(b) => writeln!(s, "b{b}:"),
                    Inst::Jump(b) => writeln!(s, "  jump b{b}"),
                    Inst::Branch(v, t, f) => writeln!(s, "  if_true {v} b{t} b{f}"),
                    Inst::Phi(r, edges) => writeln!(s, "  %r{r} = merge {edges:?}"),
                    Inst::Return(v) => writeln!(s, "  return {v}\n}}"),
                    Inst::Scalar(code) => writeln!(s, "  scalar {{ {} }}", code.trim()),
                }
                .unwrap();
            }
            match inst {
                Inst::Checked(c) => {
                    let (r, op) = (c.dst, c.op);
                    imports.insert(op);
                    if op == "fuse" {
                        writeln!(text, "  ; fused collection {}", c.binding.as_ref().unwrap())
                            .unwrap()
                    }
                    write!(
                        text,
                        "  %r{r} = call i64 @st_{op}(ptr %frame, i64 {}",
                        c.site
                    )
                    .unwrap();
                    assert!(c.args.len() <= arity(op));
                    for i in 0..arity(op) {
                        write!(
                            text,
                            ", i64 {}",
                            c.args.get(i).map(String::as_str).unwrap_or("0")
                        )
                        .unwrap();
                    }
                    if c.infallible() {
                        writeln!(text, ")\n  br label %b{r}\nb{r}:").unwrap()
                    } else {
                        writeln!(text,")\n  %ok{r} = icmp ne i64 %r{r}, 0\n  br i1 %ok{r}, label %b{r}, label %unwind\nb{r}:").unwrap();
                    }
                }
                Inst::Label(b) => writeln!(text, "b{b}:").unwrap(),
                Inst::Jump(b) => writeln!(text, "  br label %b{b}").unwrap(),
                Inst::Branch(v, t, f) => writeln!(
                    text,
                    "  %p{t} = icmp eq i64 {v}, 3\n  br i1 %p{t}, label %b{t}, label %b{f}"
                )
                .unwrap(),
                Inst::Phi(r, edges) => {
                    let inputs = edges
                        .into_iter()
                        .map(|(v, b)| format!("[ {v}, %b{b} ]"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    writeln!(text, "  %r{r} = phi i64 {inputs}").unwrap()
                }
                Inst::Return(v) => {
                    writeln!(text, "  ret i64 {v}\nunwind:\n  ret i64 0\n}}").unwrap()
                }
                Inst::Scalar(code) => text.push_str(&code),
            }
        }
        text
    }
}
