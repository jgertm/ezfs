//! What a pilot is told of the clouds at a place: the visibility, the
//! ceiling and a METAR's groups, from the field the renderer draws.

use glam::DVec3;

use crate::field::{Setup, extinction, marine_deck};
use crate::marine::MarineMap;
use crate::{FOOT, cover_code, optics};

/// Steps of the march towards the sun from a point.
pub const SUN_STEPS: usize = 24;

/// The clouds as seen from a point.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// The cloud's extinction coefficient at the point, per m.
    pub extinction: f64,
    /// The meteorological optical range there, cloud and haze together,
    /// m.
    pub visibility: f64,
    /// How high the base of the lowest broken or overcast cloud above
    /// the point's ground is above that ground, m; 0 where cloud is on
    /// the ground. None for no ceiling.
    pub ceiling: Option<f64>,
    /// The cloud groups and visibility a METAR at the point would give,
    /// heights above its ground: `9999 SCT030 BKN045`.
    pub metar: String,
    /// How much of the sun's light the clouds let through to the point.
    pub sunlight: f64,
}

/// The clouds seen from `offset` from the setup's camera (ECEF axes,
/// m), at `height` m above mean sea level over ground `ground` m above
/// mean sea level, with the sun along `sun` (a unit vector, ECEF), in
/// haze that leaves `haze` m of visibility there.
pub fn report(setup: &Setup, map: Option<&MarineMap>, offset: DVec3, height: f64, ground: f64, sun: DVec3, haze: f64) -> Report {
    let sigma = extinction(setup, map, offset, height);
    let visibility = 1.0 / (1.0 / haze.max(1.0) + sigma / optics::visibility(1.0));
    // The layers, and the marine deck here, with bases above the ground
    // they are reported from.
    let mut groups: Vec<(f64, u8)> = setup.layers.iter().flatten().filter(|l| l.layer.top > ground).map(|l| (l.layer.base - ground, l.layer.oktas)).collect();
    if let (Some(m), Some(map)) = (&setup.marine, map) {
        if let Some(at) = map.sample(setup.camera + offset) {
            if let Some((base, _)) = marine_deck(m, at, 0.5) {
                if at.reach > 0.5 {
                    groups.push((base - ground, 8));
                }
            }
        }
    }
    groups.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ceiling = groups.iter().filter(|(_, oktas)| *oktas >= 5).map(|(above, _)| above.max(0.0)).next();
    let mut metar = vec![if visibility >= 9999.0 { "9999".to_string() } else { format!("{:04}", (visibility / 50.0).floor() as u32 * 50) }];
    if visibility < 1000.0 && groups.first().is_some_and(|(above, _)| *above <= 0.0) {
        metar.push("FG".into());
    }
    for (above, oktas) in &groups {
        let hundreds = (above.max(0.0) / FOOT / 100.0).floor() as u32;
        if *above <= 0.0 {
            // On the ground: the vertical visibility, as a METAR has it.
            metar.push(format!("VV{:03}", (visibility / FOOT / 100.0).floor().min(999.0) as u32));
        } else {
            metar.push(format!("{}{:03}", cover_code(*oktas), hundreds));
        }
    }
    if groups.is_empty() {
        metar.push("NSC".into());
    }
    Report { extinction: sigma, visibility, ceiling, metar: metar.join(" "), sunlight: sunlight(setup, map, offset, height, sun) }
}

/// How much of the sun's light the clouds let through to a point:
/// marched towards the sun through every layer above, in `SUN_STEPS`.
pub fn sunlight(setup: &Setup, map: Option<&MarineMap>, offset: DVec3, height: f64, sun: DVec3) -> f64 {
    let up = (setup.camera + offset).normalize();
    let sin_e = sun.dot(up).max(0.02);
    let mut top = f64::NEG_INFINITY;
    for l in setup.layers.iter().flatten() {
        top = top.max(l.layer.top);
    }
    if let Some(m) = &setup.marine {
        top = top.max(m.marine.inversion);
    }
    let length = ((top - height) / sin_e).clamp(0.0, 80_000.0);
    if length <= 0.0 {
        return 1.0;
    }
    let dt = length / SUN_STEPS as f64;
    let tau: f64 = (0..SUN_STEPS)
        .map(|k| {
            let t = (k as f64 + 0.5) * dt;
            // Straight up the sun's line, the earth's curve aside: within
            // a metre over the few kilometres that matter.
            extinction(setup, map, offset + sun * t, height + sin_e * t) * dt
        })
        .sum();
    (-tau).exp()
}

