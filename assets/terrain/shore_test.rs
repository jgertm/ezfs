//! Checks what the built Bay Area tiles have as water against the real
//! world: places, and the terrain as a whole.

use terrain::Surface;
use std::fs;

use built::index;
use terrain::{GRID, Geoid, Tile, TileId};

const ROOT_LEVEL: u8 = 8;
const LEAF_LEVEL: u8 = 13;
/// The set's root tiles: columns and rows at `ROOT_LEVEL`.
const ROOTS: [std::ops::Range<u32>; 2] = [81..84, 180..183];

fn load(id: TileId) -> Tile {
    let path = index().locate(id).unwrap_or_else(|| panic!("no tile {id:?}"));
    terrain::decode(&fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn sea_level() -> Geoid {
    Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap()
}

/// The share of water and the height above sea level at a place, on the
/// finest tiles.
fn at(sea: &Geoid, lat: f64, lon: f64) -> (f64, f64) {
    let tile = load(TileId::containing(LEAF_LEVEL, lat, lon));
    (tile.water(lat, lon), tile.height(lat, lon) - sea.height(lat, lon))
}

#[test]
fn the_sea_is_water_at_sea_level() {
    let sea = sea_level();
    for (name, lat, lon) in [
        // The bay at the Dumbarton Bridge, which 3DEP has as mud a
        // metre below sea level, or as water flattened there.
        ("the channel under the Dumbarton Bridge's main span", 37.5068, -122.1168),
        ("the flats under the bridge's western spans", 37.5035, -122.1225),
        ("the flats under the bridge's eastern spans", 37.5090, -122.1120),
        ("the south bay between the bridge and Alviso", 37.480, -122.090),
        ("the bay off Coyote Point", 37.60, -122.25),
        ("Redwood Creek, the Port of Redwood City's channel", 37.513, -122.210),
        ("the Golden Gate", 37.815, -122.478),
        ("Carquinez Strait", 38.060, -122.200),
        ("Suisun Bay", 38.07, -122.05),
        ("Tomales Bay", 38.15, -122.90),
        ("Drakes Estero", 38.05, -122.94),
        ("the channel of Bolinas Lagoon", 37.908, -122.682),
        ("Elkhorn Slough", 36.84, -121.745),
        // A tidal lagoon in Oakland, behind a culvert.
        ("Lake Merritt", 37.803, -122.258),
    ] {
        let (water, height) = at(&sea, lat, lon);
        assert!(water > 0.99, "{name}: water {water:.2}");
        assert!(height.abs() < 0.3, "{name}: {height:.2} m above sea level");
    }
}

#[test]
fn land_by_the_sea_is_dry() {
    let sea = sea_level();
    for (name, lat, lon) in [
        ("Palo Alto airport's runway", 37.4611, -122.1150),
        ("San Francisco airport, runway 28L", 37.6117, -122.3580),
        ("Oakland airport", 37.72, -122.22),
        ("the Coyote Hills", 37.553, -122.090),
        ("the bank the road leaves the Dumbarton Bridge on", 37.5249, -122.0999),
        ("Alameda", 37.77, -122.27),
        ("Treasure Island", 37.823, -122.370),
        ("Alcatraz", 37.8267, -122.4230),
        ("Angel Island", 37.862, -122.431),
        ("Southeast Farallon Island", 37.6989, -123.0034),
        // Built on filled marsh, about at sea level, behind a levee.
        ("Foster City", 37.555, -122.265),
        // Below sea level behind their levees.
        ("Alviso", 37.426, -121.975),
        ("a Delta island", 38.03, -121.62),
        // The lagoon's flats, which the survey has above sea level.
        ("the flats of Bolinas Lagoon", 37.92, -122.68),
    ] {
        let (water, _) = at(&sea, lat, lon);
        assert!(water < 0.01, "{name}: water {water:.2}");
    }
    let (_, alviso) = at(&sea, 37.426, -121.975);
    let (_, delta) = at(&sea, 38.03, -121.62);
    assert!(alviso < 0.0 && delta < -2.0, "Alviso is at {alviso:.2} m and the Delta island at {delta:.2} m");
}

#[test]
fn waters_inland_are_level_at_their_own_height() {
    let sea = sea_level();
    // Heights above sea level, m, and how far the water may be from
    // them: a reservoir's spillway, which it is at or below.
    for (name, lat, lon, metres, within) in [
        // San Francisco PUC: spillway at 283.9 ft.
        ("Lower Crystal Springs Reservoir", 37.5275, -122.3620, 86.5, 5.0),
        // East Bay MUD: spillway at 313.7 ft.
        ("San Pablo Reservoir", 37.925, -122.245, 95.6, 5.0),
        // US Bureau of Reclamation: Glory Hole spillway at 440 ft.
        ("Lake Berryessa", 38.58, -122.23, 134.1, 10.0),
        // San Francisco PUC: spillway at 756 ft.
        ("Calaveras Reservoir", 37.47, -121.82, 230.4, 12.0),
        // A salt pond of the Don Edwards refuge, and the forebay the
        // Delta's pumps draw from: about at sea level, either side.
        ("an Alviso salt pond", 37.44, -122.02, 0.0, 1.5),
        ("Clifton Court Forebay", 37.84, -121.575, 0.0, 1.5),
        // The Sacramento River, tidal here.
        ("the Sacramento River at Rio Vista", 38.155, -121.685, 0.0, 1.5),
    ] {
        let (water, height) = at(&sea, lat, lon);
        assert!(water > 0.99, "{name}: water {water:.2}");
        assert!((height - metres).abs() < within, "{name}: {height:.2} m above sea level, expected {metres}");
        // Level: the same height 20 m away.
        let (_, beside) = at(&sea, lat + 0.0002, lon);
        assert!(name.contains("River") || (beside - height).abs() < 0.13, "{name}: {height:.2} m, and {beside:.2} m beside");
    }
}

/// One bit for every sample of the set's finest level.
struct Bits {
    words: Vec<u64>,
}

impl Bits {
    fn new(width: usize, height: usize) -> Bits {
        Bits { words: vec![0; (width * height).div_ceil(64)] }
    }

    fn get(&self, n: usize) -> bool {
        self.words[n / 64] >> (n % 64) & 1 == 1
    }

    fn set(&mut self, n: usize, on: bool) {
        self.words[n / 64] = self.words[n / 64] & !(1 << (n % 64)) | (on as u64) << (n % 64);
    }
}

/// Square kilometres of: water at sea level; all water; and dry ground
/// more than a quarter of a metre below sea level that the sea could
/// reach, through other such ground, without crossing anything higher.
fn census() -> (f64, f64, f64) {
    let sea_level = sea_level();
    let cells = GRID - 1;
    let span = 1usize << (LEAF_LEVEL - ROOT_LEVEL);
    let (width, height) = (ROOTS[0].len() * span * cells, ROOTS[1].len() * span * cells);
    let (west, south) = (ROOTS[0].start as usize * span, ROOTS[1].start as usize * span);
    let mut sea = Bits::new(width, height);
    let mut low = Bits::new(width, height);
    let mut water_cells = vec![0u64; height];
    let mut wets = Bits::new(width, height);
    let mut open = Bits::new(width, height);
    // Every leaf tile is read and its samples told apart on every core
    // (reading and decoding them is most of the work), each sample a
    // byte: 1 the sea, 2 low ground, 4 water. Then into the maps, in
    // order.
    let tiles: Vec<(usize, usize)> = (0..ROOTS[1].len() * span).flat_map(|ty| (0..ROOTS[0].len() * span).map(move |tx| (tx, ty))).collect();
    let told = laps::parallel::map(&tiles, |_, &(tx, ty)| {
        let id = TileId { level: LEAF_LEVEL, x: (west + tx) as u32, y: (south + ty) as u32 };
        let tile = load(id);
        // Sea level changes by millimetres across a tile.
        let geoid = |i: usize, j: usize| {
            let (lat, lon) = id.sample_position(i, j);
            sea_level.height(lat, lon)
        };
        let corners = [geoid(0, 0), geoid(cells, 0), geoid(0, cells), geoid(cells, cells)];
        let mut samples = vec![0u8; cells * cells];
        for j in 0..cells {
            let v = j as f64 / cells as f64;
            for i in 0..cells {
                let u = i as f64 / cells as f64;
                let level = corners[0] * (1.0 - u) * (1.0 - v) + corners[1] * u * (1.0 - v) + corners[2] * (1.0 - u) * v + corners[3] * u * v;
                let above = tile.at(i, j) - level;
                let wet = tile.water[j * GRID + i] >= 128;
                samples[j * cells + i] = (wet && above.abs() < 0.3) as u8 | ((!wet && above < -0.25) as u8) << 1 | (wet as u8) << 2;
            }
        }
        samples
    });
    for (&(tx, ty), samples) in tiles.iter().zip(&told) {
        for j in 0..cells {
            for i in 0..cells {
                let sample = samples[j * cells + i];
                let n = (ty * cells + j) * width + tx * cells + i;
                sea.set(n, sample & 1 != 0);
                low.set(n, sample & 2 != 0);
                water_cells[ty * cells + j] += (sample >> 2 & 1) as u64;
                wets.set(n, sample & 4 != 0);
            }
        }
    }

    // Flood the low ground from the sea, a sample at a time, through
    // the four neighbours that share an edge, and only through ground
    // with nothing but low ground or sea around it: a passage three
    // samples wide. At 10 m to a sample a levee is one or two samples
    // and has gaps, and a river's mapped outline lies over its foot;
    // a tidal flat is hundreds of samples wide.
    let neighbours = |n: usize| {
        let (col, row) = (n % width, n / width);
        [
            (col > 0).then(|| n - 1),
            (col + 1 < width).then(|| n + 1),
            (row > 0).then(|| n - width),
            (row + 1 < height).then(|| n + width),
        ]
    };
    let mut wide = Bits::new(width, height);
    for row in 1..height - 1 {
        for col in 1..width - 1 {
            let n = row * width + col;
            let around = || (0..9).map(|k| n + k % 3 * width - width + k / 3 - 1);
            wide.set(n, low.get(n) && around().all(|m| low.get(m) || sea.get(m)));
        }
    }
    let below = low;
    let mut low = wide;
    let mut pending: Vec<u32> = (0..width * height)
        .filter(|&n| low.get(n) && neighbours(n).into_iter().flatten().any(|m| sea.get(m)))
        .map(|n| n as u32)
        .collect();
    let mut flooded = vec![0u64; height];
    for &n in &pending {
        low.set(n as usize, false);
    }
    while let Some(n) = pending.pop() {
        flooded[n as usize / width] += 1;
        open.set(n as usize, true);
        for m in neighbours(n as usize).into_iter().flatten() {
            if low.get(m) {
                low.set(m, false);
                pending.push(m as u32);
            }
        }
    }

    // A map of it, an eighth of the samples each way, to look at when
    // the figure changes: the sea blue, other water pale blue, low
    // ground open to the sea red, other ground below sea level yellow.
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        let pixel = |n: usize| -> [u8; 3] {
            if sea.get(n) {
                [40, 80, 200]
            } else if wets.get(n) {
                [90, 200, 230]
            } else if open.get(n) {
                [230, 40, 40]
            } else if below.get(n) {
                [240, 200, 60]
            } else {
                [120, 150, 110]
            }
        };
        let mut map = format!("P6 {} {} 255\n", width / 8, height / 8).into_bytes();
        for row in (0..height / 8).rev() {
            map.extend((0..width / 8).flat_map(|col| pixel(row * 8 * width + col * 8)));
        }
        fs::write(format!("{dir}/low_ground.ppm"), map).unwrap();
    }
    let step = TileId::size_at(LEAF_LEVEL) / cells as f64;
    let origin = TileId { level: LEAF_LEVEL, x: west as u32, y: south as u32 }.south();
    // A degree of latitude on the ellipsoid here, km, and a cell's area.
    let degree = 111.0;
    let area = |row: usize| {
        let lat = origin + row as f64 * step;
        (step * degree).powi(2) * lat.to_radians().cos()
    };
    let total = |counts: &[u64]| counts.iter().enumerate().map(|(row, &n)| n as f64 * area(row)).sum::<f64>();
    let mut sea_cells = vec![0u64; height];
    for n in 0..width * height {
        sea_cells[n / width] += sea.get(n) as u64;
    }
    (total(&sea_cells), total(&water_cells), total(&flooded))
}

#[test]
fn no_low_ground_lies_open_to_the_sea() {
    let (sea, water, open) = census();
    println!(
        "{sea:.0} km2 of water at sea level, {water:.0} km2 of water in all, {open:.1} km2 of dry ground below the sea \
         and open to it"
    );
    // Dry ground below sea level is behind something: a levee, a dune,
    // a rise. Where the tiles have it open to the sea on a broad front,
    // they have a tidal flat, or the sea itself, as land. With water
    // taken from 3DEP's zero heights alone that was 577 km2: every
    // tidal flat of the bay, all of Suisun Bay, and a fringe along the
    // whole coast. What is left is three islands of the Delta, which
    // are metres below sea level and dry, behind levees the map's
    // river outlines lie over: 78 km2.
    assert!(open < 100.0, "{open:.1} km2 of dry ground below sea level is open to the sea");
    // The Pacific and the bays in the set: 12,248 km2.
    assert!((12_100.0..12_400.0).contains(&sea), "{sea:.0} km2 of sea");
    // And 466 km2 of lakes, reservoirs, ponds and rivers above it.
    assert!(water - sea > 400.0, "{:.0} km2 of water inland", water - sea);
}
