//! Compile in-process via LLVM. Use ORC for one-shot programs and the system
//! linker only for persistent executables and cached shared objects.
use super::*;
use libloading::Library;
use report::{Place, Report};
use runner::print;
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Instant,
};
const VERSION: &str = env!("CARGO_PKG_VERSION");
const STANDARD: &str = include_str!(concat!(env!("OUT_DIR"), "/standard.santa"));
const HELP: &str = "Rudolph — santa-lang 2.0 native compiler
Usage: santa [options] [--] FILE
       santa [options] -e SOURCE
       santa [options]                (read stdin)
  -e, --eval SOURCE     compile inline source
  -t, --test            run test sections
  -s, --slow            include slow tests
  -o, --output FORMAT   text, json or jsonl
  -v, --version         show implementation version
  -h, --help            show usage
      --emit-santa-ir FILE  save optimized Santa IR
      --emit-llvm FILE  save LLVM IR
      --compile FILE    build standalone executable";
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Cli,
    Core,
    Transport,
    Native,
}
#[derive(Default)]
struct Options {
    eval: Option<String>,
    file: Option<PathBuf>,
    test: bool,
    slow: bool,
    format: String,
    version: bool,
    help: bool,
    compile: Option<PathBuf>,
    emit: Option<PathBuf>,
    listing: Option<PathBuf>,
}
type D<T> = Result<T, String>;
fn text(arg: OsString) -> D<String> {
    arg.into_string()
        .map_err(|_| "argument is not valid UTF-8".into())
}
fn usage<T>() -> D<T> {
    Err("invalid invocation (use --help)".into())
}
impl Options {
    fn parse(mode: Mode) -> D<Self> {
        let mut a = env::args_os().skip(1);
        let mut o = Self::default();
        let mut count = 0;
        while let Some(arg) = a.next() {
            count += 1;
            // A path can hold any bytes, unlike the other arguments.
            if !arg.as_encoded_bytes().starts_with(b"-") {
                o.file = Some(arg.into());
                if a.next().is_some() {
                    return usage();
                }
                break;
            }
            let arg = text(arg)?;
            let mut next = || a.next().ok_or_else(|| format!("missing value for {arg}"));
            match &*arg {
                "-o" | "--output" if o.format.is_empty() => {
                    o.format = text(next()?)?;
                    if !matches!(&*o.format, "text" | "json" | "jsonl") {
                        return usage();
                    }
                }
                "-s" | "--slow" if !o.slow => o.slow = true,
                "-t" | "--test" if !o.test => o.test = true,
                "-v" | "--version" if !o.version => o.version = true,
                "-h" | "--help" if !o.help => o.help = true,
                "-e" | "--eval" if o.eval.is_none() => o.eval = Some(text(next()?)?),
                "--compile" if mode == Mode::Cli && o.compile.is_none() => {
                    o.compile = Some(next()?.into())
                }
                "--emit-santa-ir" if mode == Mode::Cli && o.listing.is_none() => {
                    o.listing = Some(next()?.into())
                }
                "--emit-llvm" if mode == Mode::Cli && o.emit.is_none() => {
                    o.emit = Some(next()?.into())
                }
                "--" => {
                    o.file = Some(next()?.into());
                    if a.next().is_some() {
                        return usage();
                    }
                }
                _ => return usage(),
            }
        }
        if (o.help && count != 1)
            || (o.version && count != 1 + (!o.format.is_empty()) as usize)
            || (o.eval.is_some() && o.file.is_some())
            || (o.slow && !o.test)
            || (o.test
                && (mode == Mode::Core
                    || o.compile.is_some()
                    || o.emit.is_some()
                    || o.listing.is_some()))
            || (mode == Mode::Native && (o.file.is_some() || o.eval.is_some()))
        {
            return usage();
        }
        if o.format.is_empty() {
            o.format = "text".into()
        }
        Ok(o)
    }
    fn info(&self, mode: Mode) -> bool {
        if self.help {
            if mode == Mode::Native {
                print("Compiled Santa program [-t|--test] [-s|--slow] [-o|--output text|json|jsonl] [-v|--version] [-h|--help]")
            } else {
                print(HELP);
                if mode == Mode::Cli {
                    print("\nsanta fmt [args...]     format Santa with Tinsel");
                    print("santa check [args...]   analyze Santa with Tinsel");
                }
            }
        } else if self.version {
            if self.format == "text" {
                print(format_args!("Rudolph {VERSION}"))
            } else {
                print(json!({"reindeer":"Rudolph","version":VERSION}))
            }
        } else {
            return false;
        }
        true
    }
    fn output(&self, mode: Mode, start: Instant) -> runner::Output {
        let base = self
            .file
            .as_deref()
            .and_then(Path::parent)
            .unwrap_or(Path::new("."))
            .to_owned();
        runner::Output {
            base,
            mock: mode == Mode::Transport,
            format: self.format.clone(),
            start,
            sources: Default::default(),
            doc: Json::Null,
        }
    }
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

extern "C" {
    static santa_std_data: u8;
    static santa_std_code: u8;
}
fn standard(specialize_library: bool) -> Rc<Module> {
    unsafe {
        Module::load(
            (&raw const santa_std_data).cast(),
            (&raw const santa_std_code).cast(),
            specialize_library,
        )
    }
}
fn link_object(object: &[u8], path: &Path, link: bool) -> D<()> {
    let tmp = tempfile::tempdir().map_err(err)?;
    let input = tmp.path().join("main.o");
    fs::write(&input, object).map_err(err)?;
    let mut cmd = Command::new(env::var_os("CC").unwrap_or("cc".into()));
    cmd.arg(&input);
    if link {
        let runtime = env::current_exe()
            .map_err(err)?
            .with_file_name("libsanta_runtime.a");
        if !runtime.exists() {
            return Err("missing libsanta_runtime.a, build with cargo build --release".into());
        }
        // Discard unreachable compiler sections and dependency debug
        // information. Retain symbols for standalone CPU profiling.
        #[cfg(target_os = "linux")]
        cmd.arg("-Wl,--gc-sections,-S");
        cmd.arg(runtime).args(["-lm", "-ldl", "-lpthread"]);
    } else {
        // Caching is optional, so its failures are not the user's concern.
        cmd.args(["-nostdlib", "-shared"])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
    }
    let status = cmd
        .arg("-o")
        .arg(path)
        .status()
        .map_err(|e| format!("starting linker: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("linker failed with {status}"))
    }
}
// Validate the entire request before staging anything. Canonicalize only
// the parent, so a dangling symlink also counts as an occupied destination.
fn output_path(path: &Path) -> D<PathBuf> {
    let invalid = || format!("invalid output path: {}", path.display());
    let name = path.file_name().ok_or_else(invalid)?;
    if !path
        .as_os_str()
        .as_encoded_bytes()
        .ends_with(name.as_encoded_bytes())
    {
        return Err(invalid());
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dest = parent
        .canonicalize()
        .map_err(|e| format!("{}: {e}", parent.display()))?
        .join(name);
    match dest.symlink_metadata() {
        Ok(_) => Err(format!("output already exists: {}", path.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(dest),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}
enum Artifact<'a> {
    Text(&'a str),
    Executable(&'a str),
}
fn emit_outputs(outputs: [(Option<PathBuf>, Artifact<'_>); 3]) -> D<()> {
    let mut jobs = Vec::new();
    for (path, artifact) in outputs {
        let Some(path) = path else { continue };
        let dest = output_path(&path)?;
        if jobs.iter().any(|(other, _)| *other == dest) {
            return Err(format!("duplicate output: {}", path.display()));
        }
        jobs.push((dest, artifact));
    }
    // Never give the linker a user-owned path. Keep each staged file on
    // its target filesystem and finish all generation before publishing.
    let mut staged = Vec::new();
    for (dest, artifact) in jobs {
        let dir = tempfile::tempdir_in(dest.parent().unwrap()).map_err(err)?;
        let temp = dir.path().join("output");
        match artifact {
            Artifact::Text(text) => fs::write(&temp, text).map_err(err)?,
            Artifact::Executable(ir) => link_object(&llvm::object(ir, true)?, &temp, true)?,
        }
        staged.push((dest, dir));
    }
    for (dest, dir) in staged {
        // Atomic, exclusive creation even if a file appeared after preflight.
        fs::hard_link(dir.path().join("output"), &dest)
            .map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    Ok(())
}
fn native_ir(ir: &str) -> String {
    format!("{ir}\ndeclare i32 @santa_start(ptr, ptr)\ndefine i32 @main() {{\n  %exit = call i32 @santa_start(ptr @santa_data, ptr @santa_code)\n  ret i32 %exit\n}}\n")
}
#[allow(dead_code)] // Drop only after the last generated function returns.
enum Image {
    Jit(llvm::Jit),
    Cached(Library),
}
fn shared(ir: &str, library: bool, cache: Option<cache::Cache>) -> D<(Image, Rc<Module>)> {
    let object = llvm::object(ir, false)?;
    if let Some(cache) = cache {
        let linked = || {
            let tmp = tempfile::tempdir().map_err(err)?;
            let path = tmp.path().join("module.so");
            link_object(&object, &path, false)?;
            let image = load_shared(&path, library)?;
            let _ = cache.publish(&path);
            D::Ok(image)
        };
        // Without a linker or writable storage the program still runs.
        if let Ok(image) = linked() {
            return Ok(image);
        }
    }
    let jit = llvm::Jit::new(&object)?;
    let (data, code) = if library {
        (c"santa_std_data", c"santa_std_code")
    } else {
        (c"santa_data", c"santa_code")
    };
    let module = unsafe { Module::load(jit.lookup(data)? as _, jit.lookup(code)? as _, false) };
    Ok((Image::Jit(jit), module))
}
fn load_shared(path: &Path, library: bool) -> D<(Image, Rc<Module>)> {
    let (data, code) = if library {
        ("santa_std_data", "santa_std_code")
    } else {
        ("santa_data", "santa_code")
    };
    unsafe {
        let lib = Library::new(path).map_err(err)?;
        let module = Module::load(
            *lib.get::<*const i8>(data.as_bytes()).map_err(err)?,
            *lib.get::<*const Native>(code.as_bytes()).map_err(err)?,
            false,
        );
        Ok((Image::Cached(lib), module))
    }
}
fn cached(cache: &Option<cache::Cache>, library: bool) -> Option<(Image, Rc<Module>)> {
    let path = cache.as_ref()?.get()?;
    // A private cache can be on a noexec mount. Preserve the temporary
    // copy route in that case, then treat an unreadable ELF as a miss.
    if let Ok(image) = load_shared(&path, library) {
        return Some(image);
    }
    let dir = tempfile::tempdir().ok()?;
    let copy = dir.path().join("module.so");
    fs::copy(path, &copy).ok()?;
    load_shared(&copy, library).ok()
}
// The embedded object contains ordinary compiled Santa definitions. Only
// the runtime dispatcher and assoc assignment may replace them. An explicit
// source request always disables both, even when we can reuse the object.
fn load_library(path: Option<&Path>) -> D<(Option<Image>, Rc<Module>)> {
    let Some(path) = path else {
        return Ok((None, standard(true)));
    };
    let source = fs::read_to_string(path).map_err(err)?;
    if source == STANDARD {
        return Ok((None, standard(false)));
    }
    let cache = cache::Cache::open("library", &source);
    if let Some((guard, module)) = cached(&cache, true) {
        return Ok((Some(guard), module));
    }
    let ir = compiler::compile(&source, true, true).map_err(|e| e.message)?;
    let (guard, module) = shared(&ir, true, cache)?;
    Ok((Some(guard), module))
}

fn rejected(e: parse::ParseError, at: Place, output: &runner::Output) -> i32 {
    let report = Report {
        code: e.code,
        message: e.message,
        at,
        stack: vec![],
    };
    runner::report(&report, &output.sources, &output.format)
}
fn execute(mode: Mode, start: Instant, native: Option<(usize, usize)>) -> D<i32> {
    let o = Options::parse(mode)?;
    if o.info(mode) {
        return Ok(0);
    }
    let mut output = o.output(mode, start);
    if let Some((data, code)) = native {
        let module = unsafe { Module::load(data as _, code as _, false) };
        let mut texts = module.data.texts.iter().cloned();
        let files = module.data.sources.iter().map(|(_, file)| file.clone());
        output.sources = report::Sources {
            entry: module.data.entry.clone(),
            text: texts.next(),
            imports: files.zip(texts).collect(),
        };
        return Ok(runner::run(
            output,
            standard(true),
            module,
            o.test,
            o.slow,
            true,
        ));
    }
    output.sources.entry = o.file.as_ref().map(|path| path.display().to_string());
    let bytes = if let Some(path) = &o.file {
        fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?
    } else if let Some(text) = o.eval {
        text.into_bytes()
    } else {
        let mut b = vec![];
        io::stdin().read_to_end(&mut b).map_err(err)?;
        b
    };
    let source = match std::str::from_utf8(&bytes) {
        Ok(s) => s,
        Err(e) => {
            let n = e.valid_up_to();
            let pos = schema::site(std::str::from_utf8(&bytes[..n]).unwrap(), n);
            let e = parse::ParseError::encoding(n);
            return Ok(rejected(e, Place::new(pos, None), &output));
        }
    };
    output.sources.text = Some(source.to_owned());
    let mut listing = String::new();
    let emitting = o.compile.is_some() || o.emit.is_some() || o.listing.is_some();
    let optimized = mode == Mode::Cli && env::var_os("SANTA_RUDOLPH_GENERAL").is_none();
    let solving = optimized && !o.test && !emitting;
    let kind = match mode {
        Mode::Cli if solving => "solution",
        Mode::Cli if optimized => "standalone",
        Mode::Cli => "general",
        Mode::Core => "core",
        Mode::Transport => "transport",
        Mode::Native => unreachable!(),
    };
    // A hit reuses validated code only. Always recreate the program
    // state and resolve the library and host inputs for this invocation.
    // The single-source cache key cannot validate dependencies. Any
    // possible import requires checking the current files before execution.
    let cache = if emitting || source.contains("import") {
        None
    } else {
        cache::Cache::open(kind, source)
    };
    let override_path = match mode {
        Mode::Core => env::var_os("SANTA_CONFORMANCE_LIBRARY"),
        _ => None,
    };
    if let Some((_guard, module)) = cached(&cache, false) {
        let (_library_guard, library) = load_library(override_path.as_deref().map(Path::new))?;
        return Ok(runner::run(
            output,
            library,
            module,
            o.test,
            o.slow,
            mode != Mode::Core,
        ));
    }
    let mut imports = vec![];
    let options = compiler::Options {
        core: mode == Mode::Core,
        optimize: emitting || optimized,
        solve_only: solving,
        dump: o.listing.is_some().then_some(&mut listing),
        embed: emitting.then(|| output.sources.entry.clone()),
        imports: Some(&mut imports),
        ..Default::default()
    };
    // Without the working directory `../here/x.santa` and `x.santa` differ.
    let entry = o.file.as_deref().map(std::path::absolute);
    let entry = entry.transpose().map_err(err)?;
    let generated = compiler::lower(source, options, entry.as_deref(), &mut |path| {
        fs::read(path).ok()
    });
    output.sources.imports = imports;
    let ir = match generated {
        Ok(ir) => ir,
        Err(e) => {
            let (site, file) = match &e.site {
                Some((site, file)) => (*site, Some(file.as_str())),
                None => (schema::site(source, e.at), None),
            };
            let at = Place::new(site, file);
            return Ok(rejected(e, at, &output));
        }
    };
    if emitting {
        let ir = native_ir(&ir);
        emit_outputs([
            (o.listing, Artifact::Text(&listing)),
            (o.emit, Artifact::Text(&ir)),
            (o.compile, Artifact::Executable(&ir)),
        ])?;
        return Ok(0);
    }
    let (_library_guard, library) = load_library(override_path.as_deref().map(Path::new))?;
    let (_guard, module) = shared(&ir, false, cache)?;
    Ok(runner::run(
        output,
        library,
        module,
        o.test,
        o.slow,
        mode != Mode::Core,
    ))
}
fn threaded(mode: Mode, native: Option<(usize, usize)>) -> i32 {
    let start = Instant::now();
    let run = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || execute(mode, start, native))
        .unwrap();
    match run.join().unwrap() {
        Ok(status) => status,
        Err(message) => {
            runner::complain(format_args!("santa: {message}"));
            1
        }
    }
}
pub fn main(mode: Mode) -> ! {
    frame::retain_exports();
    std::process::exit(threaded(mode, None))
}
/// Entry point invoked by the main function in linked LLVM modules.
#[no_mangle]
extern "C" fn santa_start(data: *const i8, code: *const Native) -> i32 {
    threaded(Mode::Native, Some((data as usize, code as usize)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_library_override_disables_native_replacements() {
        let original = load_library(None).unwrap().1;
        assert!(original.specialize_library);

        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../stdlib/standard.santa");
        let (guard, reference) = load_library(Some(&path)).unwrap();
        assert!(
            guard.is_none(),
            "identical source reuses the compiled object"
        );
        assert!(!reference.specialize_library);
        assert!(reference.data.library, "keep library call-site attribution");

        let missing = tempfile::tempdir().unwrap();
        assert!(load_library(Some(&missing.path().join("missing.santa"))).is_err());
    }
}
