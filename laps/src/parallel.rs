//! Work that is the same for each of many things, on every core.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// `f` of each of `items` with its place among them, in their order.
/// The threads take the items a block at a time from a queue, so that a
/// few slow ones do not hold a thread's whole share back; the result is
/// the same whatever the threads.
pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(usize, &T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(items.len().max(1));
    // Blocks small enough to share the slow ones out, large enough that
    // the queue is not the work.
    let block = (items.len() / (threads * 16)).clamp(1, 1024);
    let blocks: Vec<Mutex<Vec<R>>> = (0..items.len().div_ceil(block)).map(|_| Mutex::new(Vec::new())).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    let Some(done) = blocks.get(n) else { break };
                    let from = n * block;
                    let made: Vec<R> = items[from..(from + block).min(items.len())].iter().enumerate().map(|(k, item)| f(from + k, item)).collect();
                    *done.lock().expect("one thread a block") = made;
                }
            });
        }
    });
    blocks.into_iter().flat_map(|block| block.into_inner().expect("no thread panicked")).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_results_are_in_the_items_order() {
        let items: Vec<u32> = (0..10_000).collect();
        let doubled = super::map(&items, |n, &item| (n, item * 2));
        assert!(doubled.iter().enumerate().all(|(n, &(at, twice))| at == n && twice == 2 * n as u32));
        assert!(super::map(&[] as &[u32], |_, &item| item).is_empty());
    }
}
