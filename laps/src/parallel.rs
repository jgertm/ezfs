//! Work that is the same for each of many things, on the threads the
//! build gave the tool.
//!
//! Every pool of every build tool is this one: rayon's, of `threads()`
//! threads, made once: `FLIGHTSIM_THREADS` (a test that tells Bazel
//! `cpu:N` sets it to N), or every core without it. Work shared out from
//! work already shared out starts no threads of its own: it goes on the
//! same threads, which take it as they come free. README, "Threads".
//!
//! The build's actions do not declare their cores to Bazel. Declared
//! (16 to 32 for the steps of the critical path, 8 for the rest), an
//! uncached regional rebuild took 191 s against 179 s with every tool on
//! every core, and 182 s with this pool and nothing declared (2026-11-28,
//! 40 cores): Bazel cannot tell which step is on the critical path and
//! makes it wait for cores behind steps that are not.

use rayon::prelude::*;
use std::sync::OnceLock;

/// The variable a build rule gives a tool its number of threads in.
pub const VARIABLE: &str = "FLIGHTSIM_THREADS";

/// How many threads the tool's work is shared out over:
/// `FLIGHTSIM_THREADS`, or every core of the machine without it.
pub fn threads() -> usize {
    static GIVEN: OnceLock<usize> = OnceLock::new();
    *GIVEN.get_or_init(|| match std::env::var(VARIABLE) {
        Ok(given) => match given.parse::<usize>() {
            Ok(n) if n > 0 => n,
            _ => panic!("{VARIABLE}={given:?}: not a number of threads"),
        },
        Err(_) => std::thread::available_parallelism().map_or(1, |n| n.get()),
    })
}

/// The pool, made on first use with `threads()` threads.
fn pool() -> &'static rayon::ThreadPool {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads())
            .thread_name(|n| format!("laps-{n}"))
            .build()
            .expect("a pool of threads")
    })
}

/// `f` of each of `items` with its place among them, in their order,
/// on the pool's threads. The items are split up as threads come free,
/// so that a few slow ones do not hold the rest back; the result is the
/// same whatever the threads.
pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(usize, &T) -> R + Sync) -> Vec<R> {
    pool().install(|| items.par_iter().enumerate().map(|(n, item)| f(n, item)).collect())
}

/// `map` handing the items out one at a time: for few items of very
/// different sizes.
pub fn map_singly<T: Sync, R: Send>(items: &[T], f: impl Fn(usize, &T) -> R + Sync) -> Vec<R> {
    pool().install(|| items.par_iter().with_max_len(1).enumerate().map(|(n, item)| f(n, item)).collect())
}

/// `f` of 0 to `n`, in order, on the pool's threads.
pub fn map_range<R: Send>(n: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
    pool().install(|| (0..n).into_par_iter().map(&f).collect())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Mutex;

    #[test]
    fn the_results_are_in_the_items_order() {
        let items: Vec<u32> = (0..10_000).collect();
        let doubled = super::map(&items, |n, &item| (n, item * 2));
        assert!(doubled.iter().enumerate().all(|(n, &(at, twice))| at == n && twice == 2 * n as u32));
        assert!(super::map(&[] as &[u32], |_, &item| item).is_empty());
        assert_eq!(super::map_singly(&items, |n, &item| (n, item * 2)), doubled);
        assert_eq!(super::map_range(items.len(), |n| (n, 2 * n as u32)), doubled);
    }

    #[test]
    fn work_inside_work_starts_no_threads_of_its_own() {
        let seen = Mutex::new(HashSet::new());
        let outer: Vec<usize> = (0..64).collect();
        let sums = super::map(&outer, |_, &n| {
            super::map(&outer, |_, &m| {
                seen.lock().unwrap().insert(std::thread::current().id());
                n * m
            })
            .iter()
            .sum::<usize>()
        });
        let total: usize = outer.iter().sum();
        assert!(sums.iter().enumerate().all(|(n, &sum)| sum == n * total));
        assert!(seen.lock().unwrap().len() <= super::threads());
    }
}
