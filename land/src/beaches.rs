//! OSM sandy beaches, including multipolygons and holes. All passes use the
//! pinned regional snapshot already used to build the shoreline. Geometry
//! is never moved to match the satellite colour registration.
use std::collections::{HashMap, HashSet};
use std::path::Path;

use land::SIDE;
use osmpbf::{Element, RelMemberType};
use terrain::TileId;

type Point = (f64, f64); // latitude, longitude

#[derive(Default)]
pub struct Beaches(Vec<Area>);
struct Area {
    lines: Vec<Vec<Point>>,
    bounds: [f64; 4], // south, west, north, east
}

fn sandy<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> bool {
    let tags: HashMap<_, _> = tags.collect();
    let natural = tags.get("natural").copied();
    natural == Some("beach") && tags.get("surface").is_none_or(|s| matches!(*s, "sand" | "fine_sand"))
}

fn closed(lines: &[Vec<i64>]) -> bool {
    let mut ends = HashMap::<i64, usize>::new();
    for line in lines {
        if line.len() < 2 {
            return false;
        }
        *ends.entry(line[0]).or_default() += 1;
        *ends.entry(*line.last().unwrap()).or_default() += 1;
    }
    !lines.is_empty() && ends.values().all(|n| n % 2 == 0)
}

pub fn read(path: &Path) -> Result<Beaches, String> {
    let relations: Vec<Vec<i64>> = mapfile::gather(path, |e, out| {
        if let Element::Relation(r) = e {
            if sandy(r.tags()) && r.tags().any(|(k, v)| k == "type" && v == "multipolygon") {
                out.push(r.members().filter(|m| m.member_type == RelMemberType::Way).map(|m| m.member_id).collect());
            }
        }
    })?;
    let members: HashSet<_> = relations.iter().flatten().copied().collect();
    let ways: Vec<(i64, Vec<i64>, bool)> = mapfile::gather(path, |e, out| {
        if let Element::Way(w) = e {
            let sand = sandy(w.tags());
            if sand || members.contains(&w.id()) {
                out.push((w.id(), w.refs().collect(), sand));
            }
        }
    })?;
    let wanted: HashSet<_> = ways.iter().flat_map(|(_, ns, _)| ns.iter().copied()).collect();
    let nodes: HashMap<i64, Point> = mapfile::gather(path, |e, out| {
        let mut node = |id, lat, lon| {
            if wanted.contains(&id) {
                out.push((id, (lat, lon)));
            }
        };
        match e {
            Element::Node(n) => node(n.id(), n.lat(), n.lon()),
            Element::DenseNode(n) => node(n.id(), n.lat(), n.lon()),
            _ => (),
        }
    })?
    .into_iter()
    .collect();
    let by_id: HashMap<_, _> = ways.iter().map(|(id, ns, _)| (*id, ns)).collect();
    let mut outlines: Vec<Vec<Vec<i64>>> = ways
        .iter()
        .filter(|(id, _, sand)| *sand && !members.contains(id))
        .map(|(_, ns, _)| vec![ns.clone()])
        .collect();
    let mut broken = 0;
    for ids in &relations {
        match ids.iter().map(|id| by_id.get(id).map(|ns| (*ns).clone())).collect::<Option<Vec<_>>>() {
            Some(outline) => outlines.push(outline),
            None => broken += 1,
        }
    }
    let mut areas = Vec::new();
    for outline in outlines {
        if !closed(&outline) {
            broken += 1;
            continue;
        }
        let Some(lines) = outline
            .iter()
            .map(|ns| ns.iter().map(|id| nodes.get(id).copied()).collect::<Option<Vec<_>>>())
            .collect::<Option<Vec<_>>>()
        else {
            broken += 1;
            continue;
        };
        let bounds = lines
            .iter()
            .flatten()
            .fold([90f64, 180f64, -90f64, -180f64], |b, &(y, x)| [b[0].min(y), b[1].min(x), b[2].max(y), b[3].max(x)]);
        areas.push(Area { lines, bounds });
    }
    eprintln!("beaches: {} sand areas, {broken} incomplete outlines omitted", areas.len());
    Ok(Beaches(areas))
}

impl Area {
    fn reaches(&self, south: f64, west: f64, north: f64, east: f64) -> bool {
        let b = self.bounds;
        b[0] <= north && b[1] <= east && b[2] >= south && b[3] >= west
    }
    fn contains(&self, lat: f64, lon: f64) -> bool {
        if !self.reaches(lat, lon, lat, lon) {
            return false;
        }
        // Even/odd across all edges handles disjoint outer rings and holes,
        // independent of winding or how the relation split its ways.
        self.lines.iter().flat_map(|line| line.windows(2)).fold(false, |inside, pair| {
            let ((y0, x0), (y1, x1)) = (pair[0], pair[1]);
            inside ^ ((y0 > lat) != (y1 > lat) && lon < x0 + (lat - y0) / (y1 - y0) * (x1 - x0))
        })
    }
}

impl Beaches {
    pub fn count(&self) -> usize {
        self.0.len()
    }
    pub fn reaches(&self, id: TileId) -> bool {
        let pad = id.size() / (SIDE - 1) as f64;
        self.0
            .iter()
            .any(|a| a.reaches(id.south() - pad, id.west() - pad, id.south() + id.size() + pad, id.west() + id.size() + pad))
    }
    pub fn tile_cover(&self, id: TileId) -> Vec<f64> {
        let half = id.size() / (2 * (SIDE - 1)) as f64;
        let nearby: Vec<_> = self
            .0
            .iter()
            .filter(|a| a.reaches(id.south() - half, id.west() - half, id.south() + id.size() + half, id.west() + id.size() + half))
            .collect();
        if nearby.is_empty() {
            return vec![0.0; SIDE * SIDE];
        }
        (0..SIDE * SIDE)
            .map(|n| {
                Self::cover(
                    &nearby,
                    id.south() + (n / SIDE) as f64 * id.size() / (SIDE - 1) as f64,
                    id.west() + (n % SIDE) as f64 * id.size() / (SIDE - 1) as f64,
                    id.size() / (SIDE - 1) as f64,
                )
            })
            .collect()
    }
    /// Area-filter at a shared grid point, never a tile-local decision.
    /// A 4x4 quadrature keeps narrow beaches visible at coarse LODs.
    fn cover(areas: &[&Area], lat: f64, lon: f64, spacing: f64) -> f64 {
        let half = spacing * 0.5;
        let nearby: Vec<_> = areas.iter().filter(|a| a.reaches(lat - half, lon - half, lat + half, lon + half)).collect();
        if nearby.is_empty() {
            return 0.0;
        }
        let mut n = 0;
        for j in 0..4 {
            for i in 0..4 {
                let y = lat + ((j as f64 + 0.5) / 4.0 - 0.5) * spacing;
                let x = lon + ((i as f64 + 0.5) / 4.0 - 0.5) * spacing;
                n += usize::from(nearby.iter().any(|a| a.contains(y, x)));
            }
        }
        n as f64 / 16.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sand_excludes_explicit_rock_and_shingle() {
        assert!(sandy([("natural", "beach")].into_iter()));
        assert!(!sandy([("natural", "beach"), ("surface", "pebblestone")].into_iter()));
        assert!(!sandy([("natural", "bare_rock")].into_iter()));
        // Sand alone also denotes golf bunkers and inland sand pits.
        assert!(!sandy([("natural", "sand")].into_iter()));
    }
    #[test]
    fn holes_and_split_rings_keep_their_ground() {
        let area = Area {
            bounds: [0., 0., 4., 4.],
            lines: vec![
                vec![(0., 0.), (0., 4.), (4., 4.)],
                vec![(4., 4.), (4., 0.), (0., 0.)],
                vec![(1., 1.), (1., 3.), (3., 3.), (3., 1.), (1., 1.)],
            ],
        };
        assert!(area.contains(0.5, 0.5));
        assert!(!area.contains(2., 2.));
        assert!(!area.contains(5., 2.));
    }
}
