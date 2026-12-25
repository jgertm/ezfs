//! Where a camera can stand among solids (`Earth::stands`), and what it or a
//! pilot sees past them. Each question is one straight way through them.

use std::sync::Arc;

use glam::DVec3;
use crate::geodesy;
use crate::solid::{HARD, Solid};

/// Higher than any building over its floor, m.
const SKY: f64 = 1000.0;

/// How far in front of a wall a camera stands, m.
const CLEAR: f64 = 0.5;

/// A way that nearly follows a wall is cut as if it met it at this cosine.
const GRAZING: f64 = 0.2;

/// What is thinner hides nothing for long: a wire, a mast, a railing, m.
const THIN: f64 = 1.0;

/// Whether a point, ECEF, is in something hard: straight up from there the
/// way leaves more than it enters. A building has no floor.
pub fn within(solids: &[Arc<Solid>], point: DVec3) -> bool {
    let up = geodesy::local(point).frame * DVec3::NEG_Z;
    solids.iter().filter(|s| s.crush == HARD).any(|solid| {
        let mut out = 0;
        solid.crossings(point, point + up * SKY, &mut |c| out += if c.out > 0.0 { 1 } else { -1 });
        out > 0
    })
}

/// Whether nothing is between two points, ECEF.
pub fn is_free(solids: &[Arc<Solid>], from: DVec3, to: DVec3) -> bool {
    !solids.iter().any(|solid| {
        let mut met = false;
        solid.crossings(from, to, &mut |_| met = true);
        met
    })
}

/// How far from `from` toward `eye` a camera can go back, m, before
/// something hard is behind it or between. Less than the whole way by more
/// and more as a wall comes up to the camera, never at once.
pub fn room(solids: &[Arc<Solid>], from: DVec3, eye: DVec3) -> f64 {
    let whole = from.distance(eye);
    let Some(way) = (eye - from).try_normalize() else { return whole };
    let far = whole + CLEAR / GRAZING;
    solids.iter().filter(|s| s.crush == HARD).fold(whole, |room, solid| {
        let mut met = Vec::new();
        solid.crossings(from, from + way * far, &mut |c| met.push(c));
        met.sort_by(|a, b| a.at.total_cmp(&b.at));
        // What it is in after each surface, and where that began.
        let (mut depth, mut began) = (0, (0.0, 1.0));
        for c in met {
            if c.out < 0.0 {
                if depth == 0 {
                    began = (c.at * far, -c.out);
                }
                depth += 1;
            } else if depth > 0 {
                depth -= 1;
                if depth == 0 && c.at * far - began.0 > THIN {
                    depth = 1;
                    break;
                }
            }
        }
        match depth {
            0 => room,
            _ => room.min((began.0 - CLEAR / began.1.max(GRAZING)).max(0.0)),
        }
    })
}
