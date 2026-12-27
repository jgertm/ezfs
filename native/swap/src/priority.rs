//! The priority of a program that loads behind another: the least for the
//! processor and the disk, on all of its threads, and back.

/// `IOPRIO_CLASS_IDLE` and none, in the class's bits (linux/ioprio.h).
#[cfg(target_os = "linux")]
const IDLE: i32 = 3 << 13;

/// Puts every thread at `nice`, and the disk at `io`.
#[cfg(target_os = "linux")]
fn set(nice: i32, io: i32) {
    let Ok(threads) = std::fs::read_dir("/proc/self/task") else { return };
    for id in threads.flatten().filter_map(|t| t.file_name().to_string_lossy().parse::<libc::id_t>().ok()) {
        // SAFETY: two calls with numbers alone; 1 is IOPRIO_WHO_PROCESS.
        unsafe {
            libc::setpriority(libc::PRIO_PROCESS, id, nice);
            libc::syscall(libc::SYS_ioprio_set, 1, id, io);
        }
    }
}

/// Lowers this program's threads, and those that they start. A system that
/// would not let them up again keeps them as they are. Returns the nice value
/// to go back to.
#[cfg(target_os = "linux")]
pub fn lower() -> Option<i32> {
    // SAFETY: the limits are written into a struct of ours, and read from it.
    let (was, may) = unsafe {
        let was = libc::getpriority(libc::PRIO_PROCESS, 0);
        let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        libc::getrlimit(libc::RLIMIT_NICE, &mut limit);
        limit.rlim_cur = limit.rlim_max;
        let set = libc::setrlimit(libc::RLIMIT_NICE, &limit) == 0;
        // The least nice value allowed is 20 less the limit (getrlimit(2)).
        (was, set && 20 - i64::try_from(limit.rlim_max).unwrap_or(40) <= i64::from(was))
    };
    set(if may { 19 } else { was }, IDLE);
    may.then_some(was)
}

#[cfg(target_os = "linux")]
pub fn raise(was: Option<i32>) {
    // SAFETY: as `lower`.
    let now = unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) };
    set(was.unwrap_or(now), 0);
}

#[cfg(not(target_os = "linux"))]
pub fn lower() -> Option<i32> {
    None
}

#[cfg(not(target_os = "linux"))]
pub fn raise(_: Option<i32>) {}

/// Standard output was the old program's to read: it is standard error now.
#[cfg(target_os = "linux")]
pub fn own_output() {
    // SAFETY: both are open, and stay so.
    unsafe { libc::dup2(2, 1) };
}

#[cfg(not(target_os = "linux"))]
pub fn own_output() {}
