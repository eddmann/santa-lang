//! The native stack holds every active call. How much one call needs depends
//! on the size of the function and on the library layers around it, so what
//! can nest without limit compares the stack pointer with a floor.
use super::*;
use std::cell::Cell;

/// Room for 1,024 nested user calls of 1 MiB each. The system supplies a page
/// only when a program first reaches it.
const SIZE: usize = 1 << 30;
/// The least, for a process with little address space.
const SMALL: usize = 64 << 20;
/// What the runtime may use without another check. Comparing Sets that nest
/// to their limit needs the most.
const RESERVE: usize = 8 << 20;

thread_local! {
    static FLOOR: Cell<usize> = const { Cell::new(0) };
}
#[inline(always)]
fn pointer() -> usize {
    let here = 0u8; // `&0u8` would be a static
    std::hint::black_box(&here) as *const u8 as usize
}
/// LLVM and the heap need most of a limited address space.
fn size() -> usize {
    let limits = std::fs::read_to_string("/proc/self/limits").unwrap_or_default();
    let space = limits
        .lines()
        .find_map(|line| line.strip_prefix("Max address space"))
        .and_then(|line| line.split_whitespace().next()?.parse::<usize>().ok());
    space.map_or(SIZE, |bytes| (bytes / 8).clamp(SMALL, SIZE))
}
/// Do the work on a thread with a known amount of stack.
pub(super) fn spacious<T: Send + 'static>(work: impl Fn() -> T + Copy + Send + 'static) -> T {
    let spawn = |size| {
        std::thread::Builder::new().stack_size(size).spawn(move || {
            FLOOR.set(pointer() - size + RESERVE);
            work()
        })
    };
    let thread = spawn(size()).or_else(|_| spawn(SMALL)).unwrap();
    thread.join().unwrap()
}
/// The lowest address for the frames of checked calls.
pub(super) fn floor() -> usize {
    FLOOR.get()
}
impl Context {
    /// The bytes left for further calls.
    #[inline(always)]
    pub fn room(&self) -> usize {
        pointer().saturating_sub(self.floor)
    }
    /// Whatever can nest without limit starts with this check.
    #[inline(always)]
    pub fn descend(&self, site: Site) -> R<()> {
        if self.room() == 0 {
            return Err(self.exhausted(site));
        }
        Ok(())
    }
    #[cold]
    pub fn exhausted(&self, site: Site) -> Flow {
        self.anchor(Flow::Code("Resource"), site)
    }
}
