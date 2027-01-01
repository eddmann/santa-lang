//! Runner snapshots isolate locations and memo tables, not identities. Both
//! structured output formats use the same state transitions and result data.
use super::*;
use schema::Unit;
use std::{
    io::{self, Write},
    path::PathBuf,
    time::Instant,
};
const PART: [&str; 2] = ["part_one", "part_two"];

pub struct Output {
    pub base: PathBuf,
    pub mock: bool,
    pub format: String,
    pub start: Instant,
    pub sources: report::Sources,
    pub doc: Json,
}
/// Print one line. Once the output is full or its reader has gone, no later
/// result can arrive either, so end the run from whatever frame is active.
pub fn print(text: impl std::fmt::Display) {
    let mut out = io::stdout().lock();
    if let Err(e) = writeln!(out, "{text}").and_then(|_| out.flush()) {
        if e.kind() != io::ErrorKind::BrokenPipe {
            complain(format_args!("santa: cannot write output: {e}"));
        }
        std::process::exit(1);
    }
}
pub fn complain(text: impl std::fmt::Display) {
    let _ = writeln!(io::stderr(), "{text}");
}
fn replace(path: &str, value: Json) -> Json {
    json!({"op":"replace","path":path,"value":value})
}
pub(super) fn report(report: &report::Report, sources: &report::Sources, format: &str) -> i32 {
    if format == "text" {
        complain(report.text(sources))
    } else {
        print(report.json())
    }
    2
}
impl Output {
    fn time(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
    fn patch(&mut self, ops: Vec<Json>) {
        for op in &ops {
            let p = op["path"].as_str().unwrap();
            match p {
                // Only batch JSON prints the document again at the end.
                "/console/-" if self.format != "json" => (),
                "/console/-" => self.doc["console"]
                    .as_array_mut()
                    .unwrap()
                    .push(op["value"].clone()),
                "/error" => self.doc["error"] = op["value"].clone(),
                _ => *self.doc.pointer_mut(p).unwrap() = op["value"].clone(),
            }
        }
        if self.format == "jsonl" {
            print(Json::Array(ops))
        }
    }
    pub fn console(&mut self, msg: String) {
        if self.format == "text" {
            return print(msg);
        }
        self.patch(vec![json!({"op":"add","path":"/console/-","value":{"message":msg,"timestamp_ms":self.time()}})])
    }
    fn status(&mut self, path: &str) {
        self.patch(vec![replace(path, json!("running"))])
    }
    fn begin(&mut self, data: &Data, tests: bool, slow: bool) {
        let mut doc = json!({"status":"pending","console":[]});
        if tests {
            let mut records = vec![];
            for (i, t) in data.tests.iter().enumerate() {
                let mut rec = json!({"status":"pending","index":i+1,"slow":t.slow});
                if slow || !t.slow {
                    for (p, k) in PART.iter().enumerate() {
                        if t.parts[p].is_some() {
                            rec[*k] = Json::Null
                        }
                    }
                }
                records.push(rec)
            }
            doc["type"] = json!("test");
            doc["success"] = Json::Null;
            doc["summary"] = json!({"total":records.len(),"passed":0,"skipped":0,"failed":0});
            doc["tests"] = Json::Array(records)
        } else if data.root.parts == [None, None] {
            doc["type"] = json!("script");
            doc["value"] = Json::Null;
            doc["duration_ms"] = Json::Null;
        } else {
            doc["type"] = json!("solution");
            for (p, k) in PART.iter().enumerate() {
                if data.root.parts[p].is_some() {
                    doc[*k] = json!({"status":"pending","value":null,"duration_ms":null})
                }
            }
        }
        self.doc = doc;
        if self.format == "jsonl" {
            print(&self.doc)
        }
        self.status("/status")
    }
    fn finish(&mut self, r: Result<Vec<Json>, report::Report>) -> i32 {
        match r {
            Ok(mut ops) => {
                ops.push(replace("/status", json!("complete")));
                self.patch(ops);
                if self.format == "json" {
                    print(&self.doc)
                }
                if self.doc["success"] == false {
                    3
                } else {
                    0
                }
            }
            Err(error) => {
                if self.format != "jsonl" {
                    return report(&error, &self.sources, &self.format);
                }
                let mut err = error.json();
                err.as_object_mut().unwrap().remove("type");
                self.patch(vec![
                    replace("/status", json!("error")),
                    json!({"op":"add","path":"/error","value":err}),
                ]);
                2
            }
        }
    }
}
impl Context {
    pub(super) fn import(&mut self, module: &Rc<Module>, id: usize) -> R<V> {
        let slot = self.module_cells[id];
        if let Some(value) = self.store.cells.get(&slot) {
            return Ok(value.clone());
        }
        if self.room() == 0 {
            return fail("Resource");
        }
        let standard = self.standard.clone();
        let value = self.suite(module, module.data.modules[id], &standard)?.1;
        self.gc.write(slot);
        self.store.cells.insert(slot, value.clone());
        Ok(value)
    }
    fn suite(&mut self, module: &Rc<Module>, id: usize, env: &Env) -> R<(Env, V)> {
        let parent = self.gc.enter(self.next);
        let mut f = Frame::new(self, module.clone(), env.clone(), Env::default(), 0);
        let result = f.run(id);
        f.ctx
            .gc
            .exit(parent, &mut f.ctx.store, &result, Some(&f.env));
        match result {
            Ok(v) => Ok((f.env, v)),
            Err(Flow::Return(_, s)) => {
                let error = report::said("Control", "`return` has no function to leave.");
                Err(f.ctx.anchor(error, s))
            }
            Err(Flow::Break(_, err)) => Err(Flow::Error(err)),
            Err(e) => Err(e),
        }
    }
    fn run_solution(&mut self, module: &Rc<Module>, standard: &Env) -> R<Vec<Json>> {
        let root = &module.data.root;
        let start = self.output.time();
        let (mut env, v) = self.suite(module, root.setup, standard)?;
        if root.parts == [None, None] {
            let value = v.show();
            if self.output.format == "text" {
                print(&value)
            }
            return Ok(vec![
                replace("/value", json!(value)),
                replace("/duration_ms", json!(self.output.time() - start)),
            ]);
        }
        if let Some(i) = root.input {
            let input = self.suite(module, i, &env)?.1;
            self.bind(&mut env, "input".into(), input, false);
        }
        let snapshot = self.store.clone();
        for (p, k) in PART.iter().enumerate() {
            let Some(id) = root.parts[p] else { continue };
            self.store = snapshot.clone();
            self.output.status(&format!("/{k}/status"));
            let start = self.output.time();
            let value = self.suite(module, id, &env)?.1.show();
            let duration = self.output.time() - start;
            if self.output.format == "text" {
                print(format_args!("Part {}: {value}", p + 1))
            }
            self.output.patch(vec![replace(
                &format!("/{k}"),
                json!({"status":"complete","value":value,"duration_ms":duration}),
            )])
        }
        Ok(vec![])
    }
    fn assertions(
        &mut self,
        module: &Rc<Module>,
        standard: &Env,
        t: &Unit,
        i: usize,
    ) -> R<(Vec<String>, Vec<Json>)> {
        let root = &module.data.root;
        let (mut program, _) = self.suite(module, root.setup, standard)?;
        let (mut local, _) = self.suite(module, t.setup, &program)?;
        if let Some(id) = t.input {
            let v = self.suite(module, id, &local)?.1;
            self.bind(&mut local, "input".into(), v.clone(), false);
            self.bind(&mut program, "input".into(), v, false)
        }
        let snapshot = self.store.clone();
        let mut mismatches = vec![];
        let mut ops = vec![];
        for (p, k) in PART.iter().enumerate() {
            let Some(id) = t.parts[p] else { continue };
            self.store = snapshot.clone();
            let expected = self.suite(module, id, &local)?.1;
            self.store = snapshot.clone();
            let actual = self.suite(module, root.parts[p].unwrap(), &program)?.1;
            let passed = expected == actual;
            let (expected, actual) = (expected.show(), actual.show());
            if !passed {
                mismatches.push(format!(
                    "  Part {}: expected {expected}, got {actual}",
                    p + 1
                ))
            }
            ops.push(replace(
                &format!("/tests/{i}/{k}"),
                json!({"expected":expected,"actual":actual,"passed":passed}),
            ))
        }
        Ok((mismatches, ops))
    }
    fn run_tests(&mut self, module: &Rc<Module>, standard: &Env, slow: bool) -> R<Vec<Json>> {
        let snapshot = self.store.clone();
        let mut counts = [0; 3];
        for (i, t) in module.data.tests.iter().enumerate() {
            let path = format!("/tests/{i}/status");
            let (outcome, mismatches, mut ops) = if t.slow && !slow {
                (2, vec![], vec![])
            } else {
                self.output.status(&path);
                self.store = snapshot.clone();
                let (mismatches, changes) = self.assertions(module, standard, t, i)?;
                (!mismatches.is_empty() as usize, mismatches, changes)
            };
            let key = ["passed", "failed", "skipped"][outcome];
            counts[outcome] += 1;
            ops.push(replace(
                &path,
                json!(if outcome == 2 { "skipped" } else { "complete" }),
            ));
            ops.push(replace(&format!("/summary/{key}"), json!(counts[outcome])));
            self.output.patch(ops);
            if self.output.format == "text" {
                print(format_args!(
                    "Test {}: {}",
                    i + 1,
                    ["pass", "fail", "skip"][outcome]
                ));
                mismatches.iter().for_each(|line| print(line))
            }
        }
        if self.output.format == "text" {
            print(format_args!(
                "Total {}  Passed {}  Failed {}  Skipped {}",
                module.data.tests.len(),
                counts[0],
                counts[1],
                counts[2]
            ))
        }
        Ok(vec![replace("/success", json!(counts[1] == 0))])
    }
}
impl Context {
    pub(super) fn empty(output: Output, frame: usize) -> Self {
        Self {
            row_fuel: 0,
            sources: vec![],
            library: Env::default(),
            public: None,
            standard: Env::default(),
            module_cells: vec![],
            regex: Default::default(),
            store: Store::default(),
            gc: reclaim::Collector::new(),
            next: 0,
            depth: 0,
            floor: stack::floor().saturating_add(frame),
            frame,
            attempts: Default::default(),
            stack: vec![],
            caller_site: 0,
            registers: vec![],
            output,
        }
    }
}
pub fn run(
    output: Output,
    library: Rc<Module>,
    module: Rc<Module>,
    tests: bool,
    slow: bool,
    externals: bool,
) -> i32 {
    let frame = library.data.frame.max(module.data.frame);
    let mut ctx = Context::empty(output, frame);
    ctx.sources = module.data.sources.clone();
    let standard = match ctx.suite(&library, library.data.root.setup, &services(externals)) {
        Ok((env, _)) => env,
        Err(Flow::Error(e)) => {
            return report(&ctx.report(*e), &ctx.output.sources, &ctx.output.format)
        }
        Err(_) => unreachable!(),
    };
    ctx.library = standard.clone();
    if !module.data.modules.is_empty() {
        ctx.standard = standard.clone();
        let imports = Rc::make_mut(&mut ctx.standard);
        imports.remove("puts");
        imports.remove("read");
        // Allocate before entering any Runner suite so writes of escaping
        // handles are traced across nested calls and snapshots.
        ctx.module_cells = module.data.modules.iter().map(|_| ctx.fresh()).collect();
    }
    ctx.output.begin(&module.data, tests, slow);
    let r = if tests {
        ctx.run_tests(&module, &standard, slow)
    } else {
        ctx.run_solution(&module, &standard)
    };
    ctx.gc.report(&ctx.store);
    let r = r.map_err(|e| match e {
        Flow::Error(fault) => ctx.report(*fault),
        _ => unreachable!(),
    });
    ctx.output.finish(r)
}
