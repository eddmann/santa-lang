//! LLVM 19 C API. Load it on first compilation only. A linked program and a
//! cache hit can run on machines without LLVM. Opaque handles never escape
//! this module. Each compilation has its own context and target machine.
use libloading::Library;
use std::{
    env,
    ffi::{c_char, c_void, CStr},
    ptr::null_mut,
    sync::OnceLock,
};

type P = *mut c_void;
type S = *const c_char;
type R<T> = Result<T, String>;

macro_rules! api {
    ($($name:ident($($arg:ty),*) $(-> $ret:ty)?;)+) => {
        #[allow(non_snake_case)]
        struct Api {
            $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)+
            _library: Library,
        }
        impl Api {
            unsafe fn load() -> R<Self> {
                let path = env::var_os("SANTA_LLVM").unwrap_or_else(|| "libLLVM.so.19.1".into());
                let lib = Library::new(path).map_err(|e| format!("loading LLVM 19 (set SANTA_LLVM): {e}"))?;
                let api = Self {
                    $($name: *lib.get(stringify!($name).as_bytes()).map_err(|e| e.to_string())?,)+
                    _library: lib,
                };
                (api.LLVMInitializeX86TargetInfo)();
                (api.LLVMInitializeX86Target)();
                (api.LLVMInitializeX86TargetMC)();
                (api.LLVMInitializeX86AsmPrinter)();
                (api.LLVMInitializeX86AsmParser)();
                Ok(api)
            }
        }
    }
}
api! {
    LLVMInitializeX86TargetInfo();
    LLVMInitializeX86Target();
    LLVMInitializeX86TargetMC();
    LLVMInitializeX86AsmPrinter();
    LLVMInitializeX86AsmParser();
    LLVMContextCreate() -> P;
    LLVMContextDispose(P);
    LLVMCreateMemoryBufferWithMemoryRangeCopy(S,usize,S) -> P;
    LLVMParseIRInContext(P,P,*mut P,*mut S) -> i32;
    LLVMVerifyModule(P,i32,*mut S) -> i32;
    LLVMDisposeMessage(S);
    LLVMDisposeModule(P);
    LLVMGetTargetFromTriple(S,*mut P,*mut S) -> i32;
    LLVMCreateTargetMachine(P,S,S,S,i32,i32,i32) -> P;
    LLVMDisposeTargetMachine(P);
    LLVMSetTarget(P,S);
    LLVMCreateTargetDataLayout(P) -> P;
    LLVMSetModuleDataLayout(P,P);
    LLVMDisposeTargetData(P);
    LLVMCreatePassBuilderOptions() -> P;
    LLVMDisposePassBuilderOptions(P);
    LLVMRunPasses(P,S,P,P) -> P;
    LLVMGetErrorMessage(P) -> S;
    LLVMDisposeErrorMessage(S);
    LLVMTargetMachineEmitToMemoryBuffer(P,P,i32,*mut S,*mut P) -> i32;
    LLVMGetBufferStart(P) -> S;
    LLVMGetBufferSize(P) -> usize;
    LLVMDisposeMemoryBuffer(P);
    LLVMOrcCreateLLJIT(*mut P,P) -> P;
    LLVMOrcDisposeLLJIT(P) -> P;
    LLVMOrcLLJITGetMainJITDylib(P) -> P;
    LLVMOrcLLJITGetGlobalPrefix(P) -> c_char;
    LLVMOrcCreateDynamicLibrarySearchGeneratorForProcess(*mut P,c_char,P,P) -> P;
    LLVMOrcJITDylibAddGenerator(P,P);
    LLVMOrcLLJITAddObjectFile(P,P,P) -> P;
    LLVMOrcLLJITLookup(P,*mut u64,S) -> P;
}
fn api() -> R<&'static Api> {
    static API: OnceLock<R<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe { Api::load() })
        .as_ref()
        .map_err(Clone::clone)
}
struct Owned(P, unsafe extern "C" fn(P));
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
impl Api {
    unsafe fn check(&self, code: i32, msg: S) -> R<()> {
        if msg.is_null() {
            return if code == 0 {
                Ok(())
            } else {
                Err("LLVM compilation failed".into())
            };
        }
        let text = CStr::from_ptr(msg).to_string_lossy().into_owned();
        (self.LLVMDisposeMessage)(msg);
        if code == 0 {
            Ok(())
        } else {
            Err(text)
        }
    }
    unsafe fn error(&self, e: P) -> R<()> {
        if e.is_null() {
            return Ok(());
        }
        let msg = (self.LLVMGetErrorMessage)(e);
        let text = CStr::from_ptr(msg).to_string_lossy().into_owned();
        (self.LLVMDisposeErrorMessage)(msg);
        Err(text)
    }
}
pub fn object(ir: &str, optimize: bool) -> R<Vec<u8>> {
    // For whole loops and range reductions the JIT should keep induction and scalar
    // state in registers as well. Restrict extra pass latency to modules
    // carrying the emitter's loop marker. Source strings are hex-escaped.
    let bulk = !optimize
        && (ir.contains("\n  ; whole integer each\n")
            || ir.contains("declare i64 @st_parallel_range("));
    let a = api()?;
    unsafe {
        let ctx = Owned((a.LLVMContextCreate)(), a.LLVMContextDispose);
        let buf = (a.LLVMCreateMemoryBufferWithMemoryRangeCopy)(
            ir.as_ptr().cast(),
            ir.len(),
            c"santa".as_ptr(),
        );
        let mut module = null_mut();
        let mut msg = std::ptr::null();
        // The parser consumes buf even on failure. ReturnStatusAction = 2.
        a.check(
            (a.LLVMParseIRInContext)(ctx.0, buf, &mut module, &mut msg),
            msg,
        )?;
        let _module = Owned(module, a.LLVMDisposeModule);
        msg = std::ptr::null();
        a.check((a.LLVMVerifyModule)(module, 2, &mut msg), msg)?;
        let triple = c"x86_64-unknown-linux-gnu".as_ptr();
        let mut target = null_mut();
        msg = std::ptr::null();
        a.check(
            (a.LLVMGetTargetFromTriple)(triple, &mut target, &mut msg),
            msg,
        )?;
        // Default or no codegen optimizations, PIC relocation, default code model.
        let tm = (a.LLVMCreateTargetMachine)(
            target,
            triple,
            c"generic".as_ptr(),
            c"".as_ptr(),
            if optimize || bulk { 2 } else { 0 },
            2,
            0,
        );
        if tm.is_null() {
            return Err("LLVM target machine unavailable".into());
        }
        let _tm = Owned(tm, a.LLVMDisposeTargetMachine);
        (a.LLVMSetTarget)(module, triple);
        let layout = Owned((a.LLVMCreateTargetDataLayout)(tm), a.LLVMDisposeTargetData);
        (a.LLVMSetModuleDataLayout)(module, layout.0);
        if optimize || bulk {
            let passes = if optimize {
                c"default<O2>"
            } else {
                c"function(instcombine<no-verify-fixpoint>,simplifycfg,early-cse,instcombine<no-verify-fixpoint>,simplifycfg)"
            };
            let opts = Owned(
                (a.LLVMCreatePassBuilderOptions)(),
                a.LLVMDisposePassBuilderOptions,
            );
            a.error((a.LLVMRunPasses)(module, passes.as_ptr(), tm, opts.0))?;
        }
        let mut obj = null_mut();
        msg = std::ptr::null();
        a.check(
            (a.LLVMTargetMachineEmitToMemoryBuffer)(tm, module, 1, &mut msg, &mut obj),
            msg,
        )?;
        let _obj = Owned(obj, a.LLVMDisposeMemoryBuffer);
        Ok(std::slice::from_raw_parts(
            (a.LLVMGetBufferStart)(obj).cast(),
            (a.LLVMGetBufferSize)(obj),
        )
        .to_vec())
    }
}

pub struct Jit(&'static Api, P);
impl Drop for Jit {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.error((self.0.LLVMOrcDisposeLLJIT)(self.1));
        }
    }
}
impl Jit {
    pub fn new(bytes: &[u8]) -> R<Self> {
        let a = api()?;
        unsafe {
            let mut j = null_mut();
            a.error((a.LLVMOrcCreateLLJIT)(&mut j, null_mut()))?;
            let guard = Self(a, j);
            let dylib = (a.LLVMOrcLLJITGetMainJITDylib)(j);
            let mut generator = null_mut();
            a.error((a.LLVMOrcCreateDynamicLibrarySearchGeneratorForProcess)(
                &mut generator,
                (a.LLVMOrcLLJITGetGlobalPrefix)(j),
                null_mut(),
                null_mut(),
            ))?;
            (a.LLVMOrcJITDylibAddGenerator)(dylib, generator);
            let buf = (a.LLVMCreateMemoryBufferWithMemoryRangeCopy)(
                bytes.as_ptr().cast(),
                bytes.len(),
                c"santa.o".as_ptr(),
            );
            // ORC takes ownership of buf.
            a.error((a.LLVMOrcLLJITAddObjectFile)(j, dylib, buf))?;
            Ok(guard)
        }
    }
    pub fn lookup(&self, name: &CStr) -> R<usize> {
        let mut address = 0;
        unsafe {
            self.0.error((self.0.LLVMOrcLLJITLookup)(
                self.1,
                &mut address,
                name.as_ptr(),
            ))?
        }
        Ok(address as usize)
    }
}
