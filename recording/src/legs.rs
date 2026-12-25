//! The legs of a recorded day: what is wrong in the reports taken out,
//! and the rest split where one flight ends and the next begins.

use geodesy::Geodetic;

use crate::chain::longest;
use crate::link::Wanted;
use crate::trace::{Report, Trace};

/// The most the time of a position is wrong by, s: what 14 CFR 91.227
/// (e)(1) allows from when it is measured to when it is sent.
const LATENCY: f64 = 2.0;
/// How far two positions may be apart beyond what the speeds explain, m:
/// a position from multilateration is off by some hundred metres.
const LOOSE: f64 = 500.0;
/// The speed of an aircraft that does not say its speed, m/s: that of the
/// fastest there has been, an SR-71 (Mach 3.3).
const FASTEST: f64 = 1000.0;
/// The most an aircraft climbs or descends, m/s, beyond what it says, and
/// how far two altitudes may be apart beside that, m.
const STEEP: f64 = 30.0;
const UNEVEN: f64 = 100.0;
/// The steepest of an aircraft that does not say how it climbs, m/s: a
/// fighter's.
const STEEPEST: f64 = 300.0;

fn place(r: &Report) -> glam::DVec3 {
    geodesy::to_ecef(Geodetic::from_degrees(r.lat, r.lon, 0.0))
}

/// Whether an aircraft can have been at both places at their times.
fn reaches(a: &Report, b: &Report) -> bool {
    let time = b.utc - a.utc;
    // Up to a half more than it says at both ends, for what it did between.
    let speed = a.ground_speed.zip(b.ground_speed).map_or(FASTEST, |(a, b)| 1.5 * a.max(b));
    time > 0.0 && (place(b) - place(a)).length() <= speed * (time + LATENCY) + LOOSE
}

/// Whether it can have been at both altitudes, `of` each report.
fn climbs(a: &Report, b: &Report, of: fn(&Report) -> Option<f64>) -> bool {
    let (Some(from), Some(to)) = (of(a), of(b)) else { return false };
    let rate = a.climb.zip(b.climb).map_or(STEEPEST, |(a, b)| STEEP + 1.5 * a.abs().max(b.abs()));
    (to - from).abs() <= rate * (b.utc - a.utc + LATENCY) + UNEVEN
}

/// The reports with one of their altitudes taken out where it is wrong.
fn without_wrong(reports: Vec<Report>, of: fn(&Report) -> Option<f64>, clear: fn(&mut Report)) -> Vec<Report> {
    let known: Vec<usize> = (0..reports.len()).filter(|&i| of(&reports[i]).is_some()).collect();
    let kept = longest(known.len(), |a, b| climbs(&reports[known[a]], &reports[known[b]], of));
    let right: std::collections::HashSet<usize> = kept.iter().map(|&(k, _)| known[k]).collect();
    let mut reports = reports;
    for i in known.into_iter().filter(|i| !right.contains(i)) {
        clear(&mut reports[i]);
    }
    reports
}

/// The reports that can be true, in time order: none that goes back in
/// time, repeats the one before or jumps, and no altitude that jumps. A
/// new run of the chain begins a leg: the aircraft was moved meanwhile, or
/// another has its address.
pub fn sound(trace: &Trace) -> Vec<Report> {
    let mut reports = trace.reports.clone();
    reports.sort_by(|a, b| a.utc.total_cmp(&b.utc));
    // The same place again from an aircraft that moves is an old report.
    let moved = |a: &Report, b: &Report| (a.lat, a.lon) != (b.lat, b.lon) || b.ground_speed.is_none_or(|v| v < 1.0);
    let reports: Vec<Report> = reports.into_iter().fold(Vec::new(), |mut kept: Vec<Report>, r| {
        match kept.last_mut() {
            Some(last) if r.utc <= last.utc || !moved(last, &r) => last.new_leg |= r.new_leg,
            _ => kept.push(r),
        }
        kept
    });
    let kept = longest(reports.len(), |a, b| reaches(&reports[a], &reports[b]));
    // A leg's mark on a report that goes passes to the next that stays.
    let mut from = 0;
    let placed = kept
        .into_iter()
        .map(|(i, broke)| {
            let marked = reports[from..=i].iter().any(|r| r.new_leg);
            from = i + 1;
            Report { new_leg: broke || marked, ..reports[i] }
        })
        .collect();
    let placed = without_wrong(placed, |r| r.pressure_altitude, |r| r.pressure_altitude = None);
    without_wrong(placed, |r| r.height, |r| r.height = None)
}

/// Whether a report is of an aircraft that flies, at a known altitude.
pub fn flies(r: &Report) -> bool {
    !r.on_ground && (r.height.is_some() || r.pressure_altitude.is_some())
}

/// How long before and after a report on the ground no flight starts, s:
/// an aircraft says that it flies while it still rolls to take off, and a
/// jet is 600 m up after this time, a light aircraft 200 m.
const CLEAR: f64 = 60.0;

/// The reports of a leg at which a flight can start: those that fly, away
/// from the ground, or of a short hop all that fly. Never the last, after
/// which nothing would be left to fly.
fn starts(leg: &[Report]) -> Vec<Report> {
    let ground: Vec<f64> = leg.iter().filter(|r| r.on_ground).map(|r| r.utc).collect();
    let near = |r: &Report| {
        let after = ground.partition_point(|&t| t < r.utc - CLEAR);
        ground.get(after).is_some_and(|&t| t < r.utc + CLEAR)
    };
    let flown: Vec<Report> = leg.iter().copied().filter(flies).collect();
    let flown = &flown[..flown.len().saturating_sub(1)];
    let clear: Vec<Report> = flown.iter().copied().filter(|r| !near(r)).collect();
    if clear.is_empty() { flown.to_vec() } else { clear }
}

/// How long an aircraft on the ground is unheard until its next report is
/// of another flight, s: longer than it stands at a runway.
const PARKED: f64 = 1500.0;

/// The day's legs in which it flew, each at least two reports in the air.
pub fn legs(reports: &[Report]) -> Vec<Vec<Report>> {
    let split = reports.iter().fold(Vec::<Vec<Report>>::new(), |mut legs, &r| {
        match legs.last_mut() {
            Some(leg) if !r.new_leg && !leg.last().is_some_and(|l| l.on_ground && r.utc - l.utc > PARKED) => leg.push(r),
            _ => legs.push(vec![r]),
        }
        legs
    });
    split.into_iter().filter(|leg| leg.iter().filter(|r| flies(r)).count() >= 2).collect()
}

/// The leg to fly, and when the player takes his place in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    pub reports: Vec<Report>,
    /// UTC, POSIX seconds: the time of one of the reports, in the air.
    pub start: f64,
}

/// The leg and the start that are `wanted`; `detailed` says whether the
/// world has its detail at a place, degrees.
///
/// With a moment, the leg that has it, and that moment. With a time from
/// which or to which, the first leg with flight between the two. Without
/// any, the first leg that flies through the detailed area, from where it
/// comes into it, or else the first leg.
pub fn choose(legs: &[Vec<Report>], wanted: &Wanted, detailed: impl Fn(f64, f64) -> bool) -> Option<Chosen> {
    let within = |r: &Report| wanted.from.is_none_or(|t| r.utc >= t) && wanted.to.is_none_or(|t| r.utc <= t);
    let cut: Vec<Vec<Report>> = legs.iter().map(|leg| leg.iter().copied().filter(|r| within(r)).collect()).collect();
    let starts: Vec<(usize, Report)> = cut.iter().enumerate().flat_map(|(n, leg)| starts(leg).into_iter().map(move |r| (n, r))).collect();
    let (leg, start) = match wanted.at {
        Some(t) => starts.iter().min_by(|a, b| (a.1.utc - t).abs().total_cmp(&(b.1.utc - t).abs()))?,
        None => match wanted.from.or(wanted.to) {
            Some(_) => starts.first()?,
            None => starts.iter().find(|(_, r)| detailed(r.lat, r.lon)).or(starts.first())?,
        },
    };
    Some(Chosen { reports: cut[*leg].clone(), start: start.utc })
}
