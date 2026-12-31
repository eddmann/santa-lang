//! How deep native calls may go. A Rust program that runs out of stack ends
//! at once, so the VM compares its position with the end of the stack before
//! each step that can lead to another one.
use std::cell::Cell;

// Rust gives a thread 2 MiB unless told otherwise.
thread_local! {
    static SIZE: Cell<usize> = const { Cell::new(2 << 20) };
}
/// Tells the engine how large the stack of the calling thread is. Programs
/// that this thread runs from now on may use nearly all of it.
pub fn size(bytes: usize) {
    SIZE.set(bytes);
}

/// The lowest address that may still start another step.
#[derive(Clone, Copy)]
pub(crate) struct Floor(usize);
impl Floor {
    /// Call it from a point that is close to the start of the thread.
    pub(crate) fn new() -> Self {
        let size = SIZE.get();
        // Room for the native work between two checks. The deepest reads a
        // regular expression with 512 nested groups. It takes 160 KiB, or
        // 1 MiB without optimization.
        let reserve = (size / 4).min(4 << 20);
        Self(here().saturating_sub(size) + reserve)
    }
    #[inline(always)]
    pub(crate) fn reached(self) -> bool {
        here() < self.0
    }
}
#[inline(always)]
fn here() -> usize {
    let mark = 0u8;
    std::hint::black_box(&raw const mark) as usize
}
