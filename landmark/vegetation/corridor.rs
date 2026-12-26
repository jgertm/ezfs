//! The trees along Park Presidio Boulevard and Highway 1 in San Francisco:
//! the city's inventory of street trees, and the crowns that a map of the
//! canopy shows between them (assets/vegetation/README.md).
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use glam::DVec2;
use landmark_format::trees::Kind;
use surveyed_trees::{Mask, Shape};

use crate::kinds::{hash, of_species, unit};
use crate::regional::{Root, Source};
use crate::street::Obstacles;

#[derive(clap::Args)]
pub struct Args {
    /// The city's inventory.
    #[arg(long)]
    inventory: PathBuf,
    /// The class of the canopy at each of `COLUMNS` by `ROWS` places.
    #[arg(long)]
    canopy: PathBuf,
}

/// The ground: south, west, north, east, degrees. The canopy's places are a
/// `STEP` apart, from the south west.
const BOX: [f64; 4] = [37.755, -122.477, 37.805, -122.466];
const STEP: f64 = 0.00004;
const COLUMNS: u32 = 275;
const ROWS: u32 = 1250;

/// The least distance to another tree of a mapped tree and of a crown of the
/// canopy, m. ESTIMATES.
const APART: [f64; 2] = [3., 8.];

pub struct Corridor {
    pub attribution: Vec<String>,
    /// All other trees make way here.
    pub mask: Mask,
    pub roots: Vec<Root>,
}

/// The trees that stand by their places.
#[derive(Default)]
struct Standing(HashMap<(i32, i32), Vec<DVec2>>);

impl Standing {
    const CELL: f64 = 10.;

    fn near(&self, p: DVec2, apart: f64) -> bool {
        let cell = (p / Self::CELL).floor().as_ivec2();
        (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (cell.x + dx, cell.y + dy))).any(|key| self.0.get(&key).is_some_and(|all| all.iter().any(|q| q.distance_squared(p) < apart * apart)))
    }

    fn add(&mut self, p: DVec2) {
        let cell = (p / Self::CELL).floor().as_ivec2();
        self.0.entry((cell.x, cell.y)).or_default().push(p);
    }
}

/// The trees of the corridor. `mapped` are those of the map; the inventory's
/// win over them, and both over the canopy's.
pub fn trees(args: &Args, mapped: &[Root], obstacles: &Obstacles) -> Result<Corridor, String> {
    let [south, west, north, east] = BOX;
    let mask = Mask { include: vec![Shape::Ring(vec![[south, west], [south, east], [north, east], [north, west]])], exclude: vec![] };
    let (mut roots, mut standing) = (Vec::new(), Standing::default());
    let mut plant = |lat: f64, lon: f64, kind: Kind, height: f64, apart: Option<f64>| {
        let p = obstacles.xy(lat, lon);
        let radius = kind.radius(height, seed(lat, lon));
        // The trunk of a tree that somebody saw may stand beside a road; the
        // crown of one that the canopy shows is not over it.
        let reach = if apart == Some(APART[1]) { radius } else { 0. };
        if standing.near(p, apart.unwrap_or(0.5)) || !obstacles.open(p, reach) {
            return;
        }
        standing.add(p);
        roots.push(Root { lat, lon, source: Source::Measured { kind, height, radius } });
    };
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", args.inventory.display());
    for record in csv::Reader::from_path(&args.inventory).map_err(|e| describe(&e))?.records() {
        let row = record.map_err(|e| describe(&e))?;
        let degrees = |n: usize| row[n].parse::<f64>().map_err(|e| describe(&e));
        let (lat, lon) = (degrees(2)?, degrees(3)?);
        if row[1].contains("Stump") || row[1].to_lowercase().contains("site") || !mask.contains(lat, lon) {
            continue;
        }
        // The girth says how old it is: the diameter of the trunk, inches.
        let across = row[4].parse::<f64>().ok().filter(|d| *d > 0.).unwrap_or(10.);
        let kind = of_species(&row[1]).unwrap_or(Kind::Broadleaf);
        plant(lat, lon, kind, kind.form().height * (across / 20.).sqrt().clamp(0.32, 1.3), None);
    }
    for &Root { lat, lon, source } in mapped.iter().filter(|r| mask.contains(r.lat, r.lon)) {
        if let Source::Mapped(kind) = source {
            let kind = kind.unwrap_or(Kind::Broadleaf);
            plant(lat, lon, kind, crate::kinds::planted_height(kind, seed(lat, lon)), Some(APART[0]));
        }
    }
    let canopy = fs::read(&args.canopy).map_err(|e| format!("{}: {e}", args.canopy.display()))?;
    if canopy.len() != (COLUMNS * ROWS) as usize {
        return Err("wrong canopy grid dimensions".into());
    }
    // One place of each three by three.
    for y in (0..ROWS).step_by(3) {
        for x in (0..COLUMNS).step_by(3) {
            let seed = noise::xxh32(noise::VEGETATION.key().0, &[x, y]);
            let (x, y) = (x + seed % 3, y + (seed / 3) % 3);
            if x >= COLUMNS || y >= ROWS {
                continue;
            }
            let kind = match canopy[(y * COLUMNS + x) as usize] {
                0 => continue,
                2 => Kind::Redwood,
                3 => Kind::Eucalyptus,
                // Monterey cypress and pine stand mixed.
                4 if seed >> 8 & 1 == 0 => Kind::Pine,
                4 => Kind::Cypress,
                5 => Kind::LiveOak,
                _ => Kind::Broadleaf,
            };
            let height = kind.form().height * (0.9 + 0.35 * unit(hash(&[seed])));
            plant(south + (f64::from(y) + 0.5) * STEP, west + (f64::from(x) + 0.5) * STEP, kind, height, Some(APART[1]));
        }
    }
    Ok(Corridor {
        attribution: vec!["San Francisco Public Works Street Tree Inventory (DataSF)".into(), "San Francisco Planning, Urban Tree Canopy; GOGA Fine Scale Vegetation (2018), NPS and partners".into()],
        mask,
        roots,
    })
}

fn seed(lat: f64, lon: f64) -> u32 {
    hash(&[(lat * 1e7).round() as i32 as u32, (lon * 1e7).round() as i32 as u32])
}
