//! Ground without trees that the map lacks, each as a ring, degrees:
//!
//! 1. The paved ground of landmarks (`landmark::pavement`).
//! 2. The warehouses of `assets/landmarks/costco/inventory.json`.
//! 3. The ways in to both ends of a tunnel (`landmark/tunnel/README.md`).
use std::path::{Path, PathBuf};

use clap::Args;
use glam::{DVec2, DVec3};
use landmark_format::plan::Plan;
use serde::Deserialize;
use serde::de::DeserializeOwned;

#[derive(Args)]
pub struct Files {
    #[arg(long, value_delimiter = ',')]
    paved: Vec<PathBuf>,
    #[arg(long, value_delimiter = ',')]
    warehouses: Vec<PathBuf>,
    #[arg(long, value_delimiter = ',')]
    tunnels: Vec<PathBuf>,
}

/// A place, degrees: latitude, longitude.
pub type Ring = Vec<[f64; 2]>;

/// What is read here of a `landmark::pavement::Pavement`.
#[derive(Deserialize)]
struct Paved {
    plan: Plan,
    areas: Vec<Area>,
}

#[derive(Deserialize)]
struct Area {
    outline: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
struct Inventory {
    warehouses: Vec<Warehouse>,
}

#[derive(Deserialize)]
struct Warehouse {
    footprint: Footprint,
}

#[derive(Deserialize)]
struct Footprint {
    /// Longitude, latitude.
    outline: Vec<[f64; 2]>,
}

/// The way through a tunnel, as `landmark/tunnel` writes it.
#[derive(Deserialize)]
struct Course {
    plan: Plan,
    pieces: Vec<[DVec3; 2]>,
}

/// How long a tunnel's way in is, and half its width at the tunnel and at its
/// far end, m: chosen.
const WAY_IN: f64 = 600.;
const WAY_IN_HALF: [f64; 2] = [25., 60.];

fn degrees(plan: &Plan, p: DVec2) -> [f64; 2] {
    let at = geodesy::from_ecef(plan.on_ellipsoid(p, 0.));
    [at.lat.to_degrees(), at.lon.to_degrees()]
}

fn ways_in(course: &Course) -> Option<[Ring; 2]> {
    let (first, last) = (course.pieces.first()?, course.pieces.last()?);
    Some([[first[1], first[0]], [last[0], last[1]]].map(|[from, end]| {
        let (from, end) = (from.truncate(), end.truncate());
        let out = (end - from).normalize_or_zero();
        let far = end + WAY_IN * out;
        let [near_half, far_half] = WAY_IN_HALF.map(|half| half * out.perp());
        [end + near_half, far + far_half, far - far_half, end - near_half].map(|p| degrees(&course.plan, p)).to_vec()
    }))
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    serde_json::from_slice(&std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?).map_err(|e| format!("{}: {e}", path.display()))
}

/// The rings of the files. Each is closed.
pub fn rings(files: &Files) -> Result<Vec<Ring>, String> {
    let mut rings = Vec::new();
    for path in &files.paved {
        let Paved { plan, areas } = read(path)?;
        rings.extend(areas.iter().map(|area| area.outline.iter().map(|&p| degrees(&plan, p.into())).collect::<Ring>()));
    }
    for path in &files.warehouses {
        let Inventory { warehouses } = read(path)?;
        rings.extend(warehouses.into_iter().map(|w| w.footprint.outline.into_iter().map(|[lon, lat]| [lat, lon]).collect::<Ring>()));
    }
    for path in &files.tunnels {
        rings.extend(ways_in(&read(path)?).ok_or_else(|| format!("{}: no pieces", path.display()))?);
    }
    for ring in &mut rings {
        ring.extend(ring.first().copied());
    }
    Ok(rings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tunnel_has_a_way_in_at_each_end() {
        let plan = Plan::at(geodesy::Geodetic::from_degrees(37.4, -122.2, 0.));
        let course = Course { plan, pieces: vec![[DVec3::ZERO, DVec3::X * 10.], [DVec3::X * 10., DVec3::X * 100.]] };
        let [west, east] = ways_in(&course).unwrap();
        let reach = |ring: &Ring| ring.iter().map(|p| plan.flat(p[0], p[1]).x).fold([f64::MAX, f64::MIN], |[lo, hi], x| [lo.min(x), hi.max(x)]);
        for (ring, [lo, hi]) in [(west, [-WAY_IN, 0.]), (east, [100., 100. + WAY_IN])] {
            assert!((reach(&ring)[0] - lo).abs() < 0.01 && (reach(&ring)[1] - hi).abs() < 0.01, "{:?}", reach(&ring));
        }
    }
}
