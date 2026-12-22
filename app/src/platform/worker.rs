//! Bounded native CPU preparation. The fetch gate bounds outstanding jobs;
//! workers own only CPU data and wake the frame executor when it is ready.
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::task::{Poll, Waker};

type Job = Box<dyn FnOnce() + Send>;

/// The threads and the jobs that wait, where `widen` has said.
static WIDE: OnceLock<(usize, usize)> = OnceLock::new();

/// Has `threads` prepare the assets, and `jobs` wait for them: for a
/// program that flies nothing. Before the first asset is read.
pub fn widen(threads: usize, jobs: usize) {
    let _ = WIDE.set((threads, jobs));
}

pub fn wide() -> bool {
    WIDE.get().is_some()
}

static INLINE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Prepares the assets on the frame thread from now on, a piece at a time
/// (`turn::heavy`), as the page does: for a test that counts frames.
pub fn prepare_inline() {
    INLINE.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn inline() -> bool {
    INLINE.load(std::sync::atomic::Ordering::Relaxed) || std::env::var_os("EZFS_STREAM_INLINE").is_some()
}

struct Workers {
    sender: mpsc::SyncSender<Job>,
    waiting: Arc<Mutex<Vec<Waker>>>,
}

fn workers() -> &'static Workers {
    static SENDER: OnceLock<Workers> = OnceLock::new();
    SENDER.get_or_init(|| {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        // Leave CPU capacity for simulation, the driver and audio. In
        // particular, avoid eight competing decompressions on Deck's APU.
        let (threads, jobs) = WIDE.get().copied().unwrap_or((cores.saturating_sub(2).clamp(1, 2), 5));
        let (send, receive) = mpsc::sync_channel::<Job>(jobs);
        let receive = Arc::new(Mutex::new(receive));
        let waiting: Arc<Mutex<Vec<Waker>>> = Arc::default();
        for n in 0..threads {
            let receive = receive.clone();
            let waiting = waiting.clone();
            std::thread::Builder::new().name(format!("asset-{n}")).spawn(move || {
                loop {
                    let job = receive.lock().unwrap().recv();
                    match job {
                        Ok(job) => {
                            let wakers = std::mem::take(&mut *waiting.lock().unwrap());
                            for waker in wakers { waker.wake(); }
                            job();
                        },
                        Err(_) => break,
                    }
                }
            }).expect("start asset worker");
        }
        Workers { sender: send, waiting }
    })
}

struct Completion<T> {
    result: Option<Result<T, String>>,
    waker: Option<Waker>,
}

pub async fn run<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    // Diagnostic control: same asset preparation on the frame thread for A/B.
    if inline() {
        return work();
    }
    let completion = Arc::new(Mutex::new(Completion { result: None, waker: None }));
    let output = completion.clone();
    let mut job: Option<Job> = Some(Box::new(move || {
        // Preserve the worker and wake its waiter even if an asset parser panics.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
            .unwrap_or_else(|_| Err("asset preparation panicked".into()));
        let waker = {
            let mut output = output.lock().unwrap();
            output.result = Some(result);
            output.waker.take()
        };
        if let Some(waker) = waker { waker.wake(); }
    }));
    // A cancelled caller can release its fetch slot while its worker finishes.
    // Even then, a full queue must yield rather than block the frame thread.
    std::future::poll_fn(move |cx| {
        let workers = workers();
        let mut waiting = workers.waiting.lock().unwrap();
        match workers.sender.try_send(job.take().unwrap()) {
            Ok(()) => Poll::Ready(Ok(())),
            Err(mpsc::TrySendError::Disconnected(_)) => Poll::Ready(Err("asset workers stopped")),
            Err(mpsc::TrySendError::Full(work)) => {
                job = Some(work);
                if !waiting.iter().any(|w| w.will_wake(cx.waker())) {
                    waiting.push(cx.waker().clone());
                }
                Poll::Pending
            }
        }
    }).await?;
    std::future::poll_fn(move |cx| {
        let mut completion = completion.lock().unwrap();
        if let Some(result) = completion.result.take() {
            Poll::Ready(result)
        } else {
            completion.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::task::{Context, Wake, Waker};

    struct Thread(std::thread::Thread);
    impl Wake for Thread {
        fn wake(self: Arc<Self>) { self.0.unpark(); }
    }
    fn wait<T>(future: impl Future<Output = T>) -> T {
        let waker = Waker::from(Arc::new(Thread(std::thread::current())));
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut Context::from_waker(&waker)) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::park(),
            }
        }
    }

    #[test]
    fn preparation_yields_and_wakes_without_frame_thread_ownership() {
        let (release, blocked) = mpsc::channel();
        let frame = std::thread::current().id();
        let mut task = Box::pin(run(move || {
            assert_ne!(frame, std::thread::current().id());
            blocked.recv().unwrap();
            Ok(vec![7; 1024])
        }));
        let waker = Waker::from(Arc::new(Thread(std::thread::current())));
        assert!(task.as_mut().poll(&mut Context::from_waker(&waker)).is_pending());
        release.send(()).unwrap();
        assert_eq!(wait(task).unwrap(), vec![7; 1024]);
    }

    #[test]
    fn cancellation_and_parser_failure_leave_workers_usable() {
        let mut abandoned = Box::pin(run(|| Ok(42)));
        let waker = Waker::from(Arc::new(Thread(std::thread::current())));
        let _ = abandoned.as_mut().poll(&mut Context::from_waker(&waker));
        drop(abandoned);
        assert!(wait(run::<()>(|| panic!("bad asset"))).is_err());
        assert_eq!(wait(run(|| Ok(17))).unwrap(), 17);
    }

    #[test]
    fn a_full_queue_yields_and_never_runs_more_than_two_preparations() {
        use std::sync::{Condvar, atomic::{AtomicUsize, Ordering}};
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let waker = Waker::from(Arc::new(Thread(std::thread::current())));
        let mut tasks = Vec::new();
        for n in 0..12 {
            let (release, active, peak) = (release.clone(), active.clone(), peak.clone());
            let mut task = Box::pin(run(move || {
                let running = active.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(running, Ordering::SeqCst);
                let (lock, changed) = &*release;
                let mut ready = lock.lock().unwrap();
                while !*ready { ready = changed.wait(ready).unwrap(); }
                active.fetch_sub(1, Ordering::SeqCst);
                Ok(n)
            }));
            // Includes admission to a full queue: polling must never block.
            assert!(task.as_mut().poll(&mut Context::from_waker(&waker)).is_pending());
            tasks.push(task);
        }
        *release.0.lock().unwrap() = true;
        release.1.notify_all();
        for (n, task) in tasks.into_iter().enumerate() { assert_eq!(wait(task).unwrap(), n); }
        assert!((1..=2).contains(&peak.load(Ordering::SeqCst)));
    }

}
