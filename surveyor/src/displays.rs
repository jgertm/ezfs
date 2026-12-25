//! What carries a venue's displays. The map draws a display as boxes in the
//! air, and only sometimes its columns.
use glam::DVec2;

/// An upright box of a display, with its heights in the plan, m.
pub type Part = (Vec<DVec2>, f64, f64);

/// Parts nearer than this in plan touch: the map draws a column beside the
/// housing that it carries, m.
const REACH: f64 = 1.;
/// Half the width of a column where the map has none: those that the map
/// has at Stanford Stadium are 1.2 m wide.
const HALF: f64 = 0.6;

/// The metres that a part's returns say to add to its mapped heights, from
/// the measured top of the highest part. A map measures from the street or
/// from a sunken field and does not say which.
pub fn lift(parts: &[Part], mut top: impl FnMut(&[DVec2]) -> Option<f64>) -> Option<f64> {
    let (outline, _, mapped) = parts.iter().max_by(|a, b| a.2.total_cmp(&b.2).then(area(&a.0).total_cmp(&area(&b.0))))?;
    Some(top(outline)? - mapped)
}

fn area(ring: &[DVec2]) -> f64 {
    ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.perp_dot(*b)).sum::<f64>().abs() / 2.
}

fn from_edge(p: DVec2, ring: &[DVec2]) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(&a, &b)| {
            let edge = b - a;
            let t = if edge == DVec2::ZERO { 0. } else { ((p - a).dot(edge) / edge.length_squared()).clamp(0., 1.) };
            p.distance(a + edge * t)
        })
        .fold(f64::INFINITY, f64::min)
}

fn touch(a: &Part, b: &Part) -> bool {
    let near = |a: &[DVec2], b: &[DVec2]| a.iter().any(|&p| from_edge(p, b) < REACH);
    a.1 < b.2 + 0.1 && b.1 < a.2 + 0.1 && (near(&a.0, &b.0) || near(&b.0, &a.0))
}

/// The columns to add: two under the largest part of each display that
/// nothing carries, from the ground up.
pub fn columns(parts: &[Part], ground: impl Fn(DVec2) -> f64) -> Vec<Part> {
    let mut carried: Vec<bool> = parts
        .iter()
        .map(|(outline, bottom, _)| *bottom <= ground(outline.iter().sum::<DVec2>() / outline.len() as f64) + 0.5)
        .collect();
    let mut added = Vec::new();
    loop {
        while let Some(n) = (0..parts.len()).find(|&n| !carried[n] && (0..parts.len()).any(|m| carried[m] && touch(&parts[n], &parts[m]))) {
            carried[n] = true;
        }
        let Some(n) = (0..parts.len()).filter(|&n| !carried[n]).max_by(|&a, &b| area(&parts[a].0).total_cmp(&area(&parts[b].0))) else {
            return added;
        };
        carried[n] = true;
        let (outline, bottom, _) = &parts[n];
        let centre = outline.iter().sum::<DVec2>() / outline.len() as f64;
        let along = outline
            .iter()
            .zip(outline.iter().cycle().skip(1))
            .map(|(&a, &b)| b - a)
            .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
            .unwrap_or(DVec2::X)
            .normalize_or(DVec2::X);
        let half = |axis: DVec2| {
            let (low, high) = outline.iter().map(|p| (*p - centre).dot(axis)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)));
            ((low + high) / 2., (high - low) / 2.)
        };
        let ((mid, long), (back, deep)) = (half(along), half(along.perp()));
        let side = HALF.min(deep.max(HALF / 2.));
        for f in [-0.5, 0.5] {
            let foot = centre + along * (mid + f * long) + along.perp() * back;
            let (u, v) = (along * side, along.perp() * side);
            added.push((vec![foot - u - v, foot + u - v, foot + u + v, foot - u + v], ground(foot), *bottom));
        }
    }
}
