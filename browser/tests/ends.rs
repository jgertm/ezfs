//! A Chrome ends with the process that started it, whatever ends that.
//! It needs a browser: the processes that must end are those of Chrome.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{fs, thread};

/// The processes of the group in which the Chrome that `launcher` started
/// is, but not those that have ended and wait for their parent.
fn group(launcher: u32) -> Vec<String> {
    let of = |file: &str| -> Vec<(String, String)> {
        let all = fs::read_dir("/proc").expect("/proc").flatten().filter_map(|e| e.file_name().into_string().ok());
        all.filter_map(|pid| Some((fs::read_to_string(format!("/proc/{pid}/{file}")).ok()?, pid))).map(|(text, pid)| (pid, text)).collect()
    };
    let profile = format!("ezfs-chrome-{launcher}-");
    let Some((chrome, _)) = of("cmdline").into_iter().find(|(_, line)| line.contains(&profile)) else { return Vec::new() };
    members(&of("stat"), &chrome)
}

/// Of `/proc/<pid>/stat`s, those in a process group.
fn members(stats: &[(String, String)], group: &str) -> Vec<String> {
    let fields = |stat: &str| stat.rsplit_once(") ").map(|(_, rest)| rest.split(' ').map(str::to_string).collect::<Vec<_>>());
    stats.iter().filter(|(_, stat)| fields(stat).is_some_and(|f| f[0] != "Z" && f[2] == group)).map(|(pid, _)| pid.clone()).collect()
}

/// Waits for `done`, half a minute at most.
fn wait(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(30), "{what}");
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_killed_capture_takes_its_chrome_with_it() {
    for signal in [libc::SIGKILL, libc::SIGTERM] {
        let out = PathBuf::from(std::env::var_os("TEST_TMPDIR").unwrap()).join("never.png");
        let mut capture = Command::new(std::env::var("CAPTURE").unwrap())
            .args(["about:blank", out.to_str().unwrap(), "--until", "false"])
            .stderr(Stdio::null())
            .spawn()
            .expect("the capture");
        // The browser, its GPU process, the zygote and the guard at least.
        wait("Chrome did not start", || group(capture.id()).len() >= 4);
        let started = group(capture.id());
        // The guard, which has the capture's own command line: found before
        // the signal, for it ends soon after the capture.
        let line = |pid: &str| fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        let guards: Vec<_> = started.iter().filter(|pid| String::from_utf8_lossy(&line(pid)).contains("about:blank\0/")).collect();
        assert_eq!(guards.len(), 1, "of {started:?}");
        // SAFETY: a signal to the child.
        unsafe { libc::kill(capture.id() as libc::pid_t, signal) };
        if signal == libc::SIGTERM {
            // As `pkill` does it: to each process with the capture's name.
            for pid in guards {
                // SAFETY: a signal to a process of the capture's Chrome.
                unsafe { libc::kill(pid.parse().unwrap(), signal) };
            }
        }
        capture.wait().expect("the capture ends");
        let alive = || started.iter().filter(|pid| fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.contains(") Z "))).count();
        wait("Chrome is left", || alive() == 0);
    }
}
