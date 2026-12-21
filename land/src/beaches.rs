//! OSM sandy beaches, including multipolygons and holes. All passes use the
//! pinned regional snapshot already used to build the shoreline. Geometry
//! is never moved to match the satellite colour registration.
use std::collections::HashMap;
use std::path::Path;
use land::SIDE;
use terrain::TileId;
use map_areas::Area;
#[derive(Default)]
pub struct Beaches(Vec<Area>);
fn sandy<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> bool {
    let tags: HashMap<_, _> = tags.collect();
    let natural = tags.get("natural").copied();
    natural == Some("beach") && tags.get("surface").is_none_or(|s| matches!(*s, "sand" | "fine_sand"))
}

pub fn read(path: &Path) -> Result<Beaches, String> {
    map_areas::read(&mapfile::Map::open(path)?, |tags| sandy(tags).then_some(0)).map(Beaches)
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
            class: 0,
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
