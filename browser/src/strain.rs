//! What the worker was short of while a Chrome ran: a slow page there
//! says nothing of whether the container had no CPU for it, no disk, or
//! neither. Once a second the watch reads the container's own counts
//! (cgroup v2: `cpu.stat`, and `cpu.pressure`, `io.pressure` and
//! `memory.pressure`, the time some task stood waiting for each) and
//! the threads that are blocked in the kernel without interrupt, which
//! a wait for the disk or for a driver is. `said` puts the whole run
//! and its worst second in a line, which the Chrome prints as it ends.

use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const GROUP: &str = "/sys/fs/cgroup";

/// The counts at one moment; times in seconds since the container
/// began.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// Seconds since the watch began.
    pub at: f64,
    /// CPU time used.
    pub cpu: f64,
    /// Time stopped by the CPU quota.
    pub stopped: f64,
    /// Time some task waited for a CPU, for the disk, for memory.
    pub waited: [f64; 3],
    /// Threads blocked in the kernel without interrupt, by name.
    pub blocked: BTreeMap<String, u32>,
}

/// The value of `key` in a file of `key value` lines, microseconds, as
/// seconds.
fn field(text: &str, key: &str) -> Option<f64> {
    text.lines().find_map(|line| line.strip_prefix(key)?.trim().parse::<f64>().ok()).map(|us| us / 1e6)
}

/// The `some` line's total of a pressure file, as seconds.
fn some(text: &str) -> Option<f64> {
    text.lines().find(|line| line.starts_with("some "))?.split("total=").nth(1)?.trim().parse::<f64>().ok().map(|us| us / 1e6)
}

/// The threads in state D, by name, from each `/proc/<pid>/task/<tid>/stat`.
fn blocked() -> BTreeMap<String, u32> {
    let mut by_name = BTreeMap::new();
    let Ok(processes) = fs::read_dir("/proc") else { return by_name };
    for process in processes.flatten().filter(|entry| entry.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit())) {
        let Ok(tasks) = fs::read_dir(process.path().join("task")) else { continue };
        for task in tasks.flatten() {
            let Ok(stat) = fs::read_to_string(task.path().join("stat")) else { continue };
            // `<tid> (<name>) <state> ...`: the name may hold spaces and brackets.
            let (Some(open), Some(close)) = (stat.find('('), stat.rfind(')')) else { continue };
            if stat[close + 1..].trim_start().starts_with('D') {
                *by_name.entry(stat[open + 1..close].to_string()).or_insert(0) += 1;
            }
        }
    }
    by_name
}

fn read(since: Instant) -> Option<Reading> {
    let stat = fs::read_to_string(format!("{GROUP}/cpu.stat")).ok()?;
    let pressure = |name: &str| fs::read_to_string(format!("{GROUP}/{name}.pressure")).ok().and_then(|text| some(&text)).unwrap_or(0.0);
    Some(Reading {
        at: since.elapsed().as_secs_f64(),
        cpu: field(&stat, "usage_usec")?,
        stopped: field(&stat, "throttled_usec").unwrap_or(0.0),
        waited: [pressure("cpu"), pressure("io"), pressure("memory")],
        blocked: blocked(),
    })
}

/// The readings of one Chrome's run, taken until it is dropped.
pub struct Watch {
    over: Arc<AtomicBool>,
    readings: Arc<Mutex<Vec<Reading>>>,
}

impl Watch {
    /// Starts reading, once a second. Nothing where the counts are not
    /// to be had.
    pub fn start() -> Option<Watch> {
        let since = Instant::now();
        let first = read(since)?;
        let (over, readings) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(vec![first])));
        thread::spawn({
            let (over, readings) = (over.clone(), readings.clone());
            move || {
                while !over.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_secs(1));
                    if let Some(reading) = read(since) {
                        readings.lock().unwrap_or_else(|e| e.into_inner()).push(reading);
                    }
                }
            }
        });
        Some(Watch { over, readings })
    }

    /// The run so far, in a line.
    pub fn said(&self) -> String {
        said(&self.readings.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
    }
}

/// The readings in a line: over the whole run and in the worst second
/// of each, the CPUs busy and the share of the time some task waited
/// for a CPU, for the disk and for memory and the container stood
/// stopped by its quota; and the most threads blocked at once.
pub fn said(readings: &[Reading]) -> String {
    let (Some(first), Some(last)) = (readings.first(), readings.last()) else { return "no readings".to_string() };
    let long = last.at - first.at;
    if long <= 0.0 {
        return "too short to say".to_string();
    }
    // Of a count, its share of the whole run and of the step where it rose most, with when that was.
    let share = |of: &dyn Fn(&Reading) -> f64| {
        let worst = readings
            .windows(2)
            .map(|pair| ((of(&pair[1]) - of(&pair[0])) / (pair[1].at - pair[0].at).max(1e-3), pair[1].at))
            .fold((0.0, 0.0), |most: (f64, f64), step| if step.0 > most.0 { step } else { most });
        ((of(last) - of(first)) / long, worst)
    };
    let percent = |name: &str, of: &dyn Fn(&Reading) -> f64| {
        let (all, (worst, at)) = share(of);
        format!("{name} {:.0} % of the time, {:.0} % at worst ({at:.0} s in)", all * 100.0, worst * 100.0)
    };
    let (busy, (most, at)) = share(&|r| r.cpu);
    let blocked = readings.iter().max_by_key(|r| r.blocked.values().sum::<u32>()).filter(|r| !r.blocked.is_empty()).map_or("none".to_string(), |r| {
        let mut names: Vec<_> = r.blocked.iter().collect();
        names.sort_by_key(|&(_, &n)| std::cmp::Reverse(n));
        format!(
            "{} ({}) {:.0} s in",
            r.blocked.values().sum::<u32>(),
            names.iter().take(3).map(|(name, n)| format!("{name} {n}")).collect::<Vec<_>>().join(", "),
            r.at
        )
    });
    format!(
        "{long:.0} s; {busy:.1} CPUs busy, {most:.1} at most ({at:.0} s in); tasks waited {}; {}; {}; {}; most threads blocked in the kernel: {blocked}",
        percent("for a CPU", &|r| r.waited[0]),
        percent("for the disk", &|r| r.waited[1]),
        percent("for memory", &|r| r.waited[2]),
        percent("stopped by the CPU quota", &|r| r.stopped),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counts_are_read_from_the_containers_files() {
        assert_eq!(field("usage_usec 2500000\nuser_usec 1\nthrottled_usec 500000\n", "throttled_usec"), Some(0.5));
        assert_eq!(field("usage_usec 2500000\n", "throttled_usec"), None);
        assert_eq!(some("some avg10=0.00 avg60=0.00 avg300=0.00 total=1500000\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=7\n"), Some(1.5));
    }

    #[test]
    fn a_run_is_said_whole_and_by_its_worst_second() {
        let reading = |at: f64, cpu: f64, disk: f64, blocked: &[(&str, u32)]| Reading {
            at,
            cpu,
            stopped: 0.0,
            waited: [0.0, disk, 0.0],
            blocked: blocked.iter().map(|&(name, n)| (name.to_string(), n)).collect(),
        };
        let run = [reading(0.0, 10.0, 1.0, &[]), reading(1.0, 14.0, 1.0, &[]), reading(2.0, 15.0, 1.9, &[("CacheThread", 2), ("chrome", 5)]), reading(4.0, 18.0, 2.0, &[])];
        assert_eq!(
            said(&run),
            "4 s; 2.0 CPUs busy, 4.0 at most (1 s in); tasks waited for a CPU 0 % of the time, 0 % at worst (0 s in); for the disk 25 % of the time, 90 % at worst (2 s in); for memory 0 % of the time, 0 % at worst (0 s in); stopped by the CPU quota 0 % of the time, 0 % at worst (0 s in); most threads blocked in the kernel: 7 (chrome 5, CacheThread 2) 2 s in"
        );
        assert_eq!(said(&run[..1]), "too short to say");
    }
}
