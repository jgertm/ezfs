//! How far the wind has blown over water to reach each point around the
//! camera: the fetch, which sets how young and short the waves are
//! (render/src/waves.rs). San Francisco Bay's waves grow over 5 to 20 km
//! of water; the open Pacific's over thousands.
//!
//! Worked out on the coarse level of the heightfield, 480 m apart, from
//! the tiles' water: a point on land has none; a point on water has the
//! fetch of the point twice a spacing upwind, plus that distance. Points
//! whose upwind neighbour is outside the level march on upwind over the
//! loaded tiles, in steps that grow with the distance, until land or
//! `LIMIT`. The wind is the same everywhere in each place's own north
//! and east, as the weather has it, and blows straight over the level.

use glam::DVec3;
use render::{HEIGHTFIELD_SIZE, HEIGHTFIELD_SPACING};
use sim::geodesy;
use terrain::Tiles;

/// The longest fetch counted, m. A wind of 10 m/s raises a fully
/// developed sea within it to 1% (Elfouhaily et al. 1997, eq. 37); a
/// gale's sea is counted a little younger than it would be.
pub const LIMIT: f64 = 2.0e6;

/// `f` of 0 to `n`, in order, shared out over the machine's cores: for work
/// that a frame waits for. The page has one thread, which does it all.
pub fn spread<R: Send>(n: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let share = n.div_ceil(cores).max(1);
        let f = &f;
        std::thread::scope(|scope| {
            let shares: Vec<_> = (0..n).step_by(share).map(|from| scope.spawn(move || (from..(from + share).min(n)).map(f).collect::<Vec<R>>())).collect();
            shares.into_iter().flat_map(|share| share.join().expect("a share of the work")).collect()
        })
    }
    #[cfg(target_arch = "wasm32")]
    (0..n).map(f).collect()
}

/// Whether the tiles have water at a point, ECEF.
pub fn wet(tiles: &Tiles, p: DVec3) -> bool {
    wet_at(tiles, geodesy::near_ellipsoid(p))
}

/// As `wet`, at a latitude and longitude, rad.
fn wet_at(tiles: &Tiles, (lat, lon): (f64, f64)) -> bool {
    tiles.water(lat.to_degrees(), lon.to_degrees()).unwrap_or(0.0) >= 0.5
}

/// The fetch from `start` (ECEF, on the ellipsoid), marching upwind over
/// the tiles: `towards` is the way the wind blows, north and east parts
/// of a unit vector.
fn march(tiles: &Tiles, start: DVec3, towards: [f64; 2]) -> f64 {
    let mut p = start;
    let (mut lat, mut lon) = geodesy::near_ellipsoid(start);
    let mut gone = 0.0;
    while gone < LIMIT {
        let step = (0.05 * gone).max(2.0 * HEIGHTFIELD_SPACING[1]);
        let frame = geodesy::ned_frame(lat, lon);
        let back = -(frame * DVec3::new(towards[0], towards[1], 0.0));
        // The longest step ends 800 m above the ellipsoid.
        (lat, lon) = geodesy::near_ellipsoid(p + back * step);
        p = geodesy::to_ecef(geodesy::Geodetic { lat, lon, height: 0.0 });
        gone += step;
        if !wet_at(tiles, (lat, lon)) {
            return gone;
        }
    }
    LIMIT
}

/// The fetch at each point of the coarse level, m, row by row from the
/// south, each from the west, as `render::Heightfield` holds them;
/// `position(i, j)` is the point of column i, row j.
pub fn build(tiles: &Tiles, wind: DVec3, position: impl Fn(usize, usize) -> DVec3 + Sync) -> Vec<f32> {
    build_with_water(tiles, wind, &position, |i, j| wet(tiles, position(i, j)))
}

/// As `build`, with water already sampled at exactly the same positions.
/// Only the initial water mask is shared; boundary marches still query tiles.
pub fn build_with_water(tiles: &Tiles, wind: DVec3, position: impl Fn(usize, usize) -> DVec3 + Sync, water: impl Fn(usize, usize) -> bool) -> Vec<f32> {
    let mut building = Building::new(wind);
    building.advance(tiles, &position, &water, usize::MAX);
    building.finish()
}

/// What a march upwind counts as in `Building::advance`, in cells: it
/// asks the tiles for water at some hundred points.
pub const MARCH_WORK: usize = 64;

/// A level's fetch as it is worked out, some cells at a time.
pub struct Building {
    /// The way the wind blows, north and east; none in a calm.
    towards: Option<[f64; 2]>,
    fetch: Vec<f64>,
    /// The cells done, in the order of the wind.
    done: usize,
    /// The work done so far, as `advance` counts it.
    pub spent: usize,
}

impl Building {
    pub fn new(wind: DVec3) -> Building {
        let speed = wind.truncate().length();
        // North and east, as the weather has the wind.
        let towards = (speed >= 1e-6).then(|| [wind.x / speed, wind.y / speed]);
        Building { towards, fetch: Vec::new(), done: 0, spent: 0 }
    }

    /// Works out the next cells, `work` of them at most, a march
    /// counting as `MARCH_WORK`. Returns whether every cell is done.
    /// Asked for all of them, it marches from many cells at once.
    pub fn advance(&mut self, tiles: &Tiles, position: impl Fn(usize, usize) -> DVec3 + Sync, water: impl Fn(usize, usize) -> bool, work: usize) -> bool {
        let n = HEIGHTFIELD_SIZE;
        let Some(towards) = self.towards else { return true };
        if self.fetch.is_empty() {
            self.fetch = vec![0.0f64; n * n];
        }
        // On the level's axes, east (columns) and north (rows).
        let (ue, un) = (towards[1], towards[0]);
        let spacing = HEIGHTFIELD_SPACING[1];
        let mut spent = 0;
        // The cell done in turn, and the point two spacings upwind of it.
        let column_row = |cell: usize| (if ue < 0.0 { n - 1 - cell % n } else { cell % n }, if un < 0.0 { n - 1 - cell / n } else { cell / n });
        let upwind = |i: usize, j: usize| (i as f64 - 2.0 * ue, j as f64 - 2.0 * un);
        let outside = |(x, y): (f64, f64)| x < 0.0 || y < 0.0 || x > (n - 1) as f64 || y > (n - 1) as f64;
        let mut marched = (work == usize::MAX).then(|| {
            let cells: Vec<_> = (self.done..n * n).map(column_row).filter(|&(i, j)| outside(upwind(i, j)) && water(i, j)).collect();
            spread(cells.len(), |c| march(tiles, position(cells[c].0, cells[c].1), towards)).into_iter()
        });
        // A contributing neighbour lies in an earlier row or earlier in
        // this row when both axes are traversed in the wind direction.
        while self.done < n * n && spent < work {
            let cell = self.done;
            self.done += 1;
            spent += 1;
            let (i, j) = column_row(cell);
            if !water(i, j) {
                continue;
            }
            let k = j * n + i;
            // Its four neighbours are all upwind of this point, and done.
            let (x, y) = upwind(i, j);
            self.fetch[k] = if outside((x, y)) {
                spent += MARCH_WORK;
                marched.as_mut().map_or_else(|| march(tiles, position(i, j), towards), |all| all.next().expect("a march for each cell"))
            } else {
                let (x0, y0) = (x.floor() as usize, y.floor() as usize);
                let (x1, y1) = ((x0 + 1).min(n - 1), (y0 + 1).min(n - 1));
                let (fx, fy) = (x - x0 as f64, y - y0 as f64);
                let at = |a: usize, b: usize| self.fetch[b * n + a];
                let upwind = (at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx) * (1.0 - fy) + (at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx) * fy;
                (upwind + 2.0 * spacing).min(LIMIT)
            };
        }
        self.spent += spent;
        self.done == n * n
    }

    /// The fetch, every cell done.
    pub fn finish(self) -> Vec<f32> {
        match self.towards {
            None => vec![LIMIT as f32; HEIGHTFIELD_SIZE * HEIGHTFIELD_SIZE],
            Some(_) => self.fetch.into_iter().map(|f| f as f32).collect(),
        }
    }
}
