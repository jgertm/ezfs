//! Whether the hybrid scene's buildings are drawn before the ground is
//! shaded (`Tuning::depth_first`), by the GPU's own times
//! (`Tuning::depth_timed`).
//!
//! Buildings drawn first hide ground, which is then not shaded. The
//! depth and the mask that this needs have a cost of their own. Which of
//! the two is more depends on the place: on the Steam Deck the order
//! saves 9 % of a frame over the centre of San Francisco at night, and
//! costs up to 5 % over a suburb. The picture is the same to the byte.
//!
//! The rule times the two ways against each other in a trial. A trial is
//! `TRIAL` frames, half of them drawn the other way, in groups of four:
//! this way, the other, the other, this way. A drift of the load or of
//! the GPU's clock falls on both ways alike. The middle of the groups'
//! differences is what the order saves. The rule changes its way only
//! for a clear gain (`GAIN`, `LOSS`), and only when a second trial
//! straight after the first agrees.
//!
//! A trial comes when the scene's time is no longer what it was at the
//! last one, and rarely otherwise (`SOON`, `LATE`).

/// AMD's PCI vendor id. On Apple's GPUs a few pixels come out
/// differently. A browser does not say whose GPU it is (0).
const AMD: u32 = 0x1002;

/// The frames of a trial, and of each of its groups.
const TRIAL: usize = 16;
const GROUP: usize = 4;

/// How many groups must have all their times for a trial to count.
const GROUPS_NEEDED: usize = 3;

/// The frames that the last times may take to come back.
const RETURN: u64 = 8;

/// The fewest frames between trials, and the most.
const SOON: u32 = 512;
const LATE: u32 = 2048;

/// The frames between a new size of the picture and the next trial.
const SETTLES: u32 = 64;

/// How far the scene's time must be from the last trial's for the next
/// to come soon, a share of it.
const CHANGED: f32 = 0.05;

/// The share of a frame that the order must save to be taken up, and
/// under which it is given up.
const GAIN: f32 = 0.02;
const LOSS: f32 = 0.005;

/// The share of a new time in the smoothed one.
const SMOOTHED: f32 = 1.0 / 32.0;

/// Whether the two ways may be timed on the GPU of a PCI vendor, `timed`
/// whether it says how long its passes take.
pub fn may_time(vendor: u32, timed: bool) -> bool {
    vendor == AMD && timed
}

/// A frame's GPU times, ms: of the scene's passes that the order
/// changes, and of the whole frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Time {
    pub scene: f32,
    pub frame: f32,
}

/// How a frame is to be drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    pub depth_first: bool,
    /// It is a trial's frame in the way not chosen: its time is not the
    /// flight's.
    pub other: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Trial {
    /// The number of its first frame.
    first: u64,
    times: [Option<Time>; TRIAL],
}

/// What the rule knows. It starts with the ground shaded first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Order {
    depth_first: bool,
    /// Frames since the last trial.
    since: u32,
    trial: Option<Trial>,
    /// The last trial spoke for the other way: the next one decides.
    asked: bool,
    /// The scene's smoothed time now, and at the last trial, ms.
    scene: Option<f32>,
    scene_then: Option<f32>,
}

/// Whether a trial's `n`th frame is drawn the other way.
fn other_way(n: usize) -> bool {
    matches!(n % GROUP, 1 | 2)
}

/// The middle of some numbers: of an even count, the mean of the two in
/// the middle.
fn middle(mut of: Vec<f32>) -> f32 {
    of.sort_by(f32::total_cmp);
    (of[(of.len() - 1) / 2] + of[of.len() / 2]) / 2.0
}

/// The share of a frame that the way chosen loses to the other, from a
/// trial's times; None where too few came.
fn lost(times: &[Option<Time>; TRIAL]) -> Option<f32> {
    let groups: Vec<(f32, f32)> = times
        .chunks_exact(GROUP)
        .filter_map(|group| match *group {
            [Some(a), Some(b), Some(c), Some(d)] => Some(((a.scene + d.scene - b.scene - c.scene) / 2.0, (a.frame + d.frame) / 2.0)),
            _ => None,
        })
        .collect();
    (groups.len() >= GROUPS_NEEDED).then(|| middle(groups.iter().map(|g| g.0).collect()) / middle(groups.iter().map(|g| g.1).collect()))
}

impl Order {
    /// The rule after the frame before `frame`, and how to draw `frame`.
    pub fn next(self, frame: u64) -> (Order, Way) {
        let order = Order { since: self.since.saturating_add(1), ..self }.judged(frame).begun(frame);
        let other = order.trial.is_some_and(|trial| frame - trial.first < TRIAL as u64 && other_way((frame - trial.first) as usize));
        (order, Way { depth_first: order.depth_first != other, other })
    }

    /// The rule once a frame's time has come back.
    pub fn timed(mut self, frame: u64, way: Way, time: Time) -> Order {
        if let Some(slot) = self.trial.as_mut().and_then(|trial| trial.times.get_mut(usize::try_from(frame.checked_sub(trial.first)?).ok()?)) {
            *slot = Some(time);
        }
        if way.depth_first == self.depth_first {
            self.scene = Some(self.scene.map_or(time.scene, |scene| scene + (time.scene - scene) * SMOOTHED));
        }
        self
    }

    /// The rule where the picture's size changes: a trial's times would
    /// not be of one size. The next comes once the new size has settled.
    pub fn resized(self) -> Order {
        Order { trial: None, asked: false, scene: None, scene_then: None, since: self.since.min(SOON - SETTLES), ..self }
    }

    /// The trial's end, once its times had the time to come.
    fn judged(self, frame: u64) -> Order {
        let Some(trial) = self.trial.filter(|trial| frame >= trial.first + TRIAL as u64 + RETURN) else { return self };
        let done = Order { trial: None, since: 0, scene_then: self.scene, ..self };
        // The other way must save a clear part of a frame to be taken up;
        // it is gone back from where it saves next to nothing.
        let least = if self.depth_first { -LOSS } else { GAIN };
        match lost(&trial.times).is_some_and(|lost| lost > least) {
            // The new way's time is not known yet.
            true if self.asked => Order { depth_first: !self.depth_first, asked: false, scene: None, scene_then: None, ..done },
            wants => Order { asked: wants, ..done },
        }
    }

    /// A trial's start, where one is due.
    fn begun(self, frame: u64) -> Order {
        let changed = match (self.scene, self.scene_then) {
            (Some(now), Some(then)) => (now - then).abs() > CHANGED * then,
            _ => true,
        };
        let due = self.asked || self.since >= if changed { SOON } else { LATE };
        match self.trial.is_none() && due {
            true => Order { trial: Some(Trial { first: frame, times: [None; TRIAL] }), ..self },
            false => self,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A place: the frame's time and what the order saves there, ms.
    type Place = (f32, f32);

    /// The noise of a GPU's times, a share of them, by the frame.
    fn noise(frame: u64, share: f32) -> f32 {
        let unit = (frame.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40) as f32 / (1u64 << 24) as f32;
        1.0 + share * (2.0 * unit - 1.0)
    }

    /// Flies `frames` frames from `order`, each frame's place by its
    /// number, its times three frames late, those of `lost` never. Each
    /// frame's way.
    fn fly(mut order: Order, from: u64, frames: u64, share: f32, place: impl Fn(u64) -> Place, lost: impl Fn(u64) -> bool) -> (Order, Vec<Way>) {
        let mut coming: VecDeque<(u64, Way)> = VecDeque::new();
        let ways = (from..from + frames)
            .map(|frame| {
                if let Some(&(then, way)) = coming.front().filter(|(then, _)| then + 3 <= frame) {
                    coming.pop_front();
                    if !lost(then) {
                        let (ms, saves) = place(then);
                        let ms = (ms - if way.depth_first { saves } else { 0.0 }) * noise(then, share);
                        order = order.timed(then, way, Time { scene: ms * 0.7, frame: ms });
                    }
                }
                let way;
                (order, way) = order.next(frame);
                coming.push_back((frame, way));
                way
            })
            .collect();
        (order, ways)
    }

    /// Places timed on the Steam Deck at night and at dusk: the frame and
    /// what the order saves, ms (the centre of San Francisco, the same at
    /// dusk, San José, Palo Alto).
    const CENTRE: Place = (24.0, 2.16);
    const DUSK: Place = (24.0, 0.85);
    const TOWN: Place = (20.0, -0.1);
    const SUBURB: Place = (19.3, -0.52);

    #[test]
    fn it_is_taken_up_where_it_pays_and_nowhere_else() {
        for (place, pays) in [(CENTRE, true), (DUSK, true), (TOWN, false), (SUBURB, false), ((24.0, 0.2), false)] {
            let (order, _) = fly(Order::default(), 0, 6000, 0.01, |_| place, |_| false);
            assert_eq!(order.depth_first, pays, "{place:?}");
        }
    }

    #[test]
    fn a_place_where_it_does_not_pay_costs_next_to_nothing() {
        let (order, ways) = fly(Order::default(), 0, 100_000, 0.01, |_| SUBURB, |_| false);
        assert!(!order.depth_first);
        let other = ways.iter().filter(|way| way.depth_first).count();
        assert!(ways.iter().all(|way| way.depth_first == way.other));
        let mean = -SUBURB.1 * other as f32 / ways.len() as f32;
        println!("{other} of {} frames the other way, {mean:.4} ms a frame", ways.len());
        assert!(mean < 0.0025, "{mean} ms a frame");
        // And no more than `TRIAL / 2` in any `SOON` frames.
        assert!(ways.windows(SOON as usize).all(|some| some.iter().filter(|way| way.other).count() <= TRIAL / 2));
    }

    /// The most frames drawn the worse way after a place ends.
    fn worse_after(there: Place, then: Place) -> u64 {
        (10_000..10_000 + LATE as u64)
            .step_by(97)
            .map(|ends| {
                let (order, ways) = fly(Order::default(), 0, ends + 6000, 0.01, |frame| if frame < ends { there } else { then }, |_| false);
                assert!(!order.depth_first);
                (ways.iter().rposition(|way| way.depth_first && !way.other).unwrap() as u64 + 1).saturating_sub(ends)
            })
            .max()
            .unwrap()
    }

    #[test]
    fn it_is_given_up_soon_after_the_city_ends() {
        let trials = 2 * (TRIAL as u64 + RETURN) + 2;
        let soon = worse_after(CENTRE, SUBURB);
        // A place whose time is by chance the city's.
        let late = worse_after(CENTRE, (21.84, -0.52));
        println!("given up {soon} frames after the city's end, {late} where the time stays the same");
        assert!(soon <= SOON as u64 + trials, "{soon}");
        assert!(late <= LATE as u64 + trials, "{late}");
    }

    #[test]
    fn between_the_two_bounds_it_stays_as_it_is() {
        let (kept, _) = fly(Order { depth_first: true, ..Order::default() }, 0, 20_000, 0.002, |_| (20.0, 0.25), |_| false);
        assert!(kept.depth_first);
        let (kept, _) = fly(Order::default(), 0, 20_000, 0.002, |_| (20.0, 0.25), |_| false);
        assert!(!kept.depth_first);
    }

    #[test]
    fn one_trial_alone_changes_nothing() {
        // The order pays for as long as one trial, and no longer.
        let (_, ways) = fly(Order::default(), 0, 3000, 0.0, |frame| if frame < SOON as u64 + TRIAL as u64 + 2 { CENTRE } else { SUBURB }, |_| false);
        assert!(ways.iter().any(|way| way.other));
        assert!(ways.iter().all(|way| way.depth_first == way.other));
    }

    #[test]
    fn times_that_do_not_come_decide_nothing() {
        // Every fourth frame's time lost: no group is whole.
        let (order, ways) = fly(Order::default(), 0, 9000, 0.0, |_| CENTRE, |frame| frame % 4 == 0);
        assert_eq!(order, Order { trial: order.trial, since: order.since, scene: order.scene, scene_then: order.scene_then, ..Order::default() });
        assert!(ways.iter().any(|way| way.other));
        // None at all.
        let (order, _) = fly(Order::default(), 0, 9000, 0.0, |_| CENTRE, |_| true);
        assert!(!order.depth_first);
    }

    #[test]
    fn a_new_size_ends_a_trial() {
        let (order, _) = fly(Order::default(), 0, SOON as u64 + 4, 0.0, |_| CENTRE, |_| false);
        assert!(order.trial.is_some());
        let (order, ways) = fly(order.resized(), SOON as u64 + 4, SETTLES as u64 - 1, 0.0, |_| CENTRE, |_| false);
        assert!(order.trial.is_none() && ways.iter().all(|way| !way.other));
    }

    #[test]
    fn only_amd_s_gpus_that_time_their_passes() {
        assert!(may_time(AMD, true));
        assert!(!may_time(AMD, false) && !may_time(0x106b, true) && !may_time(0, true));
    }
}
