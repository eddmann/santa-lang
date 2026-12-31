//! How much memory a program may use. A host that installs the counting
//! allocator and sets a limit gets a Resource error in place of an abort.
//!
//! The allocator only counts. It cannot refuse, because Rust ends the process
//! when an allocation fails. The VM therefore compares the total with a mark
//! whenever it builds a value, applies a function or collects a stream. An
//! operation that can turn a small value into a huge one asks beforehand.
use crate::{Error, Pos, Result};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicIsize, Ordering::Relaxed},
};

// Plain loads and stores keep an allocation as cheap as before. Threads that
// allocate at the same time would lose updates, but an engine uses only one.
static USED: AtomicIsize = AtomicIsize::new(0);
static LIMIT: AtomicIsize = AtomicIsize::new(isize::MAX);
// The total at which the VM has to look again.
static MARK: AtomicIsize = AtomicIsize::new(isize::MAX);

/// The system allocator with a running total. Install it with
/// `#[global_allocator]` and call [`limit`] before a run.
pub struct Counted;

// Common allocators add a header and round up. Most values are small, so the
// bare sizes would miss a third of the memory.
#[inline(always)]
fn cost(size: usize) -> isize {
    size as isize + 16
}
#[inline(always)]
fn add(bytes: isize) {
    USED.store(USED.load(Relaxed).wrapping_add(bytes), Relaxed)
}
// Each method passes its arguments on unchanged. Counting never allocates. A
// request that fails stays in the total, so if a host could not read a file
// for lack of memory the program ends in Resource too.
unsafe impl GlobalAlloc for Counted {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        add(cost(layout.size()));
        System.alloc(layout)
    }
    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        add(cost(layout.size()));
        System.alloc_zeroed(layout)
    }
    #[inline]
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        add(-cost(layout.size()));
        System.dealloc(at, layout)
    }
    #[inline]
    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        add(cost(size) - cost(layout.size()));
        System.realloc(at, layout, size)
    }
}

/// Limits the programs that run from now on. The total covers the process, so
/// run one engine at a time.
pub fn limit(bytes: usize) {
    LIMIT.store(bytes.min(isize::MAX as usize) as isize, Relaxed);
    watch();
}
/// Makes the VM look again at its next step.
pub(crate) fn watch() {
    MARK.store(isize::MIN, Relaxed)
}
pub(crate) fn used() -> isize {
    USED.load(Relaxed)
}
#[inline]
pub(crate) fn due() -> bool {
    used() >= MARK.load(Relaxed)
}
/// What the program may still use. Negative over the limit.
pub(crate) fn left() -> isize {
    LIMIT.load(Relaxed).saturating_sub(used())
}
/// The smallest growth that makes another collection worthwhile.
pub(crate) fn step() -> isize {
    LIMIT.load(Relaxed) / 8
}
/// Sets the next mark, or fails if the program is over its limit. The marks
/// come closer together near the limit, but never closer than one step.
pub(crate) fn proceed(p: Pos) -> Result<()> {
    let left = left();
    if left <= 0 {
        return Err(exhausted(p));
    }
    let next = (left / 2).max(step()).min(left);
    MARK.store(used().saturating_add(next), Relaxed);
    Ok(())
}
/// Asks for a large allocation. It may pass the limit by a quarter, because
/// the VM can still collect afterwards.
#[inline]
pub(crate) fn need(bytes: usize, p: Pos) -> Result<()> {
    let limit = LIMIT.load(Relaxed);
    let left = limit.saturating_add(limit / 4).saturating_sub(used());
    if isize::try_from(bytes).is_ok_and(|bytes| bytes <= left) {
        Ok(())
    } else {
        Err(exhausted(p))
    }
}
#[cold]
pub(crate) fn exhausted(p: Pos) -> Error {
    let mib = LIMIT.load(Relaxed) >> 20;
    Error::new("Resource", p).because(format!(
        "The program needs more than its {mib} MiB of memory."
    ))
}
