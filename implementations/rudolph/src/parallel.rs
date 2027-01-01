//! Bounded work sharing for pure, finite operations. The caller participates
//! and waits for every worker before resuming Santa or unloading native code.
use crate::schema::RANGE_THRESHOLD;
use std::ops::Range;
use std::panic::{catch_unwind, RefUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;

const MAX_THREADS: usize = 8; // includes the caller
const CHUNKS_PER_THREAD: usize = 8;
type Job = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, PartialEq)]
pub(super) enum Failure {
    Unavailable,
    Miss,
}

pub(super) struct Pool {
    threads: usize,
    workers: Mutex<Vec<mpsc::SyncSender<Job>>>,
}

pub(super) fn pool() -> &'static Pool {
    static INSTANCE: OnceLock<Pool> = OnceLock::new();
    INSTANCE.get_or_init(|| Pool::new(thread::available_parallelism().map_or(1, usize::from)))
}

impl Pool {
    pub(super) fn new(threads: usize) -> Self {
        Self {
            threads: threads.clamp(1, MAX_THREADS),
            workers: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn enabled(&self) -> bool {
        self.threads > 1
    }

    // Each worker gets at most one outstanding job. Dynamic chunk claims
    // balance uneven inputs without queuing work proportional to input size.
    pub(super) fn chunks<T: Send + 'static>(
        &self,
        len: usize,
        grain: usize,
        run: impl Fn(Range<usize>) -> Option<T> + Send + Sync + RefUnwindSafe + 'static,
    ) -> Result<Vec<T>, Failure> {
        let threads = self.threads.min(len / grain);
        if threads < 2 {
            return Err(Failure::Unavailable);
        }
        // Concurrent or nested submissions stay on the ordinary path.
        let mut workers = self.workers.try_lock().map_err(|_| Failure::Unavailable)?;
        while workers.len() < threads - 1 {
            let (tx, rx) = mpsc::sync_channel::<Job>(1);
            if crate::stack::worker()
                .spawn(move || {
                    crate::stack::start_worker();
                    for job in rx {
                        job();
                    }
                })
                .is_err()
            {
                break;
            }
            workers.push(tx);
        }
        if workers.is_empty() {
            return Err(Failure::Unavailable);
        }
        let count = (len / grain).min(CHUNKS_PER_THREAD * threads);
        let next = AtomicUsize::new(0);
        let (tx, rx) = mpsc::channel();
        let job: Job = Arc::new(move || loop {
            let i = next.fetch_add(1, Relaxed);
            if i >= count {
                break;
            }
            // Split the remainder across the first chunks, without
            // overflowing even when len is close to usize::MAX.
            let offset = |k: usize| k * (len / count) + k.min(len % count);
            match catch_unwind(|| run(offset(i)..offset(i + 1)))
                .ok()
                .flatten()
            {
                Some(result) => {
                    if tx.send((i, result)).is_err() {
                        break;
                    }
                }
                None => {
                    next.store(count, Relaxed);
                    break;
                }
            }
        });
        for worker in workers.iter().take(threads - 1) {
            let _ = worker.send(job.clone());
        }
        job();
        drop(job);
        // Only the job owns a sender. Drain to disconnect even on a guard
        // miss, so no worker can still be executing a borrowed JIT function.
        let mut results: Vec<_> = (0..count).map(|_| None).collect();
        for (i, result) in rx {
            results[i] = Some(result);
        }
        results
            .into_iter()
            .collect::<Option<_>>()
            .ok_or(Failure::Miss)
    }
}

type Kernel = unsafe extern "C" fn(i64, i64, i64) -> usize;

// Only checked integer sums and counts can be combined this way. Zero is
// the compiler's bailout sentinel. A failed chunk or combine requests
// ordinary execution from the original operands, with no partial result.
const RANGE_GRAIN: usize = 1 << 16;
// A kernel cannot be interrupted mid-chunk. Avoid speculative work that
// could delay an early failure by trillions of iterations on huge ranges.
const RANGE_MAX: usize = 1 << 30;

/// The compiler supplies pure, context-free native code for the duration
/// of this synchronous call. Its two endpoints are inclusive.
#[no_mangle]
pub(super) unsafe extern "C" fn st_parallel_range(
    first: i64,
    last: i64,
    step: i64,
    kernel: Kernel,
) -> usize {
    if step == 0 || (first != last && (step > 0) != (first < last)) {
        return 0;
    }
    let Some(len) = (first.abs_diff(last) / step.unsigned_abs()).checked_add(1) else {
        return 0;
    };
    let len = len as usize;
    let at = move |i: usize| (first as i128 + step as i128 * i as i128) as i64;
    if !(RANGE_THRESHOLD..=RANGE_MAX).contains(&len) || !pool().enabled() {
        return kernel(first, at(len - 1), step);
    }
    let parts = pool().chunks(len, RANGE_GRAIN, move |r| {
        let word = kernel(at(r.start), at(r.end - 1), step);
        (word >> 63 != 0).then_some(((word << 1) as i64) >> 1)
    });
    let parts = match parts {
        Ok(parts) => parts,
        Err(Failure::Unavailable) => return kernel(first, at(len - 1), step),
        Err(Failure::Miss) => return 0,
    };
    let total: i128 = parts.into_iter().map(i128::from).sum();
    if (-(1i128 << 62)..(1i128 << 62)).contains(&total) {
        total as usize | 1 << 63
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    #[test]
    fn admission_reuse_and_nesting() {
        let single = Pool::new(1);
        assert_eq!(single.chunks(10_000, 2, Some), Err(Failure::Unavailable));
        assert!(single.workers.lock().unwrap().is_empty());
        assert_eq!(Pool::new(usize::MAX).threads, MAX_THREADS);

        let pool = Arc::new(Pool::new(2));
        assert_eq!(pool.chunks(7, 4, Some), Err(Failure::Unavailable));
        assert!(pool.workers.lock().unwrap().is_empty());
        let pair = || {
            let gate = Barrier::new(2);
            let inner = pool.clone();
            let mut threads = pool
                .chunks(2, 1, move |_| {
                    gate.wait(); // both chunks must actually run at once
                    assert_eq!(inner.chunks(2, 1, Some), Err(Failure::Unavailable));
                    Some(thread::current().id())
                })
                .unwrap();
            threads.retain(|id| *id != thread::current().id());
            assert_eq!(threads.len(), 1);
            threads[0]
        };
        assert_eq!(pair(), pair());
    }

    #[test]
    fn worker_panic_discards_the_batch_and_leaves_the_pool_usable() {
        let pool = Pool::new(2);
        let caller = thread::current().id();
        let gate = Barrier::new(2);
        let result = pool.chunks(2, 1, move |r| {
            gate.wait();
            if thread::current().id() != caller {
                panic!("failed speculative task");
            }
            Some(r)
        });
        assert_eq!(result, Err(Failure::Miss));
        assert_eq!(pool.chunks(2, 1, Some).unwrap(), [0..1, 1..2]);
    }

    #[test]
    fn bounded_chunks_order_and_guard_miss() {
        let pool = Pool::new(3);
        let chunks = pool.chunks(usize::MAX, 1, Some).unwrap();
        assert_eq!(chunks.len(), 3 * CHUNKS_PER_THREAD);
        assert_eq!(chunks[0].start, 0);
        assert!(chunks.windows(2).all(|w| w[0].end == w[1].start));
        assert_eq!(chunks.last().unwrap().end, usize::MAX);
        assert_eq!(
            pool.chunks(101, 2, |r| (!r.contains(&47)).then_some(r)),
            Err(Failure::Miss)
        );
        let values: Vec<_> = pool
            .chunks(101, 2, Some)
            .unwrap()
            .into_iter()
            .flatten()
            .collect();
        assert_eq!(values, (0..101).collect::<Vec<_>>());
    }

    #[test]
    fn aligned_inclusive_bounds_and_tags() {
        extern "C" fn endpoints(first: i64, last: i64, step: i64) -> usize {
            let count = first.abs_diff(last) / step.unsigned_abs() + 1;
            let total = (first as i128 + last as i128) * count as i128 / 2;
            total as usize | 1 << 63
        }
        let sum = |first, last, step| unsafe { st_parallel_range(first, last, step, endpoints) };
        assert_eq!(sum(2, 13, 3), (1 << 63) | 26);
        assert_eq!(sum(2, -9, -3), (-10i64) as usize);
        assert_eq!(sum(2, 2, -3), (1 << 63) | 2);
        assert_eq!(sum(2, -9, 1), 0);
        assert_eq!(sum(2, 9, 0), 0);
        assert_eq!(sum(i64::MIN, i64::MAX, 1), 0);
        assert_eq!(sum(2_000_000, -2_000_001, -3), (1 << 63) | 666_667);
    }
}
