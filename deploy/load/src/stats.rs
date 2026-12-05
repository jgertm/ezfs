//! What a run measured, summed up: by kind of request, its count,
//! bytes, statuses, the cache's answers, and time to first byte and to
//! the last at the percentiles that matter; how long each player waited
//! for its first load; and the free tiers' quotas it consumed, counted
//! from its own requests. Pure.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::budget::Cost;
use crate::plan::{Kind, Origin};

/// One request's outcome.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Sample {
    pub player: usize,
    pub kind: Kind,
    pub origin: Origin,
    pub path: String,
    /// When it was asked, s after the run began.
    pub sent: f64,
    /// 0 for no answer (`error` says why).
    pub status: u16,
    /// Time to the answer's headers, and to its last byte, s.
    pub ttfb: f64,
    pub total: f64,
    /// Bytes of the body on the wire (compressed where it was sent so).
    pub wire: u64,
    /// `cf-cache-status`, where there is one.
    pub cache: Option<String>,
    /// Whether the answer is the Worker's or its assets' (it names the
    /// build: `X-Ezfs-Build`); a refusal without it is Cloudflare's own
    /// (the WAF's rate limiting rule, or the Workers quota's 429).
    pub site_answered: bool,
    pub first_load: bool,
    /// A hostile case's name, or a telemetry session.
    pub label: String,
    /// The answer's text, for what the Worker answers (refusals say why).
    pub text: String,
    /// The record's `n`, for telemetry.
    pub n: Option<u64>,
    pub error: Option<String>,
    /// Time the run's byte cap held this request's body back, s.
    pub held: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Percentiles {
    pub n: usize,
    pub p50: f64,
    pub p90: f64,
    pub p99: f64,
    pub max: f64,
    pub mean: f64,
}

/// Nearest-rank percentiles.
pub fn percentiles(values: &[f64]) -> Percentiles {
    if values.is_empty() {
        return Percentiles::default();
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let at = |p: f64| v[((p * v.len() as f64).ceil() as usize).clamp(1, v.len()) - 1];
    Percentiles { n: v.len(), p50: at(0.5), p90: at(0.9), p99: at(0.99), max: v[v.len() - 1], mean: v.iter().sum::<f64>() / v.len() as f64 }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct KindReport {
    pub requests: usize,
    pub bytes: u64,
    pub statuses: BTreeMap<String, usize>,
    pub cache: BTreeMap<String, usize>,
    pub errors: usize,
    /// Refused by Cloudflare before the site answered (WAF, quota).
    pub refused_at_edge: usize,
    pub ttfb: Percentiles,
    pub total: Percentiles,
    /// Objects only: time to first byte by the cache's answer.
    pub ttfb_by_cache: BTreeMap<String, Percentiles>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Summary {
    pub requests: usize,
    pub bytes: u64,
    pub errors: usize,
    pub by_kind: BTreeMap<Kind, KindReport>,
    /// Each player's wait for its first load to end, s from its first request.
    pub first_load: Percentiles,
    pub players: usize,
    /// The run's length, s, and the rates over it.
    pub seconds: f64,
    pub requests_a_second: f64,
    pub megabits_a_second: f64,
    /// Time requests' bodies were held back by the byte cap, s in all.
    pub held: f64,
    pub consumed: Cost,
}

fn cache_label(s: &Sample) -> String {
    s.cache.clone().unwrap_or_else(|| "none".into())
}

/// R2 Class A operations (ListObjects, PutObject) a telemetry answer
/// cost, at most, by what deploy/worker/worker.js does before giving
/// it: a record kept is a put, after a list to find its session when
/// `n` > 0 (none when the isolate has kept one of the session before),
/// or a list of the sessions when it begins one; a session never
/// begun, a list; refusals before those (the address's limit, the body,
/// the record's checks) none. Cloudflare's analytics (`load quota`)
/// count them.
pub fn class_a(status: u16, n: Option<u64>, text: &str, site_answered: bool) -> f64 {
    if !site_answered {
        return 0.0;
    }
    let listed = if n.unwrap_or(0) > 0 { 1.0 } else { 0.0 };
    match status {
        200 => 1.0 + if n == Some(0) { 1.0 } else { listed },
        404 => 1.0,
        429 if text.contains("sessions") => listed,
        503 => listed + 1.0,
        _ => 0.0,
    }
}

/// Whether a request ran the Worker's script, by its answer: what the
/// script runs first for, answered by the site (a refusal at the edge
/// never reached it).
fn ran_worker(s: &Sample) -> bool {
    s.origin == Origin::Site && crate::plan::runs_worker(&s.path) && s.site_answered
}

/// The quotas a run consumed, from its own requests: Worker requests,
/// R2 Class B reads (an object the cache did not answer: at most one
/// read each, fewer with Tiered Cache), Class A writes and lists, bytes.
pub fn consumed(samples: &[Sample]) -> Cost {
    let mut c = Cost::default();
    for s in samples {
        c.bytes += s.wire as f64;
        if ran_worker(s) {
            c.worker_requests += 1.0;
        }
        if s.origin == Origin::Data && s.status != 0 && s.cache.as_deref() != Some("HIT") {
            c.r2_class_b += 1.0;
        }
        if s.kind == Kind::Telemetry || (s.kind == Kind::Abuse && s.path == "/telemetry") {
            c.r2_class_a += class_a(s.status, s.n, &s.text, s.site_answered);
        }
    }
    c
}

pub fn summarize(samples: &[Sample], seconds: f64) -> Summary {
    let mut by_kind: BTreeMap<Kind, KindReport> = BTreeMap::new();
    for kind in Kind::ALL {
        let of: Vec<&Sample> = samples.iter().filter(|s| s.kind == kind).collect();
        if of.is_empty() {
            continue;
        }
        let mut k = KindReport { requests: of.len(), ..KindReport::default() };
        for s in &of {
            k.bytes += s.wire;
            *k.statuses.entry(if s.status == 0 { "error".into() } else { s.status.to_string() }).or_default() += 1;
            if s.origin == Origin::Data || s.cache.is_some() {
                *k.cache.entry(cache_label(s)).or_default() += 1;
            }
            k.errors += usize::from(s.error.is_some());
            k.refused_at_edge += usize::from(s.status != 0 && !s.site_answered && s.origin == Origin::Site);
        }
        let answered: Vec<&&Sample> = of.iter().filter(|s| s.status != 0).collect();
        k.ttfb = percentiles(&answered.iter().map(|s| s.ttfb).collect::<Vec<_>>());
        k.total = percentiles(&answered.iter().map(|s| s.total).collect::<Vec<_>>());
        if kind == Kind::Object {
            let mut by: BTreeMap<String, Vec<f64>> = BTreeMap::new();
            for s in &answered {
                by.entry(cache_label(s)).or_default().push(s.ttfb);
            }
            k.ttfb_by_cache = by.into_iter().map(|(c, v)| (c, percentiles(&v))).collect();
        }
        by_kind.insert(kind, k);
    }
    // A player's first load: from its first request to the end of the
    // last of its first load, if every one of them came.
    let mut players: BTreeMap<usize, (f64, f64, bool)> = BTreeMap::new();
    for s in samples.iter().filter(|s| s.first_load) {
        let e = players.entry(s.player).or_insert((f64::INFINITY, 0.0, true));
        e.0 = e.0.min(s.sent);
        e.1 = e.1.max(s.sent + s.total);
        e.2 &= s.status == 200;
    }
    let first_load: Vec<f64> = players.values().filter(|(_, _, ok)| *ok).map(|(a, b, _)| b - a).collect();
    let bytes: u64 = samples.iter().map(|s| s.wire).sum();
    Summary {
        requests: samples.len(),
        bytes,
        errors: samples.iter().filter(|s| s.error.is_some()).count(),
        by_kind,
        first_load: percentiles(&first_load),
        players: samples.iter().map(|s| s.player).collect::<std::collections::BTreeSet<_>>().len(),
        seconds,
        requests_a_second: samples.len() as f64 / seconds.max(1e-9),
        megabits_a_second: bytes as f64 * 8.0 / 1e6 / seconds.max(1e-9),
        held: samples.iter().map(|s| s.held).sum(),
        consumed: consumed(samples),
    }
}

/// The summary as a short table.
pub fn table(s: &Summary) -> String {
    let mut out = format!(
        "{} players, {} requests, {:.1} MB in {:.1} s ({:.0} req/s, {:.0} Mbit/s), {} errors\n",
        s.players,
        s.requests,
        s.bytes as f64 / 1e6,
        s.seconds,
        s.requests_a_second,
        s.megabits_a_second,
        s.errors
    );
    if s.first_load.n > 0 {
        let f = &s.first_load;
        out += &format!("first load, s: p50 {:.2}  p90 {:.2}  p99 {:.2}  max {:.2}  ({} players)\n", f.p50, f.p90, f.p99, f.max, f.n);
    }
    if s.held > 0.0 {
        out += &format!("the byte cap held bodies back {:.1} s in all: totals include it\n", s.held);
    }
    out += &format!("{:<10} {:>7} {:>9}  {:>6} {:>6} {:>6} {:>6}   {:>6} {:>6} {:>6}  statuses / cache\n", "kind", "reqs", "MB", "ttfb50", "90", "99", "max", "tot50", "90", "99");
    for (kind, k) in &s.by_kind {
        let ms = |v: f64| format!("{:.0}", v * 1000.0);
        out += &format!(
            "{:<10} {:>7} {:>9.1}  {:>6} {:>6} {:>6} {:>6}   {:>6} {:>6} {:>6}  {:?} {:?}{}\n",
            format!("{kind:?}").to_lowercase(),
            k.requests,
            k.bytes as f64 / 1e6,
            ms(k.ttfb.p50),
            ms(k.ttfb.p90),
            ms(k.ttfb.p99),
            ms(k.ttfb.max),
            ms(k.total.p50),
            ms(k.total.p90),
            ms(k.total.p99),
            k.statuses,
            k.cache,
            if k.refused_at_edge > 0 { format!(" ({} refused at the edge)", k.refused_at_edge) } else { String::new() }
        );
        for (cache, p) in &k.ttfb_by_cache {
            out += &format!("  {:<8} ttfb ms p50 {:.0} p90 {:.0} p99 {:.0} ({})\n", cache, p.p50 * 1000.0, p.p90 * 1000.0, p.p99 * 1000.0, p.n);
        }
    }
    let c = &s.consumed;
    out += &format!(
        "consumed (own count): {:.0} Worker requests, {:.0} R2 Class A, at most {:.0} R2 Class B, {:.1} MB\n",
        c.worker_requests,
        c.r2_class_a,
        c.r2_class_b,
        c.bytes / 1e6
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(kind: Kind, origin: Origin, path: &str, status: u16, cache: Option<&str>) -> Sample {
        Sample {
            player: 0,
            kind,
            origin,
            path: path.into(),
            sent: 1.0,
            status,
            ttfb: 0.1,
            total: 0.2,
            wire: 100,
            cache: cache.map(str::to_string),
            site_answered: origin == Origin::Site,
            first_load: true,
            label: String::new(),
            text: String::new(),
            n: None,
            error: None,
            held: 0.0,
        }
    }

    #[test]
    fn percentiles_are_nearest_rank() {
        let v: Vec<f64> = (1..=100).map(f64::from).collect();
        let p = percentiles(&v);
        assert_eq!((p.p50, p.p90, p.p99, p.max, p.n), (50.0, 90.0, 99.0, 100.0, 100));
        assert_eq!(percentiles(&[3.0]).p99, 3.0);
        assert_eq!(percentiles(&[]).n, 0);
    }

    #[test]
    fn what_a_run_consumed_is_counted_from_its_answers() {
        let mut t = sample(Kind::Telemetry, Origin::Site, "/telemetry", 200, None);
        t.n = Some(5);
        let mut first = t.clone();
        first.n = Some(0);
        let mut refused = t.clone();
        refused.status = 429;
        refused.site_answered = false;
        let samples = vec![
            sample(Kind::Page, Origin::Site, "/", 200, Some("HIT")),
            sample(Kind::Code, Origin::Site, "/app/app/app.js?build=b", 200, None),
            sample(Kind::Object, Origin::Data, "/a/b", 200, Some("HIT")),
            sample(Kind::Object, Origin::Data, "/a/c", 200, Some("MISS")),
            t,
            first,
            refused,
        ];
        let c = consumed(&samples);
        assert_eq!((c.worker_requests, c.r2_class_b, c.r2_class_a, c.bytes), (3.0, 1.0, 4.0, 700.0));
        let s = summarize(&samples, 2.0);
        assert_eq!(s.by_kind[&Kind::Object].cache["MISS"], 1);
        assert_eq!(s.by_kind[&Kind::Telemetry].refused_at_edge, 1);
        assert_eq!(s.first_load.n, 0, "a player whose first load had a refusal never loaded");
        assert!(table(&s).contains("object"));
    }

    #[test]
    fn a_first_load_is_timed_from_the_first_request_to_the_last_answer() {
        let mut a = sample(Kind::Page, Origin::Site, "/", 200, None);
        a.sent = 10.0;
        let mut b = sample(Kind::Object, Origin::Data, "/x/y", 200, Some("HIT"));
        b.sent = 12.0;
        b.total = 3.0;
        assert_eq!(summarize(&[a, b], 5.0).first_load.max, 5.0);
    }
}
