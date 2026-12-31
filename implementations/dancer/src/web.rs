//! Host for a single playground Worker. No files, network, clock or WASI.
//! The only import receives each output line as it is produced, so the page can
//! still show it if the run is stopped, times out or exhausts memory.
//! Each instance owns one source buffer and one UTF-8 JSON result. The JS
//! caller must refresh its memory view after calls that can grow the heap.
use crate::{memory, stack, Config, Core, Event, Host, Program, STANDARD};
use serde_json::json;
use std::{cell::RefCell, fmt::Write};

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<String> = const { RefCell::new(String::new()) };
}

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|source| {
        source.resize(len, 0);
        source.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn result_len() -> usize {
    OUTPUT.with_borrow(String::len)
}

#[link(wasm_import_module = "santa")]
extern "C" {
    fn print(text: *const u8, len: usize);
}

// The page allows 256 MiB. Leave room for the stack, for the copies that a
// result needs and for buffers that move as they grow.
#[global_allocator]
static MEMORY: memory::Counted = memory::Counted;
const LIMIT: usize = 192 << 20;
// What tools/web.sh sets aside in the linear memory.
const STACK: usize = 8 << 20;

struct Browser(String);

impl Browser {
    fn line(&mut self, text: std::fmt::Arguments) {
        let start = self.0.len();
        writeln!(self.0, "{text}").unwrap();
        let line = &self.0[start..self.0.len() - 1];
        // The page copies the bytes before it returns.
        unsafe { print(line.as_ptr(), line.len()) };
    }
}

impl Host for Browser {
    fn puts(&mut self, message: String) {
        self.line(format_args!("{message}"))
    }
    fn event(&mut self, event: Event) {
        match event {
            Event::Script(v, _) => self.line(format_args!("{v}")),
            Event::EndPart(i, v, _) => self.line(format_args!("Part {}: {v}", i + 1)),
            Event::Skip(i) => self.line(format_args!("Test {} skipped", i + 1)),
            Event::EndTest(i, results, passed) => {
                let label = if passed { "passed" } else { "failed" };
                self.line(format_args!("Test {} {label}", i + 1));
                for (part, assertion) in results.iter().enumerate() {
                    if let Some(a) = assertion {
                        if !a.passed() {
                            self.line(format_args!(
                                "Part {} expected {}, got {}",
                                part + 1,
                                a.expected,
                                a.actual
                            ));
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn execute(
    ptr: *const u8,
    len: usize,
    run: impl FnOnce(&[u8], &mut Browser) -> crate::Result<bool>,
) -> *const u8 {
    memory::limit(LIMIT);
    stack::size(STACK);
    let mut host = Browser(String::new());
    let ok = INPUT.with_borrow(|source| {
        if source.as_ptr() != ptr || len != source.len() {
            host.0.push_str("Invalid source buffer");
            return false;
        }
        run(source, &mut host).unwrap_or_else(|err| {
            host.0.push_str(&err.report(None));
            false
        })
    });
    OUTPUT.with_borrow_mut(|output| {
        *output =
            json!({"ok":ok,"output":host.0.strip_suffix('\n').unwrap_or(&host.0)}).to_string();
        output.as_ptr()
    })
}

fn run(program: Program, host: &mut Browser, test: bool) -> crate::Result<bool> {
    if test && program.tests().next().is_none() {
        host.0.push_str("No tests declared");
        return Ok(true);
    }
    program.run(
        host,
        Config {
            test,
            slow: false,
            io: true,
            optimized: true,
        },
        STANDARD,
    )
}

#[no_mangle]
pub extern "C" fn evaluate(ptr: *const u8, len: usize, test: bool) -> *const u8 {
    execute(ptr, len, |source, host| {
        run(Program::compile(source, false)?, host, test)
    })
}

#[no_mangle]
pub extern "C" fn disassemble(ptr: *const u8, len: usize) -> *const u8 {
    execute(ptr, len, |source, host| {
        host.0 = Core::compile(source)?.disassemble();
        Ok(true)
    })
}

// Project files are scoped to this invocation. An import cannot escape
// the virtual root, even if a malformed input supplies an outside key.
fn project(ptr: *const u8, len: usize, test: Option<bool>) -> *const u8 {
    use std::path::Path;
    execute(ptr, len, |bytes, host| {
        let invalid = || {
            crate::Error::new("Import", crate::Pos::START)
                .because("This project has no entry file.")
        };
        let data: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        let files = data["files"].as_object().ok_or_else(invalid)?;
        let entry = Path::new(data["entry"].as_str().ok_or_else(invalid)?);
        let lookup = |path: &Path| {
            if path.is_absolute() || path.starts_with("..") {
                return None;
            }
            Some(files.get(path.to_str()?)?.as_str()?.as_bytes())
        };
        let source = lookup(entry).ok_or_else(invalid)?;
        let read = |path: &Path| lookup(path).map(<[u8]>::to_vec);
        if let Some(test) = test {
            run(
                Program::compile_with_resolver(source, false, Some(entry), read)?,
                host,
                test,
            )
        } else {
            host.0 = Core::compile_with_resolver(source, Some(entry), read)?.disassemble();
            Ok(true)
        }
    })
}

#[no_mangle]
pub extern "C" fn evaluate_files(ptr: *const u8, len: usize, test: bool) -> *const u8 {
    project(ptr, len, Some(test))
}

#[no_mangle]
pub extern "C" fn disassemble_files(ptr: *const u8, len: usize) -> *const u8 {
    project(ptr, len, None)
}
