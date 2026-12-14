//! Vehicles on the roads, as a pure function of place and time: no
//! vehicle has a state. The terrain's fragment shader draws them
//! (`render/shaders/traffic.wgsl` and `road_traffic` in roads.wgsl);
//! this is their twin for tests.
//!
//! # The rule
//!
//! A route is a road followed through its junctions (`paver`'s
//! routes). Each point of a route has a distance `s` along it. A lane
//! is a row of slots `SLOT` metres long that moves along the route at
//! the lane's speed:
//!
//! ```text
//! odometer  D_c(t) = v_c t, for speed class c, in UNIT, modulo 2^32
//! place     u = s - d D_c(t), d = +1 for travel to greater s, -1 else
//! slot      k = floor(u / SLOT)
//! occupied  hash(TRAFFIC, route, lane, k) < p
//! ```
//!
//! The hash is XXH32 of stream `noise::TRAFFIC`. More bits of the same
//! hash give the kind, the paint and the place in the slot. A slot
//! holds one vehicle or none, so the gaps between vehicles follow a
//! geometric law: the discrete form of the shifted exponential headway
//! of free traffic.
//!
//! Where a pixel is longer than a slot, slots merge into a super-slot of
//! `2^j` slots (octave `j`). A super-slot holds a light at a place its
//! hash gives if any of its slots would hold a vehicle, as bright as the
//! mean number of vehicles it holds. So the mean light is the same at
//! every octave, and the lights stay points.
//!
//! # Speed and density
//!
//! Speeds are `SPEED_CLASSES` classes of `speed`. A route has one class
//! (`route_speed`). The lane next to the median goes one class faster
//! and the third lane and those beyond one class slower.
//!
//! The density of a lane is its flow over its speed:
//! `p = min(volume × hour share, CAPACITY) ÷ speed × SLOT`. The volume is vehicles a
//! lane a day (`volume`). The hour share is the share of a day's traffic
//! in the local hour at the camera (`HOURS`, `hour_share`).

use crate::class::Class;

/// The length of a slot, m.
pub const SLOT: f64 = 8.0;

/// Units of the odometers and of distances along a route: 1/65,536 m.
/// A `u32` of them wraps every 65,536 m, which a slot of `SLOT` and
/// every super-slot up to `MOST_OCTAVE` divides.
pub const UNIT: f64 = 65_536.0;

/// log2 of a slot in units.
pub const SLOT_SHIFT: u32 = 19;
const _: () = assert!((1u64 << SLOT_SHIFT) as f64 == SLOT * UNIT);

/// The coarsest octave of super-slots: 2^6 slots, 512 m.
pub const MOST_OCTAVE: u32 = 6;

/// Classes of speed.
pub const SPEED_CLASSES: usize = 32;

/// The speed of a class, m/s: 5 m/s times 1.07 to the class, from
/// 18 km/h to 147 km/h in steps of 7 %.
pub fn speed(class: u32) -> f64 {
    5.0 * 1.07f64.powi(class.min(SPEED_CLASSES as u32 - 1) as i32)
}

/// The class nearest a speed, m/s.
pub fn speed_class(metres_per_second: f64) -> u32 {
    let c = (metres_per_second.max(1e-3) / 5.0).ln() / 1.07f64.ln();
    c.round().clamp(0.0, SPEED_CLASSES as f64 - 1.0) as u32
}

/// The class of a lane: `lane` from the median, 0 the next to it.
pub fn lane_class(route: u32, lane: u32) -> u32 {
    (route + 1).saturating_sub(lane.min(2)).min(SPEED_CLASSES as u32 - 1)
}

/// The odometer of a class at `utc` seconds: its distance in `UNIT`,
/// modulo 2^32. Worked out in f64, as the page sends it.
pub fn odometer(class: u32, utc: f64) -> u32 {
    let metres = (speed(class) * utc).rem_euclid(65_536.0);
    ((metres * UNIT) as u64 & 0xffff_ffff) as u32
}

/// Every class's odometer, as the uniform holds them.
pub fn odometers(utc: f64) -> [u32; SPEED_CLASSES] {
    std::array::from_fn(|c| odometer(c as u32, utc))
}

/// A distance along a route, m, in `UNIT` modulo 2^32.
pub fn units(s: f64) -> u32 {
    ((s.rem_euclid(65_536.0) * UNIT) as u64 & 0xffff_ffff) as u32
}

/// The place `u` of a point of a lane: `s` in units, `travel` +1 for
/// travel to greater `s`.
pub fn place(s: u32, odometer: u32, travel: i32) -> u32 {
    if travel >= 0 { s.wrapping_sub(odometer) } else { s.wrapping_add(odometer) }
}

/// The word that tells a lane apart in the hash: its number from the
/// median, its travel, and the octave.
pub fn lane_word(lane: u32, travel: i32, octave: u32) -> u32 {
    (lane & 15) | ((travel < 0) as u32) << 4 | octave << 8
}

/// What is in a super-slot of octave `octave` (a slot at 0) whose
/// index is `k`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vehicle {
    pub kind: Kind,
    /// An index into the shader's paints.
    pub paint: u32,
    /// Its length and width, m.
    pub length: f32,
    pub width: f32,
    /// Its middle, m from the start of its super-slot.
    pub middle: f32,
    /// How many vehicles the light of a super-slot stands for: 1 at
    /// octave 0.
    pub weight: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Car = 0,
    Van = 1,
    Truck = 2,
    Bus = 3,
}

/// Length and width of each kind, m: a mid-size car, a full-size van or
/// pick-up, a rigid truck and a city bus, rounded (chosen; no
/// articulated trucks, which would need more than a slot).
pub const SIZES: [[f32; 2]; 4] = [[4.6, 1.8], [5.6, 2.0], [7.6, 2.5], [7.6, 2.55]];

/// The chance that a super-slot of an octave holds at least one
/// vehicle, where a slot holds one with chance `p`:
/// `1 - (1 - p)^(2^octave)`, by squaring in f32, as the shader does it.
pub fn octave_chance(p: f32, octave: u32) -> f32 {
    if octave == 0 {
        return p;
    }
    let mut miss = 1.0 - p;
    for _ in 0..octave {
        miss *= miss;
    }
    1.0 - miss
}

/// The vehicle in super-slot `k` of a lane, if any. `p` is the chance
/// that a slot holds one; `outer` whether the lane is not the next to
/// the median, where trucks keep. The shader's `traffic_vehicle`.
pub fn vehicle(route: u32, lane_word: u32, k: u32, p: f32, outer: bool) -> Option<Vehicle> {
    let octave = lane_word >> 8;
    let chance = octave_chance(p.clamp(0.0, 1.0), octave);
    let threshold = (chance * 65_536.0) as u32;
    let hash = noise::xxh32(noise::TRAFFIC.key().0, &[route, lane_word, k]);
    if hash >> 16 >= threshold {
        return None;
    }
    // Bits 0-3 the kind, 4-7 the paint, 8-15 the place in the slot.
    let roll = hash & 15;
    let kind = match roll {
        0..=10 => Kind::Car,
        11..=13 => Kind::Van,
        14 if outer => Kind::Truck,
        15 if outer => Kind::Bus,
        _ => Kind::Car,
    };
    let [length, width] = SIZES[kind as usize];
    let slot = (SLOT as f32) * (1u32 << octave) as f32;
    let free = slot - length;
    let middle = 0.5 * length + free * ((hash >> 8) & 255) as f32 / 255.0;
    let weight = if octave == 0 { 1.0 } else { p * (1u32 << octave) as f32 / chance.max(1e-6) };
    Some(Vehicle { kind, paint: (hash >> 4) & 15, length, width, middle, weight })
}

/// The share of a day's traffic in each local hour, from midnight: a
/// weekday on Interstates and other freeways and expressways. Delaware
/// DOT, "Annual Average Hourly Distribution By Factor Group for
/// Weekdays 2023", factor group 1, %, in "Diurnal Distribution and
/// Monthly Average Daily Traffic tables" (2023), p. 4,
/// https://deldot.gov/Publications/manuals/traffic_counts/pdfs/2023/Diurnal%20Distribution%20and%20Monthly%20Average%20Daily%20Traffic%20tables.pdf.
/// One state's counts stand for every road and every day.
pub const HOURS: [f32; 24] = {
    const PERCENT: [f32; 24] = [
        0.65, 0.54, 0.65, 1.14, 2.53, 4.89, 7.04, 7.01, 5.69, 5.15, 5.21, 5.40, 5.50, 6.17, 6.88, 7.36, 7.17, 5.75, 4.36, 3.52, 2.79, 2.10, 1.52,
        0.98,
    ];
    let mut sum = 0.0;
    let mut i = 0;
    while i < 24 {
        sum += PERCENT[i];
        i += 1;
    }
    let mut out = [0.0; 24];
    let mut i = 0;
    while i < 24 {
        out[i] = PERCENT[i] / sum;
        i += 1;
    }
    out
};

/// The share of a day's traffic in the hour at `utc` seconds, at a
/// longitude, degrees: local time as UTC plus a hour each 15 degrees
/// east, mixed between hours.
pub fn hour_share(utc: f64, longitude: f64) -> f32 {
    let hour = (utc / 3600.0 + longitude / 15.0).rem_euclid(24.0);
    // Shares belong to the middle of their hour.
    let at = (hour - 0.5).rem_euclid(24.0);
    let low = at.floor() as usize % 24;
    let f = (at - at.floor()) as f32;
    HOURS[low] * (1.0 - f) + HOURS[(low + 1) % 24] * f
}

/// The United States' travel and lanes in 2023 by functional system,
/// rural then urban: Interstate, other freeways and expressways, other
/// principal arterial. Millions of vehicle-miles a year, FHWA Highway
/// Statistics 2023, Table VM-2, "U.S. Total"; lane-miles, Table HM-60,
/// "U.S. Total". Read from the copies at
/// https://web.archive.org/web/20260816070751/https://www.fhwa.dot.gov/policyinformation/statistics/2023/vm2.cfm
/// and
/// https://web.archive.org/web/20260904172046/https://www.fhwa.dot.gov/policyinformation/statistics/2023/hm60.cfm.
const VEHICLE_MILES: [[f64; 3]; 2] = [[268_717.0, 40_801.0, 205_120.0], [573_802.0, 258_287.0, 470_200.0]];
const LANE_MILES: [[f64; 3]; 2] = [[119_900.0, 25_874.0, 238_634.0], [109_601.0, 58_729.0, 239_143.0]];

/// Vehicles a lane a day on a road of a class, built-up or not: the
/// national mean of its functional system, travel over lanes over the
/// year's days. A motorway is an Interstate, a trunk another freeway or
/// expressway, and a primary road another principal arterial. Ramps and
/// links have no system of their own: they take a principal arterial's
/// (chosen).
pub fn volume(class: Class, urban: bool) -> Option<f64> {
    let system = match class {
        Class::Motorway => 0,
        Class::Trunk => 1,
        Class::Primary | Class::Ramp | Class::Link => 2,
        _ => return None,
    };
    let area = urban as usize;
    Some(VEHICLE_MILES[area][system] * 1e6 / LANE_MILES[area][system] / 365.0)
}

/// The most vehicles a lane carries in an hour: the capacity of a basic
/// freeway segment at a free-flow speed of 70 mph or more, passenger
/// cars an hour a lane. Highway Capacity Manual, 7th edition, as TxDOT
/// "Traffic and Safety Analysis Procedures Manual", section 3.2.8,
/// Table 3-1, reproduces it,
/// https://www.txdot.gov/manuals/des/tsp/chapter-3-traffic-volume-and-forecasting-/3-2-existing-traffic-volumes/3-2-8-validation.html.
pub const CAPACITY: f64 = 2_400.0;

/// Whether a class has traffic: motorways, trunks, primary roads and
/// the ramps and links.
pub fn carries(class: Class) -> bool {
    volume(class, true).is_some()
}

/// A volume as the byte a route keeps: `16 log2(volume)`.
pub fn volume_byte(volume: f64) -> u8 {
    (16.0 * volume.max(1.0).log2()).round().clamp(0.0, 255.0) as u8
}

pub fn volume_of(byte: u8) -> f64 {
    (byte as f64 / 16.0).exp2()
}

/// The chance that a slot holds a vehicle: a lane's flow over its speed.
/// No more than a lane's `CAPACITY`, nor than a vehicle a slot.
pub fn density(volume_byte: u8, class: u32, hour_share: f32) -> f32 {
    let flow = (volume_of(volume_byte) as f32 * hour_share).min(CAPACITY as f32) / 3600.0;
    (flow / speed(class) as f32 * SLOT as f32).min(1.0)
}

/// The speed limit a class has where none is tagged, m/s, by
/// jurisdiction. California Vehicle Code §22349(a): 65 mph on a
/// highway; §22352(a)(2): 25 mph in a business or residence district.
/// Trunks are taken as expressways at 65 mph, primary roads as urban
/// arterials at 40 mph and ramps and links at 45 mph (chosen). The
/// United States has no national limit; the same rule applies.
pub fn default_speed(class: Class, jurisdiction: crate::Jurisdiction) -> f64 {
    const MPH: f64 = 0.447_04;
    match jurisdiction {
        crate::Jurisdiction::Us | crate::Jurisdiction::UsCa => match class {
            Class::Motorway | Class::Trunk => 65.0 * MPH,
            Class::Primary => 40.0 * MPH,
            Class::Ramp | Class::Link => 45.0 * MPH,
            _ => 25.0 * MPH,
        },
    }
}

/// Which side of the road traffic keeps to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Right = 0,
    Left = 1,
}

/// The side a jurisdiction drives on. Each jurisdiction must say: the
/// match has no default. United States: the Uniform Vehicle Code §11-301
/// and California Vehicle Code §21650, "upon the right half of the
/// roadway".
pub fn drive_side(jurisdiction: crate::Jurisdiction) -> Side {
    match jurisdiction {
        crate::Jurisdiction::Us | crate::Jurisdiction::UsCa => Side::Right,
    }
}

/// A lane of a road at a point across it: which lane, from the median,
/// and its travel along the road's points (+1 with them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lane {
    pub lane: u32,
    pub travel: i32,
    /// Its middle, m to the right of the road's middle.
    pub middle: f32,
}

/// The lanes of a road: `lanes` in all, between shoulders `left` and
/// `right` of a road `half_width` either side of its middle. A one-way
/// has its median on the side away from the drive side; a two-way
/// road half its lanes each way, a middle lane of an odd number empty
/// (a turn lane, as the paint has it). In order from the left edge.
pub fn lanes(lanes: u32, one_way: bool, half_width: f32, shoulders: [f32; 2], side: Side) -> Vec<Lane> {
    let lanes = lanes.max(1);
    let width = (2.0 * half_width - shoulders[0] - shoulders[1]) / lanes as f32;
    let middle = |n: u32| -half_width + shoulders[0] + (n as f32 + 0.5) * width;
    let mut out = Vec::new();
    for n in 0..lanes {
        let (lane, travel) = if one_way {
            match side {
                Side::Right => (n, 1),
                Side::Left => (lanes - 1 - n, 1),
            }
        } else {
            let each = lanes / 2;
            let right = if lanes % 2 == 1 { n > each } else { n >= each };
            let left = n < each;
            if !right && !left {
                continue;
            }
            // Lanes right of the middle travel with the points where
            // traffic keeps right.
            let with = right == (side == Side::Right);
            let lane = if right { n - (lanes - each) } else { each - 1 - n };
            (lane, if with { 1 } else { -1 })
        };
        out.push(Lane { lane, travel, middle: middle(n) });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrap_of_the_odometer_is_whole_slots() {
        // 65,536 m is 8,192 slots of 8 m and 128 super-slots of 512 m.
        assert_eq!((1u64 << 32) % (1u64 << (SLOT_SHIFT + MOST_OCTAVE)), 0);
        // An odometer moves at its speed.
        let (a, b) = (odometer(20, 1.8e9), odometer(20, 1.8e9 + 1.0));
        let moved = b.wrapping_sub(a) as f64 / UNIT;
        assert!((moved - speed(20)).abs() < 1e-3, "{moved}");
    }

    #[test]
    fn hours_sum_to_a_day() {
        assert!((HOURS.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        // Mixed between hours: no step at the hour.
        assert!((hour_share(3600.0 * 8.0 - 1e-3, 0.0) - hour_share(3600.0 * 8.0, 0.0)).abs() < 1e-5);
    }

    #[test]
    fn the_mean_number_of_vehicles_is_the_same_at_every_octave() {
        let p = 0.12;
        for octave in 0..=MOST_OCTAVE {
            let (mut sum, n) = (0.0f64, 40_000u32);
            for k in 0..n {
                if let Some(v) = vehicle(0xbeef, lane_word(1, 1, octave), k, p, true) {
                    sum += v.weight as f64;
                }
            }
            let per_slot = sum / n as f64 / (1u32 << octave) as f64;
            assert!((per_slot - p as f64).abs() < 0.01, "octave {octave}: {per_slot}");
        }
    }

    #[test]
    fn lanes_count_from_the_median() {
        // A carriageway of three lanes, traffic on the right: the median
        // is on its left.
        let l = lanes(3, true, 7.0, [1.0, 2.0], Side::Right);
        assert_eq!(l.iter().map(|l| (l.lane, l.travel)).collect::<Vec<_>>(), [(0, 1), (1, 1), (2, 1)]);
        assert!(l[0].middle < l[2].middle);
        let l = lanes(3, true, 7.0, [1.0, 2.0], Side::Left);
        assert_eq!(l.iter().map(|l| l.lane).collect::<Vec<_>>(), [2, 1, 0]);
        // Two-way of four: two each way, the right pair with the points.
        let l = lanes(4, false, 7.0, [0.0, 0.0], Side::Right);
        assert_eq!(l.iter().map(|l| (l.lane, l.travel)).collect::<Vec<_>>(), [(1, -1), (0, -1), (0, 1), (1, 1)]);
        let l = lanes(4, false, 7.0, [0.0, 0.0], Side::Left);
        assert_eq!(l.iter().map(|l| (l.lane, l.travel)).collect::<Vec<_>>(), [(1, 1), (0, 1), (0, -1), (1, -1)]);
        // Three, two-way: the middle lane is a turn lane.
        assert_eq!(lanes(3, false, 5.5, [0.0, 0.0], Side::Right).len(), 2);
    }
}
