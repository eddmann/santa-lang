//! Compile declarations separately from executable bodies. All branches use
//! the same immutable identities and fresh copies of the mutable store.
use super::{
    bytecode::{compile, Proto},
    imports::Linker,
    syntax::{Body, Node},
    vm::{Env, Host, Vm},
    *,
};
use std::path::Path;
// Standalone WebAssembly has no clock. Its host measures the whole run.
fn stopwatch() -> impl Fn() -> u128 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let start = std::time::Instant::now();
        move || start.elapsed().as_millis()
    }
    #[cfg(target_arch = "wasm32")]
    {
        || 0
    }
}

type Code = Rc<Proto>;
pub const PARTS: [&str; 2] = ["part_one", "part_two"];
pub const STANDARD: &[u8] = include_bytes!("../../../stdlib/standard.santa");

pub struct Core {
    modules: Vec<Code>,
    files: Files,
    code: Code,
}
impl Core {
    pub fn compile(source: &[u8]) -> Result<Self> {
        Self::compile_with_resolver(source, None, |_| None)
    }
    /// Read normalized dependency paths once during compilation.
    pub fn compile_with_resolver(
        source: &[u8],
        entry: Option<&Path>,
        mut read: impl FnMut(&Path) -> Option<Vec<u8>>,
    ) -> Result<Self> {
        let mut linker = Linker::new(entry, &mut read);
        let code = linker.link(source, |body, ids| compile(&body, false, ids));
        let files = linker.files();
        Ok(Self {
            code: code.map_err(|e| e.within(&files))?,
            modules: linker.modules,
            files,
        })
    }
    pub fn disassemble(&self) -> String {
        let mut s = String::new();
        self.code.disassemble(&mut s, "").unwrap();
        for (id, code) in self.modules.iter().enumerate() {
            s.push_str(&format!("module {id}\n"));
            code.disassemble(&mut s, "  ").unwrap();
        }
        s
    }
    pub fn eval(&self) -> Result<Value> {
        self.eval_with_library(STANDARD)
    }
    pub fn eval_with_library(&self, library: &[u8]) -> Result<Value> {
        let mut host = ();
        let mut vm = Vm::new(&mut host, library == STANDARD);
        let mut env = standard(&mut vm, library)?;
        vm.install(&self.modules, &env);
        vm.run(&self.code, &mut env)
            .map_err(|e| e.within(&self.files))
    }
}

fn standard(vm: &mut Vm, library: &[u8]) -> Result<Env> {
    let mut env = Env::services();
    let lib =
        Linker::new(None, &mut |_| None).link(library, |body, ids| compile(&body, true, ids))?;
    vm.run(&lib, &mut env)?;
    env.publish(&mut vm.store);
    Ok(env)
}

struct Suite {
    setup: Code,
    input: Option<Code>,
    parts: [Option<Code>; 2],
}
struct Test {
    slow: bool,
    fixture: Suite,
}
pub struct Program {
    modules: Vec<Code>,
    files: Files,
    top: Suite,
    tests: Vec<Test>,
}

/// Collects sections. A test lacks an expectation only once all its items are
/// known, yet it starts before them, so keep the violation that comes first.
struct Plan<'a> {
    exists: [bool; 2],
    ids: &'a [usize],
    tests: Vec<Test>,
    first: Option<Error>,
}
impl Plan<'_> {
    fn reject(&mut self, e: Error) {
        if self.first.as_ref().is_none_or(|old| e.pos < old.pos) {
            self.first = Some(e)
        }
    }
    fn code(&mut self, body: &Body) -> Code {
        compile(body, false, self.ids).unwrap_or_else(|e| {
            self.reject(e);
            compile(&vec![], false, &[]).unwrap()
        })
    }
    fn suite(&mut self, items: Body, top: bool) -> Suite {
        let mut input = None;
        let mut parts = [None, None];
        let mut body = vec![];
        for item in items {
            let invalid = |why: String| Error::new("Section", item.0).because(why);
            let marked = || invalid("Only `test` can be marked, and only as `@slow`.".into());
            let Node::Section(attr, name, braced, suite) = item.1 else {
                body.push(item);
                continue;
            };
            if top && &*name == "test" {
                if attr.as_deref().is_some_and(|s| s != "slow") {
                    self.reject(marked());
                }
                let (true, Node::Block(children)) = (braced, suite.1) else {
                    self.reject(invalid("`test` needs a block in braces.".into()));
                    continue;
                };
                let fixture = self.suite(children, false);
                if fixture.parts.iter().all(Option::is_none) {
                    self.reject(invalid("This test has nothing to check.".into()));
                }
                self.tests.push(Test {
                    slow: attr.is_some(),
                    fixture,
                });
                continue;
            }
            let part = PARTS.iter().position(|s| *s == &*name);
            let slot = match part {
                Some(i) => &mut parts[i],
                None => &mut input,
            };
            if part.is_none() && &*name != "input" {
                self.reject(invalid(format!("`{name}` cannot go here.")));
                continue;
            }
            let why = if attr.is_some() {
                Some(marked())
            } else if slot.is_some() {
                Some(invalid(format!("`{name}` appears twice.")))
            } else if part.is_some_and(|i| !top && !self.exists[i]) {
                Some(invalid(format!("There is no `{name}` to test.")))
            } else {
                None
            };
            if let Some(e) = why {
                self.reject(e)
            }
            *slot = Some(self.code(&vec![suite]));
        }
        Suite {
            setup: self.code(&body),
            input,
            parts,
        }
    }
}
pub struct Assertion {
    pub expected: Value,
    pub actual: Value,
}
impl Assertion {
    pub fn passed(&self) -> bool {
        self.expected == self.actual
    }
}
pub enum Event<'a> {
    Script(&'a Value, u128),
    StartPart(usize),
    EndPart(usize, &'a Value, u128),
    Skip(usize),
    StartTest(usize),
    EndTest(usize, &'a [Option<Assertion>; 2], bool),
    Complete(bool),
}

impl Program {
    pub fn compile(source: &[u8], core: bool) -> Result<Self> {
        Self::compile_with_resolver(source, core, None, |_| None)
    }
    pub fn compile_with_resolver(
        source: &[u8],
        core: bool,
        entry: Option<&Path>,
        mut read: impl FnMut(&Path) -> Option<Vec<u8>>,
    ) -> Result<Self> {
        let mut linker = Linker::new(entry, &mut read);
        let linked = linker.link(source, |items, ids| {
            if core {
                return Ok((
                    Suite {
                        setup: compile(&items, false, ids)?,
                        input: None,
                        parts: [None, None],
                    },
                    vec![],
                ));
            }
            let exists = PARTS.map(|part| {
                items
                    .iter()
                    .any(|e| matches!(&e.1,Node::Section(_,n,_,_) if &**n==part))
            });
            let mut plan = Plan {
                exists,
                ids,
                tests: vec![],
                first: None,
            };
            let top = plan.suite(items, true);
            let Plan { tests, first, .. } = plan;
            if let Some(e) = first {
                return Err(e);
            }
            Ok((top, tests))
        });
        let files = linker.files();
        let (top, tests) = linked.map_err(|e| e.within(&files))?;
        Ok(Self {
            top,
            tests,
            modules: linker.modules,
            files,
        })
    }
    pub fn parts(&self) -> [bool; 2] {
        self.top.parts.each_ref().map(Option::is_some)
    }
    pub fn tests(&self) -> impl Iterator<Item = (bool, [bool; 2])> + '_ {
        self.tests
            .iter()
            .map(|t| (t.slow, t.fixture.parts.each_ref().map(Option::is_some)))
    }
    pub fn run(&self, host: &mut dyn Host, config: Config, library: &[u8]) -> Result<bool> {
        self.execute(host, config, library)
            .map_err(|e| e.within(&self.files))
    }
    fn execute(&self, host: &mut dyn Host, config: Config, library: &[u8]) -> Result<bool> {
        let mut vm = Vm::new(host, config.optimized && library == STANDARD);
        let mut env = standard(&mut vm, library)?;
        vm.install(&self.modules, &env);
        if config.io {
            env.add_io()
        }
        let mut ok = true;
        if config.test {
            let fresh = vm.store.clone();
            for (i, test) in self.tests.iter().enumerate() {
                if test.slow && !config.slow {
                    vm.host.event(Event::Skip(i));
                    continue;
                }
                vm.host.event(Event::StartTest(i));
                vm.store = fresh.clone();
                let mut program = env.clone();
                vm.run(&self.top.setup, &mut program)?;
                let fixture = &test.fixture;
                let mut local = program.clone();
                vm.run(&fixture.setup, &mut local)?;
                if let Some(input) = &fixture.input {
                    let v = vm.run(input, &mut local.clone())?;
                    program.bind("input".into(), v.clone());
                    local.bind("input".into(), v);
                }
                let snapshot = vm.store.clone();
                let mut results = [None, None];
                let mut passed = true;
                for (index, part) in fixture.parts.iter().enumerate() {
                    if let Some(expect) = part {
                        vm.store = snapshot.clone();
                        let expected = vm.run(expect, &mut local.clone())?;
                        vm.store = snapshot.clone();
                        let actual = vm.run(
                            self.top.parts[index].as_ref().unwrap(),
                            &mut program.clone(),
                        )?;
                        passed &= expected == actual;
                        results[index] = Some(Assertion { expected, actual });
                    }
                }
                ok &= passed;
                vm.host.event(Event::EndTest(i, &results, passed));
            }
        } else {
            let elapsed_ms = stopwatch();
            let value = vm.run(&self.top.setup, &mut env)?;
            if self.parts() == [false, false] {
                vm.host.event(Event::Script(&value, elapsed_ms()));
                return Ok(true);
            }
            if let Some(input) = &self.top.input {
                let result = vm.run(input, &mut env.clone())?;
                env.bind("input".into(), result);
            }
            let snapshot = vm.store.clone();
            for (i, part) in self.top.parts.iter().enumerate() {
                if let Some(part) = part {
                    vm.store = snapshot.clone();
                    vm.host.event(Event::StartPart(i));
                    let elapsed_ms = stopwatch();
                    let result = vm.run(part, &mut env.clone())?;
                    vm.host.event(Event::EndPart(i, &result, elapsed_ms()));
                }
            }
        }
        vm.host.event(Event::Complete(ok));
        Ok(ok)
    }
}
#[derive(Default, Clone, Copy)]
pub struct Config {
    pub test: bool,
    pub slow: bool,
    pub io: bool,
    pub optimized: bool,
}
