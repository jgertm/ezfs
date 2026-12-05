//! What a run against the live site may spend. The site is on
//! Cloudflare's free tiers, whose quotas are small; a load test of it
//! keeps the whole of a day's testing under `SHARE` of each:
//!
//! - Workers requests: 100,000 a day on Workers Free; static assets'
//!   requests do not count, the script's do (what it runs first for).
//!   https://developers.cloudflare.com/workers/platform/limits/#account-plan-limits,
//!   /workers/platform/pricing/ (note 3), read 2026-12-05.
//! - R2 Class A (PutObject, ListObjects, ...): 1 million a month free;
//!   Class B (GetObject, HeadObject, ...): 10 million a month free.
//!   https://developers.cloudflare.com/r2/pricing/, read 2026-12-05.
//!   A month as R2 bills it, 30 days ("averaging ... over a billing
//!   period (30 days)"), so a day's share is a thirtieth.
//!
//! Every live run is written to a ledger before it starts (its
//! estimate) and after (what it counted), and a run is refused when the
//! day's runs and its own estimate would pass the share, unless
//! `--allow`. Pure but for the ledger's file.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::plan::{Origin, Request, runs_worker};

pub const WORKER_REQUESTS_A_DAY: f64 = 100_000.0;
pub const R2_CLASS_A_A_MONTH: f64 = 1_000_000.0;
pub const R2_CLASS_B_A_MONTH: f64 = 10_000_000.0;
pub const DAYS_A_MONTH: f64 = 30.0;
/// The share of a day's free quota that a day's load testing may use.
pub const SHARE: f64 = 0.2;

/// What a run costs against the free tiers, and the bytes it moves.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Cost {
    pub worker_requests: f64,
    pub r2_class_a: f64,
    pub r2_class_b: f64,
    pub bytes: f64,
}

impl std::ops::Add for Cost {
    type Output = Cost;
    fn add(self, o: Cost) -> Cost {
        Cost {
            worker_requests: self.worker_requests + o.worker_requests,
            r2_class_a: self.r2_class_a + o.r2_class_a,
            r2_class_b: self.r2_class_b + o.r2_class_b,
            bytes: self.bytes + o.bytes,
        }
    }
}

/// Each quota: its name, a day's free amount, and what a day's testing may use.
pub fn quotas() -> [(&'static str, f64); 3] {
    [("Worker requests", WORKER_REQUESTS_A_DAY), ("R2 Class A", R2_CLASS_A_A_MONTH / DAYS_A_MONTH), ("R2 Class B", R2_CLASS_B_A_MONTH / DAYS_A_MONTH)]
}

fn amounts(c: &Cost) -> [f64; 3] {
    [c.worker_requests, c.r2_class_a, c.r2_class_b]
}

/// What the players' requests will cost, at most: each request the
/// Worker's script runs for; each distinct object a read from R2 (a
/// miss, the worst case for a cold cache); two Class A for each record
/// of telemetry (a list and a put: `stats::class_a`), and one more for
/// each session's first; the recorded bytes.
pub fn estimate(players: &[Vec<Request>]) -> Cost {
    let mut c = Cost::default();
    let mut objects = std::collections::BTreeSet::new();
    for r in players.iter().flatten() {
        if r.origin == Origin::Site && runs_worker(&r.path) {
            c.worker_requests += 1.0;
        }
        if r.origin == Origin::Data {
            objects.insert(r.path.as_str());
        }
        if r.path == "/telemetry" && r.method == "POST" {
            c.r2_class_a += 2.0;
        }
        c.bytes += r.expected_wire as f64;
    }
    c.r2_class_b = objects.len() as f64;
    c
}

/// Why the day's runs and this one's estimate are over the share, if they are.
pub fn over(today: &Cost, run: &Cost) -> Vec<String> {
    let total = *today + *run;
    quotas()
        .iter()
        .zip(amounts(&total))
        .zip(amounts(today))
        .filter(|(((_, day), t), _)| *t > SHARE * day)
        .map(|(((name, day), t), spent)| {
            format!("{name}: {spent:.0} spent today and {:.0} for this run, over {:.0} ({:.0}% of the {day:.0} free a day)", t - spent, SHARE * day, SHARE * 100.0)
        })
        .collect()
}

/// The budget and this run's estimate, as the run prints it before it starts.
pub fn plan_text(today: &Cost, run: &Cost) -> String {
    let mut out = String::from("budget for a day's testing (share of the free tier) / spent today / this run's estimate:\n");
    for (((name, day), t), r) in quotas().iter().zip(amounts(today)).zip(amounts(run)) {
        out += &format!("  {name:<16} {:>9.0} / {t:>9.0} / {r:>9.0}   ({:.1}% of a day's free {day:.0})\n", SHARE * day, (t + r) / day * 100.0);
    }
    out += &format!("  bytes this run, at most about {:.2} GB\n", run.bytes / 1e9);
    out
}

/// A line of the ledger: a run planned, or what it counted when done.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub run: String,
    /// UTC, YYYY-MM-DD: the free tier's day (Workers' limits reset at
    /// 00:00 UTC).
    pub day: String,
    pub time: u64,
    pub scenario: String,
    pub target: String,
    /// "planned" (the estimate, written first) or "done" (counted).
    pub state: String,
    pub cost: Cost,
    /// Telemetry sessions the run wrote, to be removed.
    #[serde(default)]
    pub sessions: Vec<String>,
    /// Until when (s since 1970) nothing else may be run from here: the
    /// rate limits a hostile run tripped.
    #[serde(default)]
    pub quiet_until: u64,
}

/// What the day's runs cost: each run's count when it is done, else its estimate.
pub fn spent(entries: &[Entry], day: &str) -> Cost {
    let mut runs: std::collections::BTreeMap<&str, Cost> = std::collections::BTreeMap::new();
    for e in entries.iter().filter(|e| e.day == day) {
        if e.state == "done" || !runs.contains_key(e.run.as_str()) {
            runs.insert(&e.run, e.cost);
        }
    }
    runs.values().fold(Cost::default(), |a, b| a + *b)
}

/// Until when nothing may be run from here: each run's last word (a
/// run planned says the longest it could take, and when done, how long
/// the limits it tripped hold).
pub fn quiet_until(entries: &[Entry]) -> u64 {
    let mut runs: std::collections::BTreeMap<&str, u64> = std::collections::BTreeMap::new();
    for e in entries {
        runs.insert(&e.run, e.quiet_until);
    }
    runs.values().copied().max().unwrap_or(0)
}

pub fn read(path: &Path) -> Result<Vec<Entry>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => text.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).map_err(|e| format!("{}: {e}", path.display()))).collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

pub fn append(path: &Path, entry: &Entry) -> Result<(), String> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    writeln!(f, "{}", serde_json::to_string(entry).expect("plain data")).map_err(|e| format!("{}: {e}", path.display()))
}

/// The UTC day of `seconds` since 1970, YYYY-MM-DD (the civil calendar
/// from days, H. Hinnant's `civil_from_days`).
pub fn day(seconds: u64) -> String {
    let z = (seconds / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_utcs() {
        assert_eq!(day(0), "1970-01-01");
        assert_eq!(day(951_782_400), "2000-02-29");
        // `date -u -d @1796455147`
        assert_eq!(day(1_796_455_147), "2026-12-05");
    }

    #[test]
    fn a_day_is_counted_once_a_run_and_by_its_count_when_done() {
        let e = |run: &str, day: &str, state: &str, w: f64| Entry {
            run: run.into(),
            day: day.into(),
            time: 0,
            scenario: "start".into(),
            target: "live".into(),
            state: state.into(),
            cost: Cost { worker_requests: w, ..Cost::default() },
            sessions: vec![],
            quiet_until: 0,
        };
        let ledger = [e("a", "d", "planned", 100.0), e("a", "d", "done", 60.0), e("b", "d", "planned", 10.0), e("c", "other", "done", 1e6)];
        assert_eq!(spent(&ledger, "d").worker_requests, 70.0);
        let mut planned = e("x", "d", "planned", 0.0);
        planned.quiet_until = 600;
        let mut done = e("x", "d", "done", 0.0);
        done.quiet_until = 70;
        assert_eq!(quiet_until(&[planned.clone(), done]), 70, "the run's last word");
        assert_eq!(quiet_until(&[planned]), 600, "a run that never said it was done");
    }

    #[test]
    fn a_run_over_the_share_is_refused_and_says_which_quota() {
        let today = Cost { worker_requests: 19_000.0, ..Cost::default() };
        assert!(over(&today, &Cost { worker_requests: 999.0, ..Cost::default() }).is_empty());
        let why = over(&today, &Cost { worker_requests: 1_001.0, r2_class_b: 70_000.0, ..Cost::default() });
        assert_eq!(why.len(), 2, "{why:?}");
        assert!(why[0].starts_with("Worker requests") && why[1].starts_with("R2 Class B"), "{why:?}");
    }
}
