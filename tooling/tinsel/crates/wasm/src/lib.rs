//! One Tinsel instance per worker. JS writes UTF-8 into alloc's buffer and reads
//! result_len bytes starting at the pointer returned by format_source or check_source.
use std::cell::RefCell;

#[derive(Default)]
struct Buffers {
    input: Vec<u8>,
    output: String,
    ok: bool,
}

thread_local! {
    static BUFFERS: RefCell<Buffers> = RefCell::default();
}

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    BUFFERS.with_borrow_mut(|b| {
        b.input.resize(len, 0);
        b.input.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn format_source() -> *const u8 {
    BUFFERS.with_borrow_mut(|b| {
        let result = tinsel_fmt::format_bytes(&b.input);
        b.ok = result.is_ok();
        b.output = result.unwrap_or_else(|error| error.to_string());
        b.output.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn result_len() -> usize {
    BUFFERS.with_borrow(|b| b.output.len())
}

#[no_mangle]
pub extern "C" fn success() -> bool {
    BUFFERS.with_borrow(|b| b.ok)
}

/// On success the buffer contains the same file record as check --json.
/// A report containing diagnostics is still a successful analysis.
#[no_mangle]
pub extern "C" fn check_source(types: u32) -> *const u8 {
    BUFFERS.with_borrow_mut(|b| {
        match std::str::from_utf8(&b.input) {
            Ok(source) => {
                let report = tinsel_check::check(source, types != 0);
                b.output = tinsel_check::file_report("<playground>", &report).to_string();
                b.ok = true;
            }
            Err(_) => {
                b.output = "invalid UTF-8".into();
                b.ok = false;
            }
        }
        b.output.as_ptr()
    })
}

/// Check a virtual project supplied as UTF-8 JSON in the input buffer.
#[no_mangle]
pub extern "C" fn check_files(types: u32) -> *const u8 {
    BUFFERS.with_borrow_mut(|b| {
        let result = tinsel_check::check_files(&b.input, types != 0);
        b.ok = result.is_ok();
        b.output = result.map(|r| r.to_string()).unwrap_or_else(|e| e);
        b.output.as_ptr()
    })
}
