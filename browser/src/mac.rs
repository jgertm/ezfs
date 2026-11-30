//! The Mac worker's machine as an action runs on it (README, "The Mac
//! worker"): the user's own MacBook, whose timings mean something only
//! when it runs on mains power, out of Low Power Mode, with its display
//! awake and nobody using it. `Conditions::read` says how it is; a test
//! on the Mac reads them before it times anything and after, refuses to
//! start when they spoil a timing unless told to go on anyway
//! (`ANYWAY`), and says them with its result. `Awake` holds the machine
//! awake while the action runs, with `caffeinate`; nothing here changes
//! a setting of the Mac's.

use std::io;
use std::process::{Child, Command, Stdio};

use serde_json::{Value, json};

/// Set in a test's environment (`--test_env=FLIGHTSIM_MAC_ANYWAY=1`, or
/// the runner's `--anyway`), a test on the Mac times even when the
/// conditions spoil it, and marks its result so.
pub const ANYWAY: &str = "FLIGHTSIM_MAC_ANYWAY";

/// Less time than this since the last key press or mouse movement counts
/// as the user at the machine.
pub const USER_IDLE_S: f64 = 120.0;

/// How the machine is, as `pmset`, `ioreg`, `sysctl` and CoreGraphics
/// say.
#[derive(Clone, Debug)]
pub struct Conditions {
    /// `pmset -g batt`: "AC Power" or "Battery Power".
    pub power: String,
    /// `pmset -g`: `lowpowermode 1`.
    pub low_power: bool,
    /// `pmset -g therm`, its lines that say something.
    pub thermal: String,
    /// CoreGraphics' `CGDisplayIsAsleep` of the main display; `None` if
    /// it could not be asked.
    pub display_awake: Option<bool>,
    /// `sysctl -n vm.loadavg`: over 1, 5 and 15 minutes.
    pub load: [f64; 3],
    /// Seconds since the last input event (IOHIDSystem's `HIDIdleTime`).
    pub idle_s: f64,
}

/// What a program of the system's says. By its full path: a test's PATH
/// is the build's (`.bazelrc`), without /usr/sbin.
fn said(program: &str, args: &[&str]) -> io::Result<String> {
    let output = Command::new(program).args(args).output().map_err(|e| io::Error::other(format!("{program}: {e}")))?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The power source from `pmset -g batt`'s first line, "Now drawing from
/// 'AC Power'".
pub fn power_source(batt: &str) -> String {
    batt.lines()
        .next()
        .and_then(|line| line.split('\'').nth(1))
        .unwrap_or("unknown")
        .to_string()
}

/// Whether `pmset -g` says Low Power Mode is on.
pub fn low_power_mode(settings: &str) -> bool {
    settings.lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next() == Some("lowpowermode") && words.next() == Some("1")
    })
}

/// `pmset -g therm` without its lines that say nothing is wrong.
pub fn thermal_notes(therm: &str) -> String {
    therm
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("Note:") && !line.contains("No ") && !line.starts_with("CPU_Scheduler_Limit"))
        .filter(|line| !line.ends_with("= 100"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The three load averages from `sysctl -n vm.loadavg`: `{ 3.44 3.15 3.18 }`.
pub fn load_averages(text: &str) -> [f64; 3] {
    let numbers: Vec<f64> = text.split_whitespace().filter_map(|word| word.parse().ok()).collect();
    [0, 1, 2].map(|i| numbers.get(i).copied().unwrap_or(f64::NAN))
}

/// Seconds since the last input event, from `ioreg -c IOHIDSystem`'s
/// `"HIDIdleTime" = <nanoseconds>`.
pub fn hid_idle_s(ioreg: &str) -> f64 {
    ioreg
        .lines()
        .find(|line| line.contains("\"HIDIdleTime\""))
        .and_then(|line| line.rsplit('=').next())
        .and_then(|value| value.trim().parse::<f64>().ok())
        .map_or(f64::NAN, |ns| ns / 1e9)
}

/// Whether the main display is awake, from CoreGraphics, loaded when
/// asked: the program is linked against libSystem alone (it is built on
/// Linux, with no Apple SDK).
#[cfg(target_os = "macos")]
fn display_awake() -> Option<bool> {
    // SAFETY: the library and its two functions are CoreGraphics', of
    // these signatures: `CGDirectDisplayID CGMainDisplayID(void)` and
    // `boolean_t CGDisplayIsAsleep(CGDirectDisplayID)`.
    unsafe {
        let library = libc::dlopen(c"/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics".as_ptr(), libc::RTLD_LAZY);
        if library.is_null() {
            return None;
        }
        let main = libc::dlsym(library, c"CGMainDisplayID".as_ptr());
        let asleep = libc::dlsym(library, c"CGDisplayIsAsleep".as_ptr());
        if main.is_null() || asleep.is_null() {
            return None;
        }
        let main: extern "C" fn() -> u32 = std::mem::transmute(main);
        let asleep: extern "C" fn(u32) -> u32 = std::mem::transmute(asleep);
        Some(asleep(main()) == 0)
    }
}

#[cfg(not(target_os = "macos"))]
fn display_awake() -> Option<bool> {
    None
}

impl Conditions {
    pub fn read() -> io::Result<Conditions> {
        Ok(Conditions {
            power: power_source(&said("/usr/bin/pmset", &["-g", "batt"])?),
            low_power: low_power_mode(&said("/usr/bin/pmset", &["-g"])?),
            thermal: thermal_notes(&said("/usr/bin/pmset", &["-g", "therm"])?),
            display_awake: display_awake(),
            load: load_averages(&said("/usr/sbin/sysctl", &["-n", "vm.loadavg"])?),
            idle_s: hid_idle_s(&said("/usr/sbin/ioreg", &["-c", "IOHIDSystem", "-d", "4"])?),
        })
    }

    /// What spoils a timing taken now, in words; none when it is fit.
    pub fn faults(&self) -> Vec<String> {
        let mut faults = Vec::new();
        if self.power != "AC Power" {
            faults.push(format!("on {} rather than mains power", self.power));
        }
        if self.low_power {
            faults.push("in Low Power Mode".into());
        }
        if !self.thermal.is_empty() {
            faults.push(format!("thermally limited ({})", self.thermal));
        }
        match self.display_awake {
            Some(true) => {}
            Some(false) => faults.push("with its display asleep".into()),
            None => faults.push("with its display's state unknown".into()),
        }
        if self.idle_s < USER_IDLE_S {
            faults.push(format!("in use (the last input {:.0} s ago)", self.idle_s));
        }
        faults
    }

    pub fn json(&self) -> Value {
        json!({
            "power": self.power,
            "low_power_mode": self.low_power,
            "thermal": self.thermal,
            "display_awake": self.display_awake,
            "load_average": self.load,
            "idle_s": (self.idle_s * 10.0).round() / 10.0,
            "faults": self.faults(),
        })
    }
}

/// Reads the conditions, says them on standard output as one line,
/// `mac conditions <when>: {json}`, and refuses, with an error, when they
/// spoil a timing, unless `ANYWAY` is set. The runner (`//gallery:mac`)
/// reads that line from the test's log.
pub fn check(when: &str) -> io::Result<Conditions> {
    let conditions = Conditions::read()?;
    println!("mac conditions {when}: {}", conditions.json());
    let faults = conditions.faults();
    if !faults.is_empty() && std::env::var_os(ANYWAY).is_none() {
        return Err(io::Error::other(format!(
            "the Mac is not fit to time: it is {}. A timing taken so is not the Mac's: refused. To take it anyway, \
             marked as such: --anyway to //gallery:mac, or --test_env={ANYWAY}=1 (README, \"The Mac worker\")",
            faults.join(", ")
        )));
    }
    Ok(conditions)
}

/// A time as UTC, `2026-11-30T12:07:31Z`, from seconds since 1970: days
/// to a civil date by Howard Hinnant's `civil_from_days`
/// (https://howardhinnant.github.io/date_algorithms.html).
pub fn utc(unix: u64) -> String {
    let (days, seconds) = ((unix / 86_400) as i64, unix % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

/// Says, as a line of the test's output, when what it measured was
/// measured: `measured: <unix seconds> <UTC>`. The runner
/// (`//gallery:mac`) prints it over each table, and calls a table
/// measured before it began stale.
pub fn say_measured() {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    println!("measured: {now} {}", utc(now));
}

/// Holds the Mac awake, display and all, while it lives and this process
/// does: `caffeinate -d -i -m -w <this process>`. It lets go when
/// dropped, and by itself if this process dies.
pub struct Awake(Child);

impl Awake {
    pub fn hold() -> io::Result<Awake> {
        let child = Command::new("/usr/bin/caffeinate")
            .args(["-d", "-i", "-m", "-w", &std::process::id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Awake(child))
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_a_time_in_utc() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        // `date -u -d @1796040996` on 2026-11-30.
        assert_eq!(utc(1_796_040_996), "2026-11-30T12:16:36Z");
        assert_eq!(utc(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn reads_what_the_mac_says() {
        // As the Mac said them on 2026-11-30.
        assert_eq!(power_source("Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t53%; discharging"), "Battery Power");
        assert_eq!(power_source("Now drawing from 'AC Power'\n"), "AC Power");
        assert!(low_power_mode("System-wide power settings:\nCurrently in use:\n lowpowermode         1\n sleep 1\n"));
        assert!(!low_power_mode(" lowpowermode         0\n"));
        assert_eq!(
            thermal_notes("Note: No thermal warning level has been recorded\nNote: No performance warning level has been recorded\nNote: No CPU power status has been recorded\n"),
            ""
        );
        assert_eq!(thermal_notes("CPU_Speed_Limit \t= 70\n"), "CPU_Speed_Limit \t= 70");
        assert_eq!(load_averages("{ 3.44 3.15 3.18 }"), [3.44, 3.15, 3.18]);
        assert_eq!(hid_idle_s("    |   \"HIDIdleTime\" = 21780409250\n"), 21.78040925);
        let fit = Conditions {
            power: "AC Power".into(),
            low_power: false,
            thermal: String::new(),
            display_awake: Some(true),
            load: [1.0, 1.0, 1.0],
            idle_s: 600.0,
        };
        assert!(fit.faults().is_empty());
        let unfit = Conditions { power: "Battery Power".into(), low_power: true, idle_s: 5.0, ..fit };
        assert_eq!(unfit.faults().len(), 3, "{:?}", unfit.faults());
    }
}
