//! What makes a map's places recognisable: the towns, the motorways and
//! the built-up land of the moving map's own tiles (`chart`), wherever
//! the site has them.

use chart::tile::{ChartTile, LEVEL};

use crate::region::{self, Bounds};

/// The moving map's index of tiles, in the site.
const INDEX: &str = "assets/chart/tiles/index.json";
const TILES: &str = "assets/chart/tiles/";

#[derive(Default)]
pub struct Places {
    pub towns: Vec<chart::tile::Town>,
    pub roads: Vec<Vec<[f64; 2]>>,
    pub tiles: Vec<ChartTile>,
}

impl Places {
    /// The places of the tiles that reach `bounds`; none where the site has no tiles.
    pub fn load(site: &site::Site, bounds: Bounds) -> Places {
        let Ok(index) = site.read(INDEX) else { return Places::default() };
        let Ok(index) = serde_json::from_slice::<serde_json::Value>(&index) else { return Places::default() };
        let mut places = Places::default();
        for name in index["tiles"].as_object().into_iter().flat_map(|o| o.keys()) {
            let Some((x, y)) = name.strip_suffix(".chart").and_then(|n| n.split_once('_')) else { continue };
            let (Ok(x), Ok(y)) = (x.parse::<u32>(), y.parse::<u32>()) else { continue };
            let b = region::tile(u32::from(LEVEL), x, y);
            if b.north < bounds.south || b.south > bounds.north || b.east < bounds.west || b.west > bounds.east {
                continue;
            }
            let Ok(bytes) = site.read(&format!("{TILES}{name}")) else { continue };
            let Ok(tile) = ChartTile::decode(&bytes) else { continue };
            places.towns.extend(tile.towns.iter().cloned());
            places.roads.extend(tile.roads.iter().filter(|r| r.motorway).map(|r| r.points.clone()));
            places.tiles.push(tile);
        }
        places.towns.sort_by(|a, b| b.population.cmp(&a.population).then(a.name.cmp(&b.name)));
        places.towns.dedup_by(|a, b| a.name == b.name && (a.lat - b.lat).abs() < 1e-3);
        places
    }

    /// How built up the land is at a place, 0 to 1.
    pub fn built(&self, lat: f64, lon: f64) -> f32 {
        chart::tile::built_at(&self.tiles, lat, lon)
    }

    /// The nearest town to a place, with its distance, km, and the
    /// direction from it, as a compass point.
    pub fn nearest(&self, lat: f64, lon: f64) -> Option<String> {
        let km = |t: &chart::tile::Town| {
            let dn = (t.lat - lat) * 111.32;
            let de = (t.lon - lon) * 111.32 * lat.to_radians().cos();
            ((dn * dn + de * de).sqrt(), (-de).atan2(-dn))
        };
        // A larger town a little further away names a place better than a hamlet beside it.
        let town = self.towns.iter().min_by(|a, b| {
            let score = |t: &chart::tile::Town| km(t).0 / (1.0 + (t.population.max(1) as f64).log10() / 2.0);
            score(a).total_cmp(&score(b))
        })?;
        let (d, bearing) = km(town);
        if d < 1.5 {
            return Some(town.name.clone());
        }
        const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
        let point = POINTS[(((bearing.to_degrees() + 360.0 + 22.5) % 360.0) / 45.0) as usize % 8];
        Some(format!("{d:.0} km {point} of {}", town.name))
    }
}
