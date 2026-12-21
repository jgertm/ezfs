//! A road's profile: the heights along a line where a road rises to
//! clear what it crosses and comes down to its ground again, held to
//! the grades and vertical curves of the road design standards.
//!
//! `profile(step, lower, upper, design)` is a pure function of heights
//! sampled every `step` metres. It gives the lowest profile that is
//! nowhere below `lower` (the clearances a deck must leave, the ground
//! an approach stands on), with no grade steeper than the design's and
//! no curve sharper than its crest and sag curves allow. Where `upper`
//! holds a profile down (a joint with another deck, the far end of an
//! approach on the ground), the profile comes down to it as steeply as
//! the fallback grade allows.
//!
//! # The rules
//!
//! | What | Rule | From |
//! |---|---|---|
//! | Steepest grade of a freeway or an expressway | 4 % | Caltrans Highway Design Manual, table 204.3, rolling terrain |
//! | Steepest grade of a ramp | 8 % | Caltrans Highway Design Manual, index 204.3 |
//! | Steepest grade of another road | 7 % | Caltrans Highway Design Manual, table 204.3, urban highways in rolling terrain |
//! | Steepest grade of a path | 5 % | AASHTO Guide for the Development of Bicycle Facilities, 2012, 5.2.7 |
//! | Steepest grade of a railway | 2 % | chosen, as the Dumbarton rail bridge's approaches |
//! | Shortest vertical curve | 10 V ft for a design speed of V mi/h of 40 or more, otherwise 200 ft | Caltrans Highway Design Manual, index 204.4 |
//! | Design speed | 65 mi/h on a freeway, 45 on a primary or secondary road, 40 on a ramp, less than 40 on others | chosen |
//! | Sharpest curve | the shortest curve over the largest change of grade, from the steepest grade up to the steepest grade down | derived from the two rows above |
//! | Fallback grade | twice the design's, where the map leaves too little road to come down at the design's | chosen |
//!
//! The terrain class (level, rolling, mountainous) is not known: every
//! road is held to its rolling-terrain grade. Caltrans's numbers are
//! used for every jurisdiction until one has its own.
//!
//! # How
//!
//! A curve no sharper than `crest` over the top is a parabola: the
//! lowest profile above one height with such a top and no grade
//! steeper than `grade` is that height with a parabolic cap carried
//! down at the grade either side. The highest of the caps of every
//! sample of `lower` is above `lower` everywhere, and a crest is the
//! highest of curves no sharper than the limit, so it is no sharper
//! either. A sag, where two caps or a cap and the ground meet, is then
//! filled: the profile less a parabola of the sag curve's curvature is
//! made concave by its upper hull, and the parabola added back.

use road::Class;

/// What a road's profile is held to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Design {
    /// The steepest grade, as a share.
    pub grade: f64,
    /// The sharpest change of grade over a crest and over a sag, per
    /// metre (the inverse of the curve's radius).
    pub crest: f64,
    pub sag: f64,
    /// The steepest grade where the map leaves too little road.
    pub fallback: f64,
}

const FOOT: f64 = 0.3048;

/// The design a road of `class` is held to: the module's table.
pub fn design(class: Class) -> Design {
    // Grade, and design speed in mi/h (0 for below 40).
    let (grade, speed) = match class {
        Class::Motorway | Class::Trunk => (0.04, 65.0),
        Class::Ramp | Class::Link => (0.08, 40.0),
        Class::Primary | Class::Secondary => (0.07, 45.0),
        Class::Footway | Class::Cycleway | Class::Path => (0.05, 0.0),
        c if c.is_railway() => (0.02, 0.0),
        _ => (0.07, 0.0),
    };
    let length = if speed >= 40.0 { 10.0 * speed * FOOT } else { 200.0 * FOOT };
    let curvature = 2.0 * grade / length;
    Design { grade, crest: curvature, sag: curvature, fallback: 2.0 * grade }
}

/// The lowest profile at or above `lower` with the design's grades and
/// curves (`caps`, then `filled`), held at or below `upper`: as high as
/// it may be under `upper` at the fallback grade (`under`). `lower` and
/// `upper` are heights every `step` metres; `f64::INFINITY` in `upper`
/// and `f64::NEG_INFINITY` in `lower` say nothing.
pub fn profile(step: f64, lower: &[f64], upper: &[f64], design: &Design) -> Vec<f64> {
    let raised = filled(step, &caps(step, lower, design.grade, design.crest), design.sag);
    let ceiling = under(step, upper, design);
    raised.iter().zip(&ceiling).map(|(r, c)| r.min(*c)).collect()
}

/// The highest of the caps of every sample of `lower`: a parabola of
/// curvature `crest` over the top, carried on down at `grade`, as far
/// as the profile goes.
pub fn caps(step: f64, lower: &[f64], grade: f64, crest: f64) -> Vec<f64> {
    let knee = grade / crest;
    let drop = |d: f64| if d <= knee { 0.5 * crest * d * d } else { 0.5 * crest * knee * knee + grade * (d - knee) };
    // Within `near` samples a cap is on its parabola; further out it
    // falls `grade` a metre, so the highest one there is carried along
    // each way and lowered a step at a time.
    let near = (knee / step).floor() as usize + 1;
    let n = lower.len();
    let mut out: Vec<f64> = (0..n)
        .map(|j| {
            let (from, to) = (j.saturating_sub(near - 1), (j + near - 1).min(n.saturating_sub(1)));
            (from..=to).filter(|&i| lower[i].is_finite()).map(|i| lower[i] - drop((i as f64 - j as f64).abs() * step)).fold(f64::NEG_INFINITY, f64::max)
        })
        .collect();
    let far = drop(near as f64 * step);
    let fall = grade * step;
    for order in [false, true] {
        let mut carried = f64::NEG_INFINITY;
        for k in 0..n {
            let j = if order { n - 1 - k } else { k };
            // The sample `near` behind j joins what is carried.
            let behind = if order { j.checked_add(near).filter(|&i| i < n) } else { j.checked_sub(near) };
            carried -= fall;
            if let Some(i) = behind.filter(|&i| lower[i].is_finite()) {
                carried = carried.max(lower[i] - far);
            }
            out[j] = out[j].max(carried);
        }
    }
    out
}

/// `heights` with every sag filled to a curvature of `sag` at most: the
/// heights less the parabola `sag s² / 2` made concave by their upper
/// hull, and the parabola added back. Never lower than `heights`.
pub fn filled(step: f64, heights: &[f64], sag: f64) -> Vec<f64> {
    let points: Vec<(f64, f64)> = heights
        .iter()
        .enumerate()
        .filter(|(_, h)| h.is_finite())
        .map(|(n, h)| {
            let s = n as f64 * step;
            (s, h - 0.5 * sag * s * s)
        })
        .collect();
    if points.len() < 2 {
        return heights.to_vec();
    }
    // Andrew's monotone chain, the upper half.
    let mut hull: Vec<(f64, f64)> = Vec::new();
    for &p in &points {
        while hull.len() >= 2 {
            let (a, b) = (hull[hull.len() - 2], hull[hull.len() - 1]);
            if (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0) >= 0.0 {
                hull.pop();
            } else {
                break;
            }
        }
        hull.push(p);
    }
    let mut k = 0;
    heights
        .iter()
        .enumerate()
        .map(|(n, &h)| {
            let s = n as f64 * step;
            if s < hull[0].0 || s > hull[hull.len() - 1].0 {
                return h;
            }
            while k + 1 < hull.len() - 1 && hull[k + 1].0 < s {
                k += 1;
            }
            let (a, b) = (hull[k], hull[(k + 1).min(hull.len() - 1)]);
            let t = if b.0 > a.0 { (s - a.0) / (b.0 - a.0) } else { 0.0 };
            (a.1 + (b.1 - a.1) * t + 0.5 * sag * s * s).max(h)
        })
        .collect()
}

/// The highest profile at or below `upper` with grades no steeper than
/// the fallback and the design's curves: `caps` and `filled` of the
/// heights turned upside down, the crest and sag changing places.
pub fn under(step: f64, upper: &[f64], design: &Design) -> Vec<f64> {
    let flipped: Vec<f64> = upper.iter().map(|h| -h).collect();
    let low = filled(step, &caps(step, &flipped, design.fallback, design.sag), design.crest);
    low.iter().map(|h| -h).collect()
}

/// The steepest grade of a profile over `over` metres, as a share.
pub fn steepest(step: f64, heights: &[f64], over: f64) -> f64 {
    let n = ((over / step).round() as usize).max(1);
    heights.windows(n + 1).map(|w| (w[n] - w[0]).abs() / (n as f64 * step)).fold(0.0, f64::max)
}

/// The sharpest change of grade of a profile between pieces `over`
/// metres long either side of a sample, per metre.
pub fn sharpest(step: f64, heights: &[f64], over: f64) -> f64 {
    let n = ((over / step).round() as usize).max(1);
    if heights.len() < 2 * n + 1 {
        return 0.0;
    }
    (n..heights.len() - n)
        .map(|i| {
            let before = (heights[i] - heights[i - n]) / (n as f64 * step);
            let after = (heights[i + n] - heights[i]) / (n as f64 * step);
            (after - before).abs() / (n as f64 * step)
        })
        .fold(0.0, f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn freeway() -> Design {
        design(Class::Motorway)
    }

    #[test]
    fn the_design_is_caltrans_s() {
        let d = freeway();
        assert_eq!(d.grade, 0.04);
        // 650 ft over a change of 8 %.
        assert!((d.crest - 0.08 / (650.0 * FOOT)).abs() < 1e-12);
        assert_eq!(design(Class::Ramp).grade, 0.08);
        assert!((design(Class::Street).crest - 0.14 / (200.0 * FOOT)).abs() < 1e-12);
    }

    #[test]
    fn a_crossing_is_cleared_and_the_road_comes_down_within_the_rules() {
        // Flat ground, and 8 m wanted over 40 m in the middle of 1 km.
        let step = 2.5;
        let n = 401;
        let lower: Vec<f64> = (0..n).map(|i| if (190..=210).contains(&i) { 8.0 } else { 0.0 }).collect();
        let upper = vec![f64::INFINITY; n];
        let d = freeway();
        let p = profile(step, &lower, &upper, &d);
        for i in 0..n {
            assert!(p[i] >= lower[i] - 1e-9, "{i}: {} under {}", p[i], lower[i]);
        }
        assert!(steepest(step, &p, 5.0) <= d.grade + 1e-9, "{}", steepest(step, &p, 5.0));
        assert!(sharpest(step, &p, 10.0) <= d.crest * 1.2, "{} against {}", sharpest(step, &p, 10.0), d.crest);
        // On the ground again at both ends, and no higher over the
        // crossing than a curve's middle ordinate allows.
        assert!(p[0].abs() < 1e-9 && p[n - 1].abs() < 1e-9);
        assert!(p[200] < 8.0 + d.grade * d.grade / (2.0 * d.crest) + 1e-6);
    }

    #[test]
    fn a_ceiling_brings_it_down_at_the_fallback_grade() {
        let step = 5.0;
        let n = 101;
        let lower: Vec<f64> = (0..n).map(|i| if i >= 50 { 6.0 } else { 0.0 }).collect();
        let mut upper = vec![f64::INFINITY; n];
        upper[n - 1] = 0.0;
        let d = design(Class::Street);
        let p = profile(step, &lower, &upper, &d);
        assert!(p[n - 1].abs() < 1e-9);
        assert!(steepest(step, &p, 5.0) <= d.fallback + 1e-9);
    }

    #[test]
    fn a_cap_runs_on_down_as_far_as_the_profile_goes() {
        // Asked for only at the deck's end: the road comes down at the
        // grade over the whole kilometre, not to nothing past a reach.
        let (step, d) = (2.5, design(Class::Secondary));
        let lower: Vec<f64> = (0..401).map(|i| if i < 4 { 20.0 } else { f64::NEG_INFINITY }).collect();
        let near = (d.grade / d.crest / step).floor() as usize + 1;
        let lowered: Vec<f64> = (0..401).map(|i| if i % 37 == 5 { 30.0 - 0.1 * i as f64 } else { lower[i] }).collect();
        for lower in [lower, lowered] {
            let caps = caps(step, &lower, d.grade, d.crest);
            // Each the highest of every sample's own cap.
            let knee = d.grade / d.crest;
            let drop = |x: f64| if x <= knee { 0.5 * d.crest * x * x } else { 0.5 * d.crest * knee * knee + d.grade * (x - knee) };
            for (j, c) in caps.iter().enumerate() {
                let want = (0..lower.len()).filter(|&i| lower[i].is_finite()).map(|i| lower[i] - drop((i as f64 - j as f64).abs() * step)).fold(f64::NEG_INFINITY, f64::max);
                assert!((c - want).abs() < 1e-9, "{j}, {near} samples near: {c} for {want}");
            }
        }
    }

    #[test]
    fn a_dip_shorter_than_a_sag_curve_is_filled() {
        let step = 5.0;
        let mut lower = vec![0.0; 61];
        lower[30] = -3.0;
        let p = profile(step, &lower, &vec![f64::INFINITY; 61], &freeway());
        assert!(p[30] > -0.01, "{}", p[30]);
    }
}
