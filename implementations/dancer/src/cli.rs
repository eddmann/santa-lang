//! CLI and streaming adapter. A patch is applied to the in-memory batch
//! document at the same instant it is emitted to the stream.
use super::{
    reader::{Reader, Route},
    runner::PARTS,
    *,
};
use serde_json::{json, Value as Json};
use std::{
    ffi::OsString,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Instant,
};

const HELP: &str = "Dancer — santa-lang 2.0

Usage
  santa [OPTIONS] [--] FILE
  santa [OPTIONS] -e SOURCE
  santa [OPTIONS]                  Read from stdin
  santa check [OPTIONS] [PATH...]   Check source without executing
  santa fmt [OPTIONS] [PATH]       Format Santa source with Tinsel
  santa --version [-o FORMAT]
  santa --help

Options
  -e, --eval SOURCE      Evaluate inline source
  -t, --test             Run tests instead of the solution
  -s, --slow             Include slow tests with --test
  -o, --output FORMAT    text (default), json or jsonl
  -v, --version          Print version
  -h, --help             Print this help";

#[derive(Clone, Copy, Default, PartialEq)]
enum Format {
    #[default]
    Text,
    Json,
    Lines,
}
#[derive(Default)]
struct Options {
    format: Format,
    help: bool,
    version: bool,
    test: bool,
    slow: bool,
    eval: Option<OsString>,
    path: Option<PathBuf>,
}
impl Options {
    fn parse() -> Option<Self> {
        let mut opts = Self::default();
        let mut output = false;
        let mut args = std::env::args_os().skip(1);
        while let Some(a) = args.next() {
            match a.to_str() {
                Some("-h" | "--help") if !opts.help => opts.help = true,
                Some("-v" | "--version") if !opts.version => opts.version = true,
                Some("-s" | "--slow") if !opts.slow => opts.slow = true,
                Some("-t" | "--test") if !opts.test => opts.test = true,
                Some("-e" | "--eval") if opts.eval.is_none() => opts.eval = Some(args.next()?),
                Some("-o" | "--output") if !output => {
                    output = true;
                    opts.format = match args.next()?.to_str()? {
                        "text" => Format::Text,
                        "json" => Format::Json,
                        "jsonl" => Format::Lines,
                        _ => return None,
                    }
                }
                Some("--") => {
                    opts.path = Some(args.next()?.into());
                    break;
                }
                Some(s) if s.starts_with('-') => return None,
                _ => {
                    opts.path = Some(a.into());
                    break;
                }
            }
        }
        if args.next().is_some()
            || opts.path.is_some() && opts.eval.is_some()
            || opts.slow && !opts.test
        {
            return None;
        }
        if opts.help && (opts.version || output) {
            return None;
        }
        if (opts.help || opts.version) && (opts.test || opts.eval.is_some() || opts.path.is_some())
        {
            return None;
        }
        Some(opts)
    }
    fn source(&self) -> io::Result<Vec<u8>> {
        if let Some(path) = &self.path {
            return fs::read(path);
        }
        if let Some(eval) = &self.eval {
            return Ok(eval.as_encoded_bytes().to_vec());
        }
        let mut bytes = vec![];
        io::stdin().read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

fn error(err: &Error) -> Json {
    let locate = |pos: &Pos| {
        let mut at = json!({"line":pos.line,"column":pos.column});
        if let Some(file) = err.file(*pos) {
            at["file"] = json!(file);
        }
        at
    };
    let frames = err.stack.iter().map(|(name, pos)| {
        let mut frame = locate(pos);
        frame["function"] = json!(&**name);
        frame
    });
    json!({"code":err.code,"message":err.message(),
        "location":locate(&err.pos),"stack":frames.collect::<Vec<_>>()})
}
// Without a reader or space for its output a program has nothing left to do,
// and it may otherwise never end.
fn print(text: std::fmt::Arguments) {
    let mut out = io::stdout().lock();
    if let Err(e) = out.write_fmt(text).and_then(|_| out.flush()) {
        if e.kind() != io::ErrorKind::BrokenPipe {
            let _ = writeln!(io::stderr(), "Cannot write output. {e}");
        }
        std::process::exit(1);
    }
}
fn line(text: impl std::fmt::Display) {
    print(format_args!("{text}\n"))
}
fn diagnostic(e: &Error, opts: &Options) {
    if opts.format == Format::Text {
        let entry = opts.path.as_ref().map(|p| p.to_string_lossy());
        eprint!("{}", e.report(entry.as_deref()));
    } else {
        let mut obj = error(e);
        obj["type"] = json!("error");
        line(obj)
    }
}
fn template(program: &Program, opts: &Options) -> Json {
    let mut root = json!({"status":"pending","console":[]});
    if opts.test {
        let tests: Vec<_> = program
            .tests()
            .enumerate()
            .map(|(i, (slow, parts))| {
                let mut test = json!({"index":i+1,"slow":slow,"status":"pending"});
                if !slow || opts.slow {
                    for (name, declared) in PARTS.into_iter().zip(parts) {
                        if declared {
                            test[name] = Json::Null
                        }
                    }
                }
                test
            })
            .collect();
        root["type"] = json!("test");
        root["success"] = Json::Null;
        root["summary"] = json!({"total":tests.len(),"passed":0,"failed":0,"skipped":0});
        root["tests"] = Json::Array(tests);
    } else if program.parts() != [false, false] {
        root["type"] = json!("solution");
        for (name, declared) in PARTS.into_iter().zip(program.parts()) {
            if declared {
                root[name] = json!({"status":"pending","value":null,"duration_ms":null})
            }
        }
    } else {
        root["type"] = json!("script");
        root["value"] = Json::Null;
        root["duration_ms"] = Json::Null;
    }
    root
}

const ORDINALS: [&str; 2] = ["one", "two"];

struct Reporter<'a> {
    reader: Reader<'a>,
    opts: &'a Options,
    format: Format,
    start: Instant,
    root: Json,
    patch: Vec<Json>,
}
impl Reporter<'_> {
    fn replace(&mut self, path: &str, value: Json) {
        if self.format == Format::Lines {
            self.patch
                .push(json!({"op":"replace","path":path,"value":value}))
        }
        *self.root.pointer_mut(path).expect("valid document field") = value;
    }
    fn flush(&mut self) {
        if self.format == Format::Lines {
            line(Json::Array(std::mem::take(&mut self.patch)))
        }
    }
    fn count(&mut self, key: &str) {
        let n = self.root["summary"][key].as_u64().unwrap() + 1;
        self.replace(&format!("/summary/{key}"), json!(n))
    }
    fn finish(&mut self, i: usize, status: &str, count: &str) {
        if self.format == Format::Text {
            line(format_args!("Test {}  {count}", i + 1))
        }
        self.replace(&format!("/tests/{i}/status"), json!(status));
        self.count(count)
    }
    fn failure(&mut self, err: &Error) {
        if self.format == Format::Lines {
            self.replace("/status", json!("error"));
            self.patch
                .push(json!({"op":"add","path":"/error","value":error(err)}));
            self.flush()
        } else {
            diagnostic(err, self.opts)
        }
    }
}
impl Host for Reporter<'_> {
    fn read(&mut self, path: &str) -> Option<String> {
        self.reader.read(path)
    }
    fn puts(&mut self, message: String) {
        let event = json!({"message":message,"timestamp_ms":self.start.elapsed().as_millis()});
        match self.format {
            Format::Lines => {
                self.patch
                    .push(json!({"op":"add","path":"/console/-","value":event}));
                self.flush()
            }
            Format::Json => self.root["console"].as_array_mut().unwrap().push(event),
            Format::Text => line(message),
        }
    }
    fn event(&mut self, event: Event) {
        match event {
            Event::StartPart(i) => self.replace(&format!("/{}/status", PARTS[i]), json!("running")),
            Event::EndPart(i, value, ms) => {
                let part = PARTS[i];
                if self.format == Format::Text {
                    line(format_args!("Part {}  {value}", ORDINALS[i]))
                }
                self.replace(&format!("/{part}/value"), json!(value.to_string()));
                self.replace(&format!("/{part}/duration_ms"), json!(ms));
                self.replace(&format!("/{part}/status"), json!("complete"));
            }
            Event::Skip(i) => self.finish(i, "skipped", "skipped"),
            Event::StartTest(i) => self.replace(&format!("/tests/{i}/status"), json!("running")),
            Event::EndTest(i, assertions, ok) => {
                for (name, a) in PARTS.into_iter().zip(assertions) {
                    if let Some(a) = a {
                        let obj = json!({"expected":a.expected.to_string(),"actual":a.actual.to_string(),"passed":a.passed()});
                        self.replace(&format!("/tests/{i}/{name}"), obj);
                    }
                }
                self.finish(i, "complete", if ok { "passed" } else { "failed" });
                if self.format == Format::Text {
                    for (part, a) in ORDINALS.into_iter().zip(assertions) {
                        if let Some(a) = a.as_ref().filter(|a| !a.passed()) {
                            line(format_args!(
                                "  Part {part}  expected {}, got {}",
                                a.expected, a.actual
                            ))
                        }
                    }
                }
            }
            Event::Script(value, ms) => {
                if self.format == Format::Text {
                    line(value)
                }
                self.replace("/value", json!(value.to_string()));
                self.replace("/duration_ms", json!(ms));
                self.replace("/status", json!("complete"))
            }
            Event::Complete(ok) => {
                if self.root["type"] == "test" {
                    self.replace("/success", json!(ok));
                    if self.format == Format::Text {
                        let t = &self.root["summary"];
                        line(format_args!(
                            "{} total, {} passed, {} failed, {} skipped",
                            t["total"], t["passed"], t["failed"], t["skipped"]
                        ))
                    }
                }
                self.replace("/status", json!("complete"));
            }
        }
        self.flush()
    }
}

#[derive(PartialEq, Clone, Copy)]
pub enum Entry {
    Main,
    Core,
    Inspect,
    Transport,
}
/// Address space for the native stack, of which few programs touch a hundredth.
/// Each of the 1,024 nested user calls that §7.2 requires has 256 KiB, which a
/// call through dozens of lazy stages does not need.
const STACK: usize = 256 << 20;
/// Limited address space is needed for other things too.
fn stack_size() -> usize {
    address_space().map_or(STACK, |bytes| (bytes / 8).clamp(64 << 20, STACK))
}
pub fn main(entry: Entry, route: Route) -> std::process::ExitCode {
    let start = Instant::now();
    let size = stack_size();
    let thread = std::thread::Builder::new()
        .stack_size(size)
        .spawn(move || {
            stack::size(size);
            invoke(entry, route, start)
        })
        .unwrap();
    std::process::ExitCode::from(thread.join().unwrap())
}
pub fn direct(url: &url::Url) -> Option<url::Url> {
    Some(url.clone())
}
/// The first number after the name of a field in a file of the system.
fn bound(path: &str, field: &str) -> Option<usize> {
    let text = fs::read_to_string(path).ok()?;
    let line = text.lines().find_map(|line| line.strip_prefix(field))?;
    line.split_whitespace().next()?.parse().ok()
}
fn address_space() -> Option<usize> {
    bound("/proc/self/limits", "Max address space")
}
/// The memory a program may use, in bytes. Half of what the machine, container
/// or process allows leaves room for one more copy of everything.
fn budget() -> usize {
    let chosen = std::env::var("SANTA_DANCER_MEMORY").ok();
    if let Some(mib) = chosen.and_then(|s| s.parse::<usize>().ok()) {
        if mib > 0 {
            // The standard library alone needs more than one.
            return mib.max(2).saturating_mul(1 << 20);
        }
    }
    // The address space also holds the stack and the libraries, and a growing
    // buffer reserves pages before it uses them.
    let process = address_space()
        .map(|bytes| (bytes.saturating_sub(stack_size() + (192 << 20)) / 3).max(16 << 20));
    [
        bound("/proc/meminfo", "MemTotal:").map(|kib| kib.saturating_mul(512)),
        bound("/sys/fs/cgroup/memory.max", "").map(|n| n / 2),
        bound("/sys/fs/cgroup/memory/memory.limit_in_bytes", "").map(|n| n / 2),
        process,
    ]
    .into_iter()
    .flatten()
    .fold(4 << 30, usize::min)
}
fn invoke(entry: Entry, route: Route, start: Instant) -> u8 {
    memory::limit(budget());
    let Some(opts) = Options::parse() else {
        eprintln!("Invalid arguments. See santa --help");
        return 1;
    };
    let format = opts.format;
    if opts.help {
        line(HELP);
        return 0;
    }
    if opts.version {
        let version = env!("CARGO_PKG_VERSION");
        if format == Format::Text {
            line(format_args!("Dancer {version}"))
        } else {
            line(json!({"reindeer":"Dancer","version":version}))
        }
        return 0;
    }
    // An import may climb out of the directory and back in, which only an
    // absolute entry can recognise as the same file.
    let entry_path = opts
        .path
        .as_ref()
        .map(|p| std::path::absolute(p).unwrap_or_else(|_| p.clone()));
    let source = match opts.source() {
        Ok(src) => src,
        Err(e) => {
            eprintln!("Cannot read source. {e}");
            return 1;
        }
    };
    if entry == Entry::Inspect {
        match Core::compile_with_resolver(&source, entry_path.as_deref(), |p| fs::read(p).ok()) {
            Ok(core) => {
                print(format_args!("{}", core.disassemble()));
                return 0;
            }
            Err(e) => {
                diagnostic(&e, &opts);
                return 2;
            }
        }
    }
    let core = entry == Entry::Core;
    let program = match Program::compile_with_resolver(&source, core, entry_path.as_deref(), |p| {
        fs::read(p).ok()
    }) {
        Ok(program) => program,
        Err(e) => {
            diagnostic(&e, &opts);
            return 2;
        }
    };
    let mut library = STANDARD;
    let custom;
    let mut optimized = true;
    if core {
        if let Some(path) = std::env::var_os("SANTA_CONFORMANCE_LIBRARY") {
            custom = match fs::read(path) {
                Ok(lib) => lib,
                Err(e) => {
                    eprintln!("Cannot load library. {e}");
                    return 1;
                }
            };
            library = &custom;
            optimized = false;
        }
    }
    let base = opts
        .path
        .as_deref()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."));
    let root = template(&program, &opts);
    let mut reporter = Reporter {
        reader: Reader { base, route },
        opts: &opts,
        root,
        format,
        start,
        patch: vec![],
    };
    if format == Format::Lines {
        line(&reporter.root)
    }
    reporter.replace("/status", json!("running"));
    reporter.flush();
    let config = Config {
        test: opts.test,
        slow: opts.slow,
        io: !core,
        optimized,
    };
    match program.run(&mut reporter, config, library) {
        Ok(ok) => {
            if format == Format::Json {
                line(&reporter.root)
            }
            if ok {
                0
            } else {
                3
            }
        }
        Err(e) => {
            reporter.failure(&e);
            2
        }
    }
}
