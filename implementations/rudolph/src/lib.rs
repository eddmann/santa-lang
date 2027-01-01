//! AOT runtime and compiler driver. No interpreter or LLVM dependency at run
//! time in the standalone executable.
use apply::*;
use frame::Frame;
mod integer;
use integer::Integer;
use parse::{Literal, Pat, Pattern};
use schema::{Data, Site};
use sequence::*;
use serde_json::{json, Value as Json};
use std::{collections::HashMap, ffi::CStr, rc::Rc};
use value::*;

mod apply;
mod cache;
pub mod compiler;
pub mod driver;
mod fast;
mod frame;
mod fusion;
mod http;
mod list;
mod llvm;
mod native;
mod nested;
mod parallel;
use list::Items;
pub mod parse;
mod pattern;
mod reclaim;
mod regex;
mod report;
mod rows;
mod runner;
pub mod schema;
mod sequence;
mod stack;
mod storage;
use fast::StreamStep;
use storage::{Ordered, Text};
mod unicode;
mod value;

type R<T> = Result<T, Flow>;
enum Flow {
    // A failure that its surroundings will put into words.
    Code(&'static str),
    Error(Box<report::Fault>),
    Return(V, Site),
    Break(V, Box<report::Fault>),
    Tail(V, Vec<V>, Site),
}
fn fail<T>(code: &'static str) -> R<T> {
    Err(Flow::Code(code))
}

type Native = unsafe extern "C" fn(*mut Frame<'_>) -> usize;
struct Module {
    specialize_library: bool,
    data: std::sync::Arc<Data>,
    code: Vec<Native>,
    literals: Vec<V>,
    empty: Env,
    names: Vec<Rc<str>>,
}
impl Module {
    /// Both pointers refer to constants emitted by the same compiler. Their
    /// shared object must outlive all closures and runner snapshots.
    unsafe fn load(data: *const i8, code: *const Native, specialize_library: bool) -> Rc<Self> {
        let mut de = serde_json::Deserializer::from_slice(CStr::from_ptr(data).to_bytes());
        de.disable_recursion_limit();
        let data: Data = serde::Deserialize::deserialize(&mut de).unwrap();
        let code = std::slice::from_raw_parts(code, data.functions.len()).to_vec();
        let literals = data.literals.iter().map(literal).collect();
        Self::instantiate(
            std::sync::Arc::new(data),
            code,
            literals,
            specialize_library,
        )
    }

    fn instantiate(
        data: std::sync::Arc<Data>,
        code: Vec<Native>,
        literals: Vec<V>,
        specialize_library: bool,
    ) -> Rc<Self> {
        Rc::new(Self {
            empty: Env::default(),
            names: data
                .functions
                .iter()
                .map(|d| Rc::from(d.name.as_str()))
                .collect(),
            specialize_library,
            data,
            code,
            literals,
        })
    }
}
#[derive(Clone)]
enum Slot {
    Value(V),
    Cell(usize, bool),
    Service(V),
}
type Env = Rc<HashMap<String, Slot>>;
// Only sequential, runtime-allocated location IDs enter these tables.
// User keys and variable names continue to use randomized hashing.
type HandleTable<T> = HashMap<usize, T, std::hash::BuildHasherDefault<HandleHash>>;
#[derive(Default)]
struct HandleHash(u64);
impl std::hash::Hasher for HandleHash {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write_usize(&mut self, x: usize) {
        self.0 = (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
    }
    fn write(&mut self, b: &[u8]) {
        for &x in b {
            self.write_usize((self.0 as usize) ^ x as usize)
        }
    }
}
#[derive(Default, Clone)]
struct Store {
    cells: HandleTable<V>,
    memo: HandleTable<HashMap<V, V>>,
}
struct Context {
    // Zero in ordinary execution. A worker always keeps a nonzero sentinel.
    row_fuel: usize,
    sources: Vec<(u64, String)>,
    // The complete library, for the public names of its values.
    library: Env,
    // The name of the library function that the program called, while its
    // Santa body runs. A stream made meanwhile belongs to this very call.
    public: Option<Rc<Rc<str>>>,
    standard: Env,
    module_cells: Vec<usize>,
    store: Store,
    regex: regex::Cache,
    gc: reclaim::Collector,
    next: usize,
    // Active user functions, tail calls not included.
    depth: usize,
    // Where the native stack counts as full, and the largest frame above it.
    floor: usize,
    frame: usize,
    attempts: HandleTable<native::Attempts>,
    registers: Vec<V>,
    stack: Vec<(Rc<str>, Site)>,
    // Last user instruction on the active call chain. Hidden library frames
    // retain their own (possibly delayed) contract origins independently.
    caller_site: Site,
    output: runner::Output,
}
impl Context {
    fn fresh(&mut self) -> usize {
        self.next = self.next.checked_add(1).expect("exhausted handle space");
        self.next
    }
    fn initialize(&mut self, id: usize, v: V) {
        self.store.cells.insert(id, v);
        self.gc.register(id, &self.store);
    }
    fn bind(&mut self, env: &mut Env, n: String, v: V, mutable: bool) {
        let slot = if mutable {
            let k = self.fresh();
            self.initialize(k, v);
            Slot::Cell(k, true)
        } else {
            Slot::Value(v)
        };
        Rc::make_mut(env).insert(n, slot);
    }
    /// Recover the file and its own line number from a linked site.
    fn locate(&self, site: Site) -> (Site, Option<&str>) {
        let line = site >> 32;
        let n = self.sources.partition_point(|(above, _)| *above < line);
        let Some((above, file)) = n.checked_sub(1).map(|i| &self.sources[i]) else {
            return (site, None);
        };
        (site - (above << 32), Some(file))
    }
}
