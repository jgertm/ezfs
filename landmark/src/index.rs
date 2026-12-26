//! The landmarks the page can draw: `landmarks.json`, written by
//! `modeller index` from the entry each landmark's generator writes
//! beside its meshes, `<name>.landmark.json`.
//!
//! # Who owns a landmark
//!
//! Not a terrain tile. A bridge of 2.6 km lies across three tiles of
//! the finest level and across a tile edge at every level below 9; a
//! tile that owned it would have to be the one tile loaded whenever any
//! part of the bridge is in sight, and tiles are loaded by what part of
//! the ground is sharp enough, not by what stands on it. So a landmark
//! is a thing of its own, with its own bounds and its own levels of
//! detail, chosen from the same eye by the same measure as the terrain
//! (pixels per metre at the nearest point of its bounds), and fetched as
//! tiles are: under a digest, the coarse levels first.
//!
//! What a landmark shares with the tiles is its address. `tile` is the
//! tile that would list it in an index that is a tree like the
//! terrain's: the deepest tile that holds its centre and is at least
//! twice its radius across both ways (Ulrich's loose quadtree: a thing
//! is filed by its centre at the level its size picks, and never moves
//! up because it straddles an edge). A camera then looks for landmarks
//! in the tiles near it at each level, and no tile's list grows with
//! the world.
//!
//! # The tree
//!
//! The list is also a tree, so that a camera finds what is near it
//! without testing every landmark: `cells`, built with the list. A cell
//! is a tile of that loose quadtree, with the landmarks filed in it and
//! the cells under it that hold any; a cell with nothing of its own and
//! one cell under it is left out. Each has a sphere holding everything
//! under it and the thickness of the thickest thing there, so a region
//! with no landmark near, or none large enough to be seen from where the
//! camera is, is passed over in one test. The page walks it with the
//! scene's traversal (`Tree`): a cell adds what is filed in it to what
//! is drawn, and a landmark is a node of several levels of its own.
//!
//! # The file
//!
//! `landmarks.json`, `FORMAT` 2:
//!
//! - `format`: 2.
//! - `landmarks`: the entries, each as its generator wrote it (`Entry`).
//! - Optional `shadow_levels`: finest mesh path to minimum shadow LOD; an
//!   explicitly nominated aggregate caster does not change visible geometry.
//! - Optional `shadow_max_texel`: finest mesh path to the largest shadow texel
//!   worth drawing its narrow features into; later cascades omit that caster.
//! - `cells`: the tree, the root first (`Cell`): `tile`, level, x and y
//!   (none for the root, which holds both tiles of level 0); `centre`,
//!   ECEF, m, and `radius`, a sphere holding everything under it;
//!   `thickness`, m; `cells` and `landmarks`, what is under it, by number
//!   in their lists. Empty when there are no landmarks.
//! - An entry's optional `copies` (`Copies`): landmarks of one shape name the
//!   same files, and this says where each one's copies stand and their paint.
//! - Optional `grids`: landmarks made alike, written as rows (`Grid`).
//!   Each row has the landmark's number in `landmarks` as read whole.
//! - Optional `shapes`: landmarks that are copies of one shape, written as
//!   the shape's levels and a row for each landmark (`Copied`).
//! - `lights`: sets of lights that belong to no landmark, a region's,
//!   each cut into the tiles of `LIGHT_LEVEL` and served as a set of its
//!   own, `<index>_lights/<set>/<level>/<x>/<y>.lights.json`.
//!
//! A set of lights, a landmark's or a tile's (`Lights`), says where it
//! is served, its size, digest and count, and a sphere, `centre` and
//! `radius`, holding its lights wherever on the ground the page puts
//! them: the page fetches a set once it comes within reach.
//!
//! The build keeps each box and sphere to the millimetre (`Entry::rounded`),
//! so that a number takes few digits. A page has the same `grids` and `shapes`.
//!
//! # The pages
//!
//! The list is built whole, and the tests read it whole; the page reads
//! it in pages (`Index::paged`), so that what it fetches to start is the
//! part of the tree near it and not a list that grows with the world
//! (it was 20.6 MB, 4.3 MB on the wire, for the Bay Area alone):
//!
//! - **The root**, `index.json`, `PAGED`: the tree down to the first
//!   cell on each way down whose tile is of `PAGE_LEVEL` or finer, and
//!   every set of lights, the landmarks' own among them, each naming its
//!   landmark by its finest level's path (`Lights::landmark`), so that
//!   lights far off are fetched by their spheres as before. Such a cell
//!   has no `cells` or `landmarks` of its own here, and a `page`: where
//!   the rest of it is served, its size and its digest. A cell above
//!   that level with landmarks of its own has them in a page too.
//! - **A page**, `pages/<level>/<x>/<y>.json` (`Page`): the landmarks
//!   under its cell and the cells under it, numbered within the page,
//!   the first being the cell itself; and the shadows' settings of its
//!   landmarks. A landmark's lights are the root's, not repeated here.
//!
//! The page walks the root's tree; a cell whose page has not come is
//! content of one level the traversal asks for (`Tree`), so a page is
//! fetched when its cell's sphere is in sight and thick enough to see,
//! and the picture is not complete until it has come; then it is put
//! under its cell (`Index::merge`), the landmarks and cells numbered on
//! from those already there.
//!
//! # Which level is drawn
//!
//! A level made to a tolerance of t metres is good while t comes to no
//! more than `FLAT_ENOUGH` pixels at the nearest point of the
//! landmark's box: the measure the terrain thins its triangles by.
//! `level` picks the coarsest that is. Parts thinner than a pixel are
//! not left out when they get small: the page draws them a pixel wide
//! and fainter, and only once a part would cover less than `GONE` of a
//! pixel's width is it faded out altogether (`landmark.wgsl`). A
//! generator may therefore leave a part out of a level of tolerance t
//! if it is no thicker than `GONE * t / FLAT_ENOUGH`: by the time that
//! level is drawn, the part has faded out. `visible` says the same of
//! the whole landmark.

use geodesy::Geodetic;
use glam::{DVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use terrain::TileId;

use crate::mesh::{PlacedLevel, Placement};

pub const FORMAT: u32 = 2;

/// The root of the paged list, and its pages: see "The pages".
pub const PAGED: u32 = 3;

/// The level of the tiles the list is paged at: 0.35 by 0.18 degrees,
/// about 20 km by 20 km at 37 degrees. At 9, the Bay Area's largest page
/// was 1.8 MB; at 11, its 388 pages had a median of 7 kB.
pub const PAGE_LEVEL: u32 = 10;

/// A level is drawn while its tolerance is no more than `FLAT_ENOUGH`
/// pixels, as the terrain's triangles are thinned; a part whose thickness
/// comes to less than `GONE` of a pixel is not drawn (mirrored in
/// `render/shaders/landmark.wgsl`). The scene's, for everything drawn.
pub use scene::{FLAT_ENOUGH, GONE};

/// The crown of a tree, in pixels, at which the renderer has shrunk it to
/// nothing (render/src/thin.rs): a tile of trees is drawn until its
/// widest crown is as small.
pub const FAR_CROWN: f64 = 1.5;

/// The crowns, in pixels, under which the renderer thins trees and the trees
/// of a closed wood (render/src/thin.rs). A coarser level of a tile of trees
/// is drawn from where that leaves as few.
pub const NEAR_CROWN: f64 = 6.0;
pub const CLOSED_CROWN: f64 = 13.5;

/// `FAR_CROWN` of a closed wood.
pub const CLOSED_FAR: f64 = 3.0;

/// How many pixels across a landmark's sphere must come to at its
/// nearest point for it to be drawn at all: one, a choice. Smaller, it
/// would be a speck fainter than its thickness makes it, under a pixel;
/// its lights, which a beacon is seen by from far beyond, are chosen by
/// their own rule (`Lights`, app/src/lights.rs) and stay.
pub const SPECK: f64 = 1.0;

/// The thickness a landmark is taken to have for the scene's traversal,
/// which passes over a node thinner than `GONE` of a pixel: the lesser
/// of its own and what its sphere comes to `SPECK` pixels across at,
/// so that one test leaves out both. A sphere of radius r comes to
/// fewer than `SPECK` pixels where a metre is fewer than SPECK / 2r, and
/// a thickness of GONE * 2r / SPECK to fewer than GONE there.
pub fn culled_thickness(thickness: f64, radius: f64) -> f64 {
    thickness.min(GONE * 2.0 * radius / SPECK)
}

/// The thickest a part may be to be left out of a level of `tolerance`.
pub fn left_out(tolerance: f64) -> f64 {
    GONE * tolerance / FLAT_ENOUGH
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Level {
    /// How far the shape may be from the finest level's, m.
    pub tolerance: f64,
    /// Where the file is served, from the site's root.
    pub path: String,
    /// The file's size, bytes, and as inflated.
    pub bytes: u64,
    pub inflated: u64,
    /// Of the file: it is asked for as `<path>?v=<digest>` and never
    /// changes at that address.
    pub digest: String,
    pub triangles: u64,
    /// What an airport lays on the ground at this level, drawn with it:
    /// `landmark_paving`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pavement: Option<Paved>,
}

/// A level's pavement: where its file is served, its size, its digest
/// as a level's, and how many triangles it has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Paved {
    pub path: String,
    pub bytes: u64,
    pub inflated: u64,
    pub digest: String,
    pub triangles: u64,
    /// On an airport's finest level: its far field, the pavement's
    /// cover over its plan, and the mesh the page draws it on
    /// (`landmark_paving::far_field`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub far: Option<Far>,
}

/// An airport's far field: its texture's file and its mesh's, each
/// where it is served, its size and its digest, as a level's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Far {
    pub field: String,
    pub field_bytes: u64,
    pub field_digest: String,
    pub mesh: String,
    pub mesh_bytes: u64,
    pub mesh_digest: String,
    pub mesh_triangles: u64,
}

/// The lights a landmark has: a `lights::Set`, JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lights {
    /// Where the file is served, its size and its digest, as a level's.
    pub path: String,
    pub bytes: u64,
    pub digest: String,
    pub count: u64,
    /// A sphere holding every light of the set, ECEF, m, wherever on the
    /// ground the page puts those that stand on it: what the page fetches
    /// the set by (`RELIEF`).
    pub centre: [f64; 3],
    pub radius: f64,
    /// In the paged list's root, the landmark whose lights these are, by
    /// the path of its finest level: none for a region's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landmark: Option<String>,
}

/// How far a light that stands on the ground may be from the ellipsoid
/// point it is given at, m, once the page puts it on the ground it
/// draws: Everest and the Dead Sea shore are both within it.
pub const RELIEF: f64 = 9000.0;

/// The level of the tiles a region's lights are cut into, each a set of
/// its own fetched as it comes within reach: 0.35 degrees, 39 km from
/// south to north.
pub const LIGHT_LEVEL: u8 = 9;

impl Lights {
    /// The entry of a set of lights, written as `json`, served at `path`.
    pub fn of(set: &lights::Set, json: &str, path: String) -> Lights {
        let (centre, radius) = bounds(&set.lights);
        Lights { path, bytes: json.len() as u64, digest: digest(json.as_bytes()), count: set.lights.len() as u64, centre: centre.to_array(), radius, landmark: None }
    }
}

/// A sphere holding lights wherever the page puts them: one standing on
/// the ground is given at the ellipsoid under it, and is drawn up to
/// `RELIEF` and its mount above or below that.
pub fn bounds(lights: &[lights::Light]) -> (DVec3, f64) {
    if lights.is_empty() {
        return (DVec3::ZERO, 0.0);
    }
    scene::Volume::union_sphere(lights.iter().map(|l| (DVec3::from_array(l.at), if l.ground { RELIEF + l.mount.abs() as f64 } else { 0.0 })))
}

/// A region's lights cut into sets by the tiles of `LIGHT_LEVEL` they
/// stand in, south to north and west to east, each named by its tile.
pub fn cut(set: &lights::Set) -> Vec<(TileId, lights::Set)> {
    let mut tiles: std::collections::BTreeMap<TileId, Vec<lights::Light>> = Default::default();
    for light in &set.lights {
        let g = geodesy::from_ecef(DVec3::from_array(light.at));
        tiles.entry(TileId::containing(LIGHT_LEVEL, g.lat.to_degrees(), g.lon.to_degrees())).or_default().push(light.clone());
    }
    tiles
        .into_iter()
        .map(|(tile, lights)| {
            let name = format!("{}, tile {}/{}/{}", set.name, tile.level, tile.x, tile.y);
            (tile, lights::Set { format: set.format, name, attribution: set.attribution.clone(), sources: set.sources.clone(), lights })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    /// Notices the page must show while it draws the landmark.
    pub attribution: Vec<String>,
    /// A box that holds every level: its middle, ECEF, m, and three
    /// vectors at right angles from the middle to the middles of three
    /// of its faces.
    pub centre: [f64; 3],
    pub half: [[f64; 3]; 3],
    /// The radius of the sphere about `centre` that holds the box, m.
    pub radius: f64,
    /// How thick its thickest part is, m: when that is `GONE` of a
    /// pixel, nothing of it is drawn.
    pub thickness: f64,
    /// The tile that would list it: level, x, y. See the module's notes.
    pub tile: [u32; 3],
    /// Finest first.
    pub levels: Vec<Level>,
    /// Its lights, if it has any: drawn whenever they are in sight, at
    /// night (README, "Lights").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lights: Option<Lights>,
    /// Where copies of its levels' shape stand, if other landmarks have the
    /// same files: `Entry::decode` puts them there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies: Option<Copies>,
}

/// The copies of a shape whose files several landmarks have.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Copies {
    /// ECEF, m.
    pub origin: [f64; 3],
    /// Each copy's place from the origin, m, and the quaternion that turns
    /// it: x, y, z, then x, y, z, w.
    pub at: Vec<[f32; 7]>,
    /// The materials that these copies have in place of the files' own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paint: Vec<[u8; 2]>,
}

/// A level from its file, with its landmark's copies if it has them.
pub fn placed(bytes: &[u8], copies: Option<&Copies>) -> Result<PlacedLevel, String> {
    let level = PlacedLevel::decode(bytes)?;
    Ok(match copies { Some(copies) => copies.of(level), None => level })
}

impl Copies {
    fn of(&self, level: PlacedLevel) -> PlacedLevel {
        let PlacedLevel { mut model, mut faces, .. } = level;
        model.origin = DVec3::from_array(self.origin);
        for v in &mut faces.vertices {
            if let Some([_, to]) = self.paint.iter().find(|[from, _]| *from == v.material) {
                v.material = *to;
            }
        }
        let placements = self.at.iter().map(|&[x, y, z, i, j, k, w]| Placement { translation: Vec3::new(x, y, z), rotation: Quat::from_xyzw(i, j, k, w).normalize(), scale: Vec3::ONE }).collect();
        PlacedLevel { model, faces, placements }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(into = "Listed", try_from = "Listed")]
pub struct Index {
    pub format: u32,
    pub landmarks: Vec<Entry>,
    /// Optional minimum shadow LOD, keyed by the finest mesh's served path.
    /// A generator may nominate an aggregate caster while preserving visible detail.
    /// With 0, each cascade takes the level its texel asks for, also of a
    /// landmark in sight.
    /// Its outer hull must agree with the visible surface to avoid self-shadow artifacts.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub shadow_levels: std::collections::BTreeMap<String, usize>,
    /// Omit nominated narrow casters from cascades coarser than this texel size.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub shadow_max_texel: std::collections::BTreeMap<String, f64>,
    /// The tree of the landmarks: `cells`.
    #[serde(default)]
    pub cells: Vec<Cell>,
    /// Sets of lights that belong to no landmark: a region's obstacles,
    /// cut into the tiles of `LIGHT_LEVEL` (`cut`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lights: Vec<Lights>,
}

impl Index {
    /// The index of these landmarks and sets of lights, with its tree.
    /// Each landmark's box and each cell's sphere are kept to the
    /// millimetre (`Entry::rounded`).
    pub fn new(landmarks: Vec<Entry>, lights: Vec<Lights>) -> Index {
        let landmarks: Vec<Entry> = landmarks.into_iter().map(Entry::rounded).collect();
        Index { format: FORMAT, cells: cells(&landmarks), landmarks, lights, shadow_levels: Default::default(), shadow_max_texel: Default::default() }
    }

    pub fn from_json(json: &str) -> Result<Index, String> {
        let index: Index = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if index.format != FORMAT {
            return Err(format!("landmark index format {}, not {FORMAT}", index.format));
        }
        // Each landmark's level count by the path of its finest level.
        let levels: std::collections::HashMap<&str, usize> = index.landmarks.iter()
            .filter_map(|e| e.levels.first().map(|l| (l.path.as_str(), e.levels.len())))
            .collect();
        for (path, &level) in &index.shadow_levels {
            let count = *levels.get(path.as_str()).ok_or_else(|| format!("unknown shadow caster {path}"))?;
            if level >= count { return Err(format!("invalid shadow level {level} for {path}")); }
        }
        for (path, &texel) in &index.shadow_max_texel {
            if !texel.is_finite() || texel <= 0. || !levels.contains_key(path.as_str()) {
                return Err(format!("invalid shadow texel limit for {path}"));
            }
        }
        Ok(index)
    }
}

impl Index {
    /// The root of the paged list: see "The pages".
    pub fn from_root_json(json: &str) -> Result<Index, String> {
        let index: Index = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if index.format != PAGED {
            return Err(format!("landmark index root format {}, not {PAGED}", index.format));
        }
        if !index.landmarks.is_empty() || index.cells.iter().any(|c| !c.landmarks.is_empty()) {
            return Err("a landmark index root with landmarks of its own".into());
        }
        Ok(index)
    }

    /// This list as the root of a paged list and its pages, each page its
    /// path under `dir` and its JSON: see "The pages".
    pub fn paged(&self, dir: &str) -> (Index, Vec<(String, String)>) {
        let mut root = Index { format: PAGED, landmarks: Vec::new(), cells: Vec::new(), lights: self.lights.clone(), shadow_levels: Default::default(), shadow_max_texel: Default::default() };
        root.lights.extend(self.landmarks.iter().filter_map(|e| {
            let mut lights = e.lights.clone()?;
            lights.landmark = Some(e.levels.first()?.path.clone());
            Some(lights)
        }));
        let mut pages = Vec::new();
        if !self.cells.is_empty() {
            self.page_walk(0, &mut root, &mut pages, dir);
        }
        (root, pages)
    }

    /// Copies cell `n` into `root`, its number there returned, and what is
    /// under it into pages where it is time to.
    fn page_walk(&self, n: usize, root: &mut Index, pages: &mut Vec<(String, String)>, dir: &str) -> u32 {
        let cell = &self.cells[n];
        let at = root.cells.len();
        root.cells.push(Cell { cells: Vec::new(), landmarks: Vec::new(), page: None, page_failed: false, ..cell.clone() });
        let deep = cell.tile.is_some_and(|t| t[0] >= PAGE_LEVEL);
        if deep || !cell.landmarks.is_empty() {
            // The page: this cell's landmarks, and, if it is deep enough,
            // everything under it.
            let mut page = Page { format: PAGED, landmarks: Vec::new(), cells: Vec::new(), shadow_levels: Default::default(), shadow_max_texel: Default::default() };
            self.page_copy(n, deep, &mut page);
            let name = match cell.tile {
                Some([level, x, y]) => format!("{dir}/{level}/{x}/{y}.json"),
                None => format!("{dir}/root.json"),
            };
            let json = serde_json::to_string(&page).expect("a page serialises");
            root.cells[at].page = Some(PageRef { path: name.clone(), bytes: json.len() as u64, digest: digest(json.as_bytes()) });
            pages.push((name, json));
        }
        if !deep {
            let children: Vec<u32> = cell.cells.iter().map(|&c| self.page_walk(c as usize, root, pages, dir)).collect();
            root.cells[at].cells = children;
        }
        at as u32
    }

    /// Copies cell `n` into `page`, with its landmarks and, if `deep`, the
    /// cells under it: its number in the page returned.
    fn page_copy(&self, n: usize, deep: bool, page: &mut Page) -> u32 {
        let cell = &self.cells[n];
        let at = page.cells.len();
        page.cells.push(Cell { cells: Vec::new(), landmarks: Vec::new(), page: None, page_failed: false, ..cell.clone() });
        let landmarks: Vec<u32> = cell
            .landmarks
            .iter()
            .map(|&l| {
                let mut entry = self.landmarks[l as usize].clone();
                let finest = entry.levels.first().map(|l| l.path.clone()).unwrap_or_default();
                if let Some(&level) = self.shadow_levels.get(&finest) {
                    page.shadow_levels.insert(finest.clone(), level);
                }
                if let Some(&texel) = self.shadow_max_texel.get(&finest) {
                    page.shadow_max_texel.insert(finest, texel);
                }
                // The root lists its lights.
                entry.lights = None;
                page.landmarks.push(entry);
                (page.landmarks.len() - 1) as u32
            })
            .collect();
        let cells: Vec<u32> = if deep { cell.cells.iter().map(|&c| self.page_copy(c as usize, true, page)).collect() } else { Vec::new() };
        page.cells[at].landmarks = landmarks;
        page.cells[at].cells = cells;
        at as u32
    }

    /// Puts a page that has come under cell `n`, with the landmarks `keep`
    /// keeps: they and its cells are numbered on from those here.
    pub fn merge(&mut self, n: usize, page: Page, keep: impl Fn(&Entry) -> bool) {
        let (cells_before, mut landmarks) = (self.cells.len() as u32, Vec::with_capacity(page.landmarks.len()));
        let mut number = vec![None; page.landmarks.len()];
        for (i, entry) in page.landmarks.into_iter().enumerate() {
            if keep(&entry) {
                number[i] = Some((self.landmarks.len() + landmarks.len()) as u32);
                landmarks.push(entry);
            }
        }
        self.landmarks.extend(landmarks);
        let renumber = |cell: &Cell| -> (Vec<u32>, Vec<u32>) {
            (cell.cells.iter().map(|&c| cells_before + c - 1).collect(), cell.landmarks.iter().filter_map(|&l| number[l as usize]).collect())
        };
        let (cells, landmarks) = renumber(&page.cells[0]);
        for cell in &page.cells[1..] {
            let (cells, landmarks) = renumber(cell);
            self.cells.push(Cell { cells, landmarks, page: None, page_failed: false, ..cell.clone() });
        }
        let cell = &mut self.cells[n];
        cell.cells.extend(cells);
        cell.landmarks.extend(landmarks);
        cell.page = None;
        self.shadow_levels.extend(page.shadow_levels);
        self.shadow_max_texel.extend(page.shadow_max_texel);
    }
}

/// A file's digest: the first eight bytes of its SHA-256, in hex.
pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// The tile that lists a landmark of this centre and radius: the
/// deepest that holds the centre and is at least `2 * radius` across,
/// from west to east at the centre's latitude and from south to north.
pub fn owner(centre: DVec3, radius: f64) -> TileId {
    let g = geodesy::from_ecef(centre);
    let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
    let foot = |lat: f64, lon: f64| geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0));
    let fits = |level: u8| {
        let id = TileId::containing(level, lat, lon);
        let (south, west, size) = (id.south(), id.west(), id.size());
        // Its width where the landmark is, and its height.
        let across = foot(lat, west).distance(foot(lat, west + size));
        let up = foot(south, west).distance(foot(south + size, west));
        across.min(up) >= 2.0 * radius
    };
    let level = (1..=24).take_while(|&level| fits(level)).last().unwrap_or(0);
    TileId::containing(level, lat, lon)
}

impl Entry {
    /// The entry with its box to the millimetre: the middle and the
    /// three vectors rounded, and the radius and the thickness grown to
    /// hold what they held. The list's numbers then take few digits.
    pub fn rounded(self) -> Entry {
        let centre = self.centre.map(mm);
        let half = self.half.map(|h| h.map(mm));
        let moved = (DVec3::from_array(centre) - DVec3::from_array(self.centre)).length()
            + self.half.iter().zip(&half).map(|(a, b)| (DVec3::from_array(*a) - DVec3::from_array(*b)).length()).sum::<f64>();
        Entry { centre, half, radius: up(self.radius + moved), thickness: up(self.thickness), ..self }
    }

    /// One of its levels, from the level's file.
    pub fn decode(&self, bytes: &[u8]) -> Result<PlacedLevel, String> {
        placed(bytes, self.copies.as_ref())
    }

    pub fn is_vegetation(&self) -> bool {
        self.is_ground_vegetation() || self.levels.first().is_some_and(|level|
            level.path.starts_with("assets/landmarks/regional_trees/"))
    }

    pub fn is_wind_farm(&self) -> bool {
        self.levels.first().is_some_and(|level| level.path.starts_with("assets/landmarks/wind_turbines/"))
    }

    /// Parked aircraft, which share their shapes' files, and the jet bridges
    /// at them (`assets/landmarks/airliners.bzl`).
    pub fn is_parked(&self) -> bool {
        self.copies.is_some() || self.levels.first().and_then(|level| level.path.strip_prefix("assets/landmarks/")).and_then(|path| path.split('/').next()).is_some_and(|dir| dir.ends_with("_airliners"))
    }

    pub fn is_ground_vegetation(&self) -> bool {
        self.levels.first().is_some_and(|level|
            level.path.starts_with("assets/landmarks/ground_vegetation/"))
    }

    pub fn centre(&self) -> DVec3 {
        DVec3::from_array(self.centre)
    }

    /// How far a point is from the box, m: 0 inside it.
    pub fn distance(&self, point: DVec3) -> f64 {
        let from_centre = point - self.centre();
        self.half
            .iter()
            .map(|&half| {
                let half = DVec3::from_array(half);
                let length = half.length();
                (from_centre.dot(half / length).abs() - length).max(0.0)
            })
            .fold(0.0, |sum: f64, d| sum + d * d)
            .sqrt()
    }

    /// Whether anything of it is drawn where a metre is
    /// `pixels_per_metre` pixels.
    pub fn visible(&self, pixels_per_metre: f64) -> bool {
        self.thickness * pixels_per_metre >= GONE
    }

    /// The level to draw where a metre is `pixels_per_metre` pixels at
    /// the nearest point of the box: the coarsest that is close enough,
    /// or the finest there is.
    pub fn level(&self, pixels_per_metre: f64) -> usize {
        (0..self.levels.len())
            .rev()
            .find(|&n| self.levels[n].tolerance * pixels_per_metre <= FLAT_ENOUGH)
            .unwrap_or(0)
    }
}

/// A cell of the index's tree: a tile of the loose quadtree the
/// landmarks are filed in (`owner`), with the landmarks filed there and
/// the cells under it that hold any. A cell with nothing of its own and
/// one cell under it is left out, its child standing in its place, so
/// the tree is no deeper than it has to be. The first cell is the root.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    /// The tile: level, x, y. The root, which holds both of level 0's
    /// tiles, has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<[u32; 3]>,
    /// A sphere holding everything under it, ECEF, m.
    pub centre: [f64; 3],
    pub radius: f64,
    /// The thickest thing under it, m, as the traversal takes it: the
    /// most `culled_thickness` of a landmark comes to, so that a cell
    /// all of whose landmarks are specks is passed over whole.
    pub thickness: f64,
    /// The cells under it, by number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<u32>,
    /// The landmarks filed in it, by number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub landmarks: Vec<u32>,
    /// In the paged list's root, where the rest of it is: until it has
    /// come and been put under it (`Index::merge`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageRef>,
    /// The page could not be had: not asked for again, nor waited for.
    #[serde(skip)]
    pub page_failed: bool,
}

/// Where a page of the list is served, its size and its digest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageRef {
    pub path: String,
    pub bytes: u64,
    pub digest: String,
}

/// A page of the list: see "The pages".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(into = "Listed", try_from = "Listed")]
pub struct Page {
    pub format: u32,
    pub landmarks: Vec<Entry>,
    /// The page's cell first: what is under it, numbered in this page.
    pub cells: Vec<Cell>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub shadow_levels: std::collections::BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub shadow_max_texel: std::collections::BTreeMap<String, f64>,
}

impl Page {
    pub fn from_json(json: &str) -> Result<Page, String> {
        let page: Page = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if page.format != PAGED {
            return Err(format!("landmark page format {}, not {PAGED}", page.format));
        }
        if page.cells.is_empty() {
            return Err("a landmark page without its cell".into());
        }
        let (cells, landmarks) = (page.cells.len() as u32, page.landmarks.len() as u32);
        if page.cells.iter().any(|c| c.cells.iter().any(|&n| n == 0 || n >= cells) || c.landmarks.iter().any(|&n| n >= landmarks)) {
            return Err("a landmark page numbers a cell or a landmark it does not have".into());
        }
        Ok(page)
    }
}

/// The cells of a list of landmarks, the root first.
pub fn cells(landmarks: &[Entry]) -> Vec<Cell> {
    let filed: Vec<Filed> = landmarks
        .iter()
        .map(|e| Filed { tile: TileId { level: e.tile[0] as u8, x: e.tile[1], y: e.tile[2] }, centre: e.centre(), radius: e.radius, thickness: culled_thickness(e.thickness, e.radius) })
        .collect();
    cells_of(&filed)
}

/// Something filed in a tile of the loose quadtree: a landmark, or a
/// group of lights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filed {
    pub tile: TileId,
    pub centre: DVec3,
    pub radius: f64,
    pub thickness: f64,
}

/// The cells of anything filed in the loose quadtree, the root first:
/// a cell's `landmarks` are then the numbers of the things in `filed`.
pub fn cells_of(filed: &[Filed]) -> Vec<Cell> {
    use std::collections::{BTreeMap, BTreeSet};
    let landmarks = filed;
    // Each tile on the way down to a landmark's: what is filed in it and
    // the tiles under it on the way.
    let mut tiles: BTreeMap<TileId, (BTreeSet<TileId>, Vec<u32>)> = BTreeMap::new();
    let mut tops = BTreeSet::new();
    for (n, entry) in landmarks.iter().enumerate() {
        let id = entry.tile;
        tiles.entry(id).or_default().1.push(n as u32);
        for up in (0..id.level).rev() {
            tiles.entry(id.ancestor(up)).or_default().0.insert(id.ancestor(up + 1));
        }
        tops.insert(id.ancestor(0));
    }
    struct Built {
        tile: Option<TileId>,
        cells: Vec<Built>,
        landmarks: Vec<u32>,
    }
    fn build(tiles: &BTreeMap<TileId, (BTreeSet<TileId>, Vec<u32>)>, tile: Option<TileId>, below: Vec<TileId>, landmarks: Vec<u32>) -> Built {
        let mut cells: Vec<Built> = below
            .into_iter()
            .map(|t| {
                let (below, landmarks) = &tiles[&t];
                build(tiles, Some(t), below.iter().copied().collect(), landmarks.clone())
            })
            .collect();
        if landmarks.is_empty() && cells.len() == 1 {
            return cells.pop().unwrap();
        }
        Built { tile, cells, landmarks }
    }
    if landmarks.is_empty() {
        return Vec::new();
    }
    let root = build(&tiles, None, tops.into_iter().collect(), Vec::new());
    // Flattened, each cell before those under it; its sphere and
    // thickness from what is in it.
    fn flatten(built: &Built, landmarks: &[Filed], out: &mut Vec<Cell>) -> u32 {
        let at = out.len();
        out.push(Cell { tile: None, centre: [0.0; 3], radius: 0.0, thickness: 0.0, cells: Vec::new(), landmarks: built.landmarks.clone(), page: None, page_failed: false });
        let cells: Vec<u32> = built.cells.iter().map(|c| flatten(c, landmarks, out)).collect();
        let members: Vec<(DVec3, f64, f64)> = built
            .landmarks
            .iter()
            .map(|&n| {
                let e = &landmarks[n as usize];
                (e.centre, e.radius, e.thickness)
            })
            .chain(cells.iter().map(|&c| {
                let c = &out[c as usize];
                (DVec3::from_array(c.centre), c.radius, c.thickness)
            }))
            .collect();
        let (centre, radius) = scene::Volume::union_sphere(members.iter().map(|m| (m.0, m.1)));
        let (centre, radius) = rounded_sphere(centre, radius);
        out[at] = Cell {
            tile: built.tile.map(|t| [t.level as u32, t.x, t.y]),
            centre,
            radius,
            thickness: up(members.iter().map(|m| m.2).fold(0.0, f64::max)),
            cells,
            landmarks: built.landmarks.clone(),
            page: None,
            page_failed: false,
        };
        at as u32
    }
    let mut out = Vec::new();
    flatten(&root, landmarks, &mut out);
    out
}

/// A node of the tree of landmarks, for the scene's traversal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    Cell(u32),
    Landmark(u32),
}

/// The tree of landmarks as the scene's traversal walks it, with where
/// each level of each landmark is: `status(landmark, level)`. A cell is
/// always looked into while it is in view and something in it can still
/// be seen; a landmark is drawn at the level its distance asks for, or
/// the nearest there is.
pub struct Tree<'a, S> {
    pub index: &'a Index,
    pub status: S,
    /// Which landmarks are looked at, where not all of them are.
    pub only: Option<&'a dyn Fn(usize) -> bool>,
}

impl<S: Fn(usize, usize) -> scene::Status> scene::Tree for Tree<'_, S> {
    type Id = Item;
    /// A landmark and its level.
    type Draw = (usize, usize);

    fn roots(&self, out: &mut Vec<Item>) {
        if !self.index.cells.is_empty() {
            out.push(Item::Cell(0));
        }
    }

    fn node(&self, item: Item) -> scene::Node {
        match item {
            Item::Cell(n) => {
                let cell = &self.index.cells[n as usize];
                scene::Node {
                    volume: Some(scene::Volume::sphere(DVec3::from_array(cell.centre), cell.radius)),
                    error: f64::INFINITY,
                    thickness: cell.thickness,
                    refine: scene::Refine::Add,
                    // A page still to come is the cell's one level of
                    // content: asked for, and waited for, as a mesh is.
                    levels: cell.page.is_some() as usize,
                }
            }
            Item::Landmark(n) => {
                let entry = &self.index.landmarks[n as usize];
                let obb = scene::Obb { centre: entry.centre(), half: entry.half.map(DVec3::from_array) };
                scene::Node {
                    volume: Some(scene::Volume::obb(obb, entry.radius)),
                    error: 0.0,
                    thickness: culled_thickness(entry.thickness, entry.radius),
                    refine: scene::Refine::Add,
                    levels: entry.levels.len(),
                }
            }
        }
    }

    fn children(&self, item: Item, out: &mut Vec<Item>) {
        if let Item::Cell(n) = item {
            let cell = &self.index.cells[n as usize];
            out.extend(cell.landmarks.iter().filter(|&&n| self.only.is_none_or(|only| only(n as usize))).map(|&n| Item::Landmark(n)));
            out.extend(cell.cells.iter().map(|&n| Item::Cell(n)));
        }
    }

    fn status(&self, item: Item, level: usize) -> scene::Status {
        match item {
            Item::Cell(n) => {
                let cell = &self.index.cells[n as usize];
                match (&cell.page, cell.page_failed) {
                    (None, _) => scene::Status::Ready,
                    (Some(_), false) => scene::Status::Missing,
                    (Some(_), true) => scene::Status::Failed,
                }
            }
            Item::Landmark(n) => (self.status)(n as usize, level),
        }
    }

    fn tolerance(&self, item: Item, level: usize) -> f64 {
        match item {
            Item::Cell(_) => f64::INFINITY,
            Item::Landmark(n) => self.index.landmarks[n as usize].levels[level].tolerance,
        }
    }

    fn draw(&self, item: Item, level: usize, _parts: u64) -> Option<(usize, usize)> {
        match item {
            Item::Cell(_) => None,
            Item::Landmark(n) => Some((n as usize, level)),
        }
    }
}

/// Things filed in the loose quadtree, and their cells, as the scene's
/// traversal walks them: each thing a node of its own, drawn whole and
/// always ready, which the traversal returns by its number in `filed`.
pub struct Filing<'a> {
    pub cells: &'a [Cell],
    pub filed: &'a [Filed],
}

impl scene::Tree for Filing<'_> {
    type Id = Item;
    type Draw = usize;

    fn roots(&self, out: &mut Vec<Item>) {
        if !self.cells.is_empty() {
            out.push(Item::Cell(0));
        }
    }

    fn node(&self, item: Item) -> scene::Node {
        let (centre, radius, thickness, levels, error) = match item {
            Item::Cell(n) => {
                let c = &self.cells[n as usize];
                (DVec3::from_array(c.centre), c.radius, c.thickness, 0, f64::INFINITY)
            }
            Item::Landmark(n) => {
                let f = &self.filed[n as usize];
                (f.centre, f.radius, f.thickness, 1, 0.0)
            }
        };
        scene::Node { volume: Some(scene::Volume::sphere(centre, radius)), error, thickness, refine: scene::Refine::Add, levels }
    }

    fn children(&self, item: Item, out: &mut Vec<Item>) {
        if let Item::Cell(n) = item {
            let cell = &self.cells[n as usize];
            out.extend(cell.landmarks.iter().map(|&n| Item::Landmark(n)));
            out.extend(cell.cells.iter().map(|&n| Item::Cell(n)));
        }
    }

    fn status(&self, _item: Item, _level: usize) -> scene::Status {
        scene::Status::Ready
    }

    fn tolerance(&self, _item: Item, _level: usize) -> f64 {
        0.0
    }

    fn draw(&self, item: Item, _level: usize, _parts: u64) -> Option<usize> {
        match item {
            Item::Cell(_) => None,
            Item::Landmark(n) => Some(n as usize),
        }
    }
}

/// `x` m to the nearest millimetre.
fn mm(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// `x` m up to the next millimetre.
fn up(x: f64) -> f64 {
    (x * 1000.0).ceil() / 1000.0
}

/// A sphere with its middle to the millimetre, grown to hold the sphere.
fn rounded_sphere(centre: DVec3, radius: f64) -> ([f64; 3], f64) {
    let rounded = centre.to_array().map(mm);
    (rounded, up(radius + (DVec3::from_array(rounded) - centre).length()))
}

/// A list of landmarks as its file has it, the whole list's or a page's:
/// as `Index` or `Page`, but the landmarks of each grid (`Grid`) are
/// written as its rows, those of each shape as its copies (`Copied`), and
/// the others in `landmarks`.
#[derive(Serialize, Deserialize)]
struct Listed {
    format: u32,
    landmarks: Vec<Entry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    grids: Vec<Grid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    shapes: Vec<Copied>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    shadow_levels: std::collections::BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    shadow_max_texel: std::collections::BTreeMap<String, f64>,
    #[serde(default)]
    cells: Vec<Cell>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lights: Vec<Lights>,
}

/// Landmarks made alike, such as the tiles of a generator's trees: each
/// named `<name> <key>`, each level `i` served at `<path>/<key>.<i>.lmk`,
/// with the same notices, tolerances and shadow level. A row has what
/// differs: the landmark's number in the list, its key, its box, radius,
/// thickness and tile, and each level's size, size inflated, digest and
/// triangles. Without a grid, each such landmark repeats the rest.
#[derive(Serialize, Deserialize)]
struct Grid {
    name: String,
    path: String,
    attribution: Vec<String>,
    tolerances: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shadow_level: Option<usize>,
    rows: Vec<Row>,
}

#[derive(Serialize, Deserialize)]
struct Row(u32, String, [f64; 3], [[f64; 3]; 3], f64, f64, [u32; 3], Vec<(u64, u64, String, u64)>);

/// What a grid's landmarks share, if `entry` can be one of its rows:
/// its name, path, notices, tolerances and shadow level, and its key.
type Alike = (String, String, Vec<String>, Vec<u64>, Option<usize>);

fn alike(entry: &Entry, shadow_levels: &std::collections::BTreeMap<String, usize>, shadow_max_texel: &std::collections::BTreeMap<String, f64>) -> Option<(Alike, String)> {
    let finest = &entry.levels.first()?.path;
    let (path, file) = finest.rsplit_once('/')?;
    let key = file.strip_suffix(".0.lmk")?;
    let name = entry.name.strip_suffix(key)?.strip_suffix(' ')?;
    let made = entry.levels.iter().enumerate().all(|(i, level)| level.pavement.is_none() && level.path == format!("{path}/{key}.{i}.lmk"));
    (made && entry.lights.is_none() && entry.copies.is_none() && !shadow_max_texel.contains_key(finest)).then(|| {
        let tolerances = entry.levels.iter().map(|l| l.tolerance.to_bits()).collect();
        ((name.to_string(), path.to_string(), entry.attribution.clone(), tolerances, shadow_levels.get(finest).copied()), key.to_string())
    })
}

/// Landmarks that are copies of one shape (`Copies`), such as the parked
/// aircraft of one type. `levels` are the shape's, each with the triangles of
/// one copy. A row has the landmark's number in the list, its name, its box,
/// radius and tile, and its copies.
#[derive(Serialize, Deserialize)]
struct Copied {
    attribution: Vec<String>,
    thickness: f64,
    levels: Vec<Level>,
    rows: Vec<CopiedRow>,
}

#[derive(Serialize, Deserialize)]
struct CopiedRow(u32, String, [f64; 3], [[f64; 3]; 3], f64, [u32; 3], Copies);

/// The shape that `entry` is copies of, without rows, if it can be a row of it.
fn copied(entry: &Entry) -> Option<Copied> {
    let count = entry.copies.as_ref()?.at.len() as u64;
    let levels = entry.levels.iter().map(|level| (level.triangles % count.max(1) == 0 && count > 0).then(|| Level { triangles: level.triangles / count, ..level.clone() })).collect::<Option<Vec<Level>>>()?;
    entry.lights.is_none().then(|| Copied { attribution: entry.attribution.clone(), thickness: entry.thickness, levels, rows: Vec::new() })
}

/// The fewest landmarks alike that are written as a grid.
const GRID: usize = 2;

impl Listed {
    fn of(format: u32, landmarks: Vec<Entry>, mut shadow_levels: std::collections::BTreeMap<String, usize>, shadow_max_texel: std::collections::BTreeMap<String, f64>, cells: Vec<Cell>, lights: Vec<Lights>) -> Listed {
        let mut grids: std::collections::BTreeMap<Alike, Vec<(u32, String)>> = Default::default();
        for (n, entry) in landmarks.iter().enumerate() {
            if let Some((alike, key)) = alike(entry, &shadow_levels, &shadow_max_texel) {
                grids.entry(alike).or_default().push((n as u32, key));
            }
        }
        grids.retain(|_, rows| rows.len() >= GRID);
        let mut gridded = vec![false; landmarks.len()];
        let grids: Vec<Grid> = grids.into_iter().map(|((name, path, attribution, tolerances, shadow_level), rows)| Grid {
            name,
            path,
            attribution,
            tolerances: tolerances.into_iter().map(f64::from_bits).collect(),
            shadow_level,
            rows: rows.into_iter().map(|(n, key)| {
                gridded[n as usize] = true;
                let e = &landmarks[n as usize];
                shadow_levels.remove(&e.levels[0].path);
                Row(n, key, e.centre, e.half, e.radius, e.thickness, e.tile, e.levels.iter().map(|l| (l.bytes, l.inflated, l.digest.clone(), l.triangles)).collect())
            }).collect(),
        }).collect();
        let mut shapes: Vec<Copied> = Vec::new();
        for (n, e) in landmarks.iter().enumerate() {
            let Some(shape) = copied(e) else { continue };
            gridded[n] = true;
            let same = |s: &&mut Copied| s.levels == shape.levels && s.thickness == shape.thickness && s.attribution == shape.attribution;
            let row = CopiedRow(n as u32, e.name.clone(), e.centre, e.half, e.radius, e.tile, e.copies.clone().expect("copies"));
            match shapes.iter_mut().find(same) {
                Some(shape) => shape.rows.push(row),
                None => shapes.push(Copied { rows: vec![row], ..shape }),
            }
        }
        let landmarks = landmarks.into_iter().zip(gridded).filter(|(_, g)| !g).map(|(e, _)| e).collect();
        Listed { format, landmarks, grids, shapes, shadow_levels, shadow_max_texel, cells, lights }
    }

    /// The landmarks in the order of the list, and the shadow levels with
    /// the grids' own.
    fn landmarks(self) -> Result<(Vec<Entry>, std::collections::BTreeMap<String, usize>, Listed), String> {
        let mut listed = self;
        let count = listed.landmarks.len() + listed.grids.iter().map(|g| g.rows.len()).sum::<usize>() + listed.shapes.iter().map(|s| s.rows.len()).sum::<usize>();
        let mut placed: Vec<Option<Entry>> = vec![None; count];
        let mut shadow_levels = std::mem::take(&mut listed.shadow_levels);
        for grid in std::mem::take(&mut listed.grids) {
            for Row(n, key, centre, half, radius, thickness, tile, levels) in grid.rows {
                if levels.len() != grid.tolerances.len() {
                    return Err(format!("{} {key}: {} levels, not {}", grid.name, levels.len(), grid.tolerances.len()));
                }
                let levels: Vec<Level> = levels.into_iter().zip(&grid.tolerances).enumerate().map(|(i, ((bytes, inflated, digest, triangles), &tolerance))| Level {
                    tolerance, path: format!("{}/{key}.{i}.lmk", grid.path), bytes, inflated, digest, triangles, pavement: None,
                }).collect();
                if let Some(level) = grid.shadow_level {
                    shadow_levels.insert(levels[0].path.clone(), level);
                }
                let at = placed.get_mut(n as usize).ok_or_else(|| format!("{} {key}: number {n} of {count}", grid.name))?;
                if at.is_some() {
                    return Err(format!("two landmarks numbered {n}"));
                }
                *at = Some(Entry { name: format!("{} {key}", grid.name), attribution: grid.attribution.clone(), centre, half, radius, thickness, tile, levels, lights: None, copies: None });
            }
        }
        for shape in std::mem::take(&mut listed.shapes) {
            for CopiedRow(n, name, centre, half, radius, tile, copies) in shape.rows {
                let at = placed.get_mut(n as usize).ok_or_else(|| format!("{name}: number {n} of {count}"))?;
                if at.is_some() {
                    return Err(format!("two landmarks numbered {n}"));
                }
                let levels = shape.levels.iter().map(|level| Level { triangles: level.triangles * copies.at.len() as u64, ..level.clone() }).collect();
                *at = Some(Entry { name, attribution: shape.attribution.clone(), centre, half, radius, thickness: shape.thickness, tile, levels, lights: None, copies: Some(copies) });
            }
        }
        let mut rest = std::mem::take(&mut listed.landmarks).into_iter();
        let landmarks = placed.into_iter().map(|e| e.or_else(|| rest.next())).collect::<Option<Vec<Entry>>>().ok_or("fewer landmarks than numbered")?;
        Ok((landmarks, shadow_levels, listed))
    }
}

impl From<Index> for Listed {
    fn from(i: Index) -> Listed {
        Listed::of(i.format, i.landmarks, i.shadow_levels, i.shadow_max_texel, i.cells, i.lights)
    }
}

impl TryFrom<Listed> for Index {
    type Error = String;
    fn try_from(listed: Listed) -> Result<Index, String> {
        let (landmarks, shadow_levels, l) = listed.landmarks()?;
        Ok(Index { format: l.format, landmarks, shadow_levels, shadow_max_texel: l.shadow_max_texel, cells: l.cells, lights: l.lights })
    }
}

impl From<Page> for Listed {
    fn from(p: Page) -> Listed {
        Listed::of(p.format, p.landmarks, p.shadow_levels, p.shadow_max_texel, p.cells, Vec::new())
    }
}

impl TryFrom<Listed> for Page {
    type Error = String;
    fn try_from(listed: Listed) -> Result<Page, String> {
        if !listed.lights.is_empty() {
            return Err("a landmark page with lights".into());
        }
        let (landmarks, shadow_levels, l) = listed.landmarks()?;
        Ok(Page { format: l.format, landmarks, cells: l.cells, shadow_levels, shadow_max_texel: l.shadow_max_texel })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> Entry {
        let centre = geodesy::to_ecef(Geodetic::from_degrees(37.5, -122.1, 0.0));
        let local = geodesy::local(centre);
        let axis = |ned: DVec3| (local.frame * ned).to_array();
        Entry {
            name: "A bridge".into(),
            attribution: Vec::new(),
            centre: centre.to_array(),
            half: [axis(DVec3::new(0.0, 1300.0, 0.0)), axis(DVec3::new(15.0, 0.0, 0.0)), axis(DVec3::new(0.0, 0.0, 30.0))],
            radius: 1301.0,
            thickness: 26.0,
            tile: [0, 0, 0],
            lights: None,
            copies: None,
            levels: [0.1, 0.4, 1.6, 6.4, 25.6]
                .iter()
                .map(|&tolerance| Level { tolerance, path: String::new(), bytes: 0, inflated: 0, digest: String::new(), triangles: 0, pavement: None })
                .collect(),
        }
    }

    /// Tiles of trees made alike are written as the rows of one grid, and
    /// read back as they were, in their places among the other
    /// landmarks, with their shadow level; the box is kept to the
    /// millimetre, and the sphere still holds it.
    #[test]
    fn landmarks_alike_are_written_as_a_grid_and_read_back_whole() {
        let tile = |key: &str, i: f64| {
            let mut e = entry();
            e.name = format!("Bay Area trees {key}");
            e.attribution = vec!["OpenStreetMap".into()];
            e.centre[0] += i * 870.123_456_789;
            e.radius = 600.0 + i / 7.0;
            for (n, level) in e.levels.iter_mut().enumerate() {
                level.path = format!("assets/landmarks/regional_trees/{key}.{n}.lmk");
                level.digest = format!("{n}{key}");
                level.bytes = 100 + n as u64;
            }
            e.rounded()
        };
        let original = entry();
        let mut index = Index::new(vec![tile("1_2_0_0", 0.0), entry(), tile("1_3_0_0", 1.0), tile("1_4_0_0", 2.0)], Vec::new());
        index.shadow_levels.insert("assets/landmarks/regional_trees/1_3_0_0.0.lmk".into(), 2);
        index.shadow_levels.insert("assets/landmarks/regional_trees/1_4_0_0.0.lmk".into(), 2);
        let json = serde_json::to_string(&index).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["landmarks"].as_array().unwrap().len(), 2, "the bridge and the tree alone at its shadow level: {json}");
        assert_eq!(value["grids"][0]["rows"].as_array().unwrap().len(), 2);
        assert!(value.get("shadow_levels").is_none());
        assert_eq!(Index::from_json(&json).unwrap(), index);
        let bridge = &index.landmarks[1];
        let moved = (bridge.centre() - original.centre()).length();
        assert!(moved <= 0.001 && bridge.radius >= original.radius + moved);
    }

    /// Landmarks that are copies of one shape are written as the rows of it,
    /// each with its own paint and count of copies, and read back as they
    /// were, in their places.
    #[test]
    fn copies_of_a_shape_are_written_once_with_a_row_each_and_read_back_whole() {
        let parked = |name: &str, shape: &str, count: usize, paint: Vec<[u8; 2]>| {
            let mut e = entry();
            e.name = name.into();
            for (n, level) in e.levels.iter_mut().enumerate() {
                level.path = format!("assets/landmarks/parked/{shape}/{n}.lmk");
                level.triangles = (100 - n * count.min(1)) as u64 * count as u64;
            }
            e.copies = Some(Copies { origin: e.centre, at: vec![[1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]; count], paint });
            e.rounded()
        };
        let index = Index::new(vec![parked("a", "c172sp", 1, vec![]), entry(), parked("b", "pa28", 2, vec![]), parked("c", "c172sp", 3, vec![[137, 138]])], Vec::new());
        let json = serde_json::to_string(&index).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["landmarks"].as_array().unwrap().len(), 1, "{json}");
        let rows: Vec<usize> = value["shapes"].as_array().unwrap().iter().map(|s| s["rows"].as_array().unwrap().len()).collect();
        assert_eq!(rows, [2, 1]);
        assert_eq!(Index::from_json(&json).unwrap(), index);
    }

    /// Landmarks spread over the Bay Area, filed at levels either side of
    /// `PAGE_LEVEL`, one with lights, one an aggregate caster.
    fn bay_list() -> Index {
        let mut landmarks = Vec::new();
        for (i, (lat, lon, radius)) in [(37.46, -122.12, 20.0), (37.47, -122.13, 5.0), (37.8, -122.4, 400.0), (37.81, -122.41, 3.0), (37.5, -122.2, 9000.0), (38.0, -122.0, 1.0)].into_iter().enumerate() {
            let centre = geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0));
            let tile = owner(centre, radius);
            let mut e = entry();
            e.name = format!("landmark {i}");
            e.centre = centre.to_array();
            e.radius = radius;
            e.tile = [tile.level as u32, tile.x, tile.y];
            for level in &mut e.levels {
                level.path = format!("assets/landmarks/{i}.{}.lmk", level.tolerance);
            }
            landmarks.push(e);
        }
        landmarks[2].lights = Some(Lights { path: "assets/landmarks/2.lights.json".into(), bytes: 1, digest: "00".into(), count: 1, centre: landmarks[2].centre, radius: 10.0, landmark: None });
        let mut index = Index::new(landmarks, Vec::new());
        index.shadow_levels.insert("assets/landmarks/3.0.1.lmk".into(), 2);
        index
    }

    /// Each landmark by name, with the tiles of the cells it is under.
    fn filed(index: &Index) -> std::collections::BTreeMap<String, Vec<Option<[u32; 3]>>> {
        fn walk(index: &Index, n: usize, path: &mut Vec<Option<[u32; 3]>>, out: &mut std::collections::BTreeMap<String, Vec<Option<[u32; 3]>>>) {
            let cell = &index.cells[n];
            path.push(cell.tile);
            for &l in &cell.landmarks {
                out.insert(index.landmarks[l as usize].name.clone(), path.clone());
            }
            for &c in &cell.cells {
                walk(index, c as usize, path, out);
            }
            path.pop();
        }
        let mut out = Default::default();
        walk(index, 0, &mut Vec::new(), &mut out);
        out
    }

    #[test]
    fn a_paged_list_merged_is_the_list() {
        let whole = bay_list();
        let (mut root, pages) = whole.paged("assets/landmarks/pages");
        let root_json = serde_json::to_string(&root).unwrap();
        root = Index::from_root_json(&root_json).unwrap();
        assert!(root.landmarks.is_empty());
        // The landmark's lights are the root's, named by its landmark.
        assert_eq!(root.lights.len(), 1);
        assert_eq!(root.lights[0].landmark.as_deref(), Some("assets/landmarks/2.0.1.lmk"));
        // Pages at or below the level, none above it but for landmarks of
        // their own.
        assert!(pages.len() >= 2, "{} pages", pages.len());
        let served: std::collections::BTreeMap<String, String> = pages.into_iter().collect();
        // Merged in any order, each as the traversal would ask for it.
        while let Some(n) = root.cells.iter().position(|c| c.page.is_some()) {
            let page = root.cells[n].page.clone().unwrap();
            let json = &served[&page.path];
            assert_eq!(page.digest, digest(json.as_bytes()));
            assert_eq!(page.bytes, json.len() as u64);
            root.merge(n, Page::from_json(json).unwrap(), |_| true);
        }
        assert_eq!(filed(&root), filed(&whole));
        assert_eq!(root.shadow_levels, whole.shadow_levels);
        for (n, e) in root.landmarks.iter().enumerate() {
            let w = whole.landmarks.iter().find(|w| w.name == e.name).unwrap();
            assert_eq!(Entry { lights: w.lights.clone(), ..e.clone() }, *w, "landmark {n}");
        }
        // And the traversal, which walks it as the page does, finds the
        // same cells from one place as from the list whole.
        let spheres = |index: &Index| -> Vec<(i64, i64)> {
            let mut v: Vec<_> = index.cells.iter().map(|c| ((c.radius * 1000.0) as i64, (c.thickness * 1000.0) as i64)).collect();
            v.sort();
            v
        };
        assert_eq!(spheres(&root), spheres(&whole));
    }

    #[test]
    fn landmarks_left_out_of_a_page_are_left_out() {
        let whole = bay_list();
        let (mut root, pages) = whole.paged("p");
        let served: std::collections::BTreeMap<String, String> = pages.into_iter().collect();
        while let Some(n) = root.cells.iter().position(|c| c.page.is_some()) {
            let page = root.cells[n].page.clone().unwrap();
            root.merge(n, Page::from_json(&served[&page.path]).unwrap(), |e| e.name != "landmark 1");
        }
        let mut names: Vec<String> = filed(&root).into_keys().collect();
        names.sort();
        assert_eq!(names, ["landmark 0", "landmark 2", "landmark 3", "landmark 4", "landmark 5"]);
        assert_eq!(root.landmarks.len(), 5);
    }

    #[test]
    fn a_page_still_to_come_is_wanted_and_holds_the_picture_back() {
        let (root, _) = bay_list().paged("p");
        let tree = Tree { index: &root, status: |_: usize, _: usize| scene::Status::Ready, only: None };
        let paged = root.cells.iter().position(|c| c.page.is_some()).unwrap() as u32;
        use scene::Tree as _;
        assert_eq!(tree.node(Item::Cell(paged)).levels, 1);
        assert_eq!(tree.status(Item::Cell(paged), 0), scene::Status::Missing);
        let mut failed = root.clone();
        failed.cells[paged as usize].page_failed = true;
        let tree = Tree { index: &failed, status: |_: usize, _: usize| scene::Status::Ready, only: None };
        assert_eq!(tree.status(Item::Cell(paged), 0), scene::Status::Failed);
    }

    #[test]
    fn aggregate_casters_are_optional_and_must_name_an_existing_level() {
        let mut index = Index::new(vec![entry()], vec![]);
        let original = serde_json::to_string(&index).unwrap();
        assert!(!original.contains("shadow_levels"));
        assert!(Index::from_json(&original).unwrap().shadow_levels.is_empty());
        index.shadow_levels.insert(String::new(), 1);
        let json = serde_json::to_string(&index).unwrap();
        assert_eq!(Index::from_json(&json).unwrap().shadow_levels[""], 1);
        index.shadow_levels.insert(String::new(), 99);
        assert!(Index::from_json(&serde_json::to_string(&index).unwrap()).is_err());
        index.shadow_levels.clear();
        index.shadow_max_texel.insert(String::new(), 4.876);
        assert!(Index::from_json(&serde_json::to_string(&index).unwrap()).is_ok());
        index.shadow_max_texel.insert(String::new(), -1.);
        assert!(Index::from_json(&serde_json::to_string(&index).unwrap()).is_err());
        index.shadow_max_texel.clear();
        index.shadow_levels.insert("unknown.lmk".into(), 1);
        assert!(Index::from_json(&serde_json::to_string(&index).unwrap()).is_err());
    }

    #[test]
    fn the_level_follows_the_distance() {
        let entry = entry();
        // 720 pixels of 55 degrees: a metre a kilometre away is 0.69 pixels.
        let per_metre = |distance: f64| 720.0 / (2.0 * (55f64.to_radians() / 2.0).tan()) / distance;
        assert_eq!(entry.level(per_metre(20.0)), 0);
        assert_eq!(entry.level(per_metre(200.0)), 0);
        assert_eq!(entry.level(per_metre(300.0)), 1);
        assert_eq!(entry.level(per_metre(1500.0)), 2);
        assert_eq!(entry.level(per_metre(5000.0)), 3);
        assert_eq!(entry.level(per_metre(20_000.0)), 4);
        assert_eq!(entry.level(per_metre(2_000_000.0)), 4);
        // A deck 26 m wide is a sixteenth of a pixel 288 km away.
        assert!(entry.visible(per_metre(280_000.0)) && !entry.visible(per_metre(290_000.0)));
    }

    #[test]
    fn distance_is_to_the_box_not_its_sphere() {
        let entry = entry();
        let local = geodesy::local(entry.centre());
        let at = |north: f64, east: f64, up: f64| entry.centre() + local.frame * DVec3::new(north, east, -up);
        assert_eq!(entry.distance(at(0.0, 900.0, 10.0)), 0.0);
        assert!((entry.distance(at(515.0, 900.0, 0.0)) - 500.0).abs() < 1e-6);
        assert!((entry.distance(at(0.0, 1600.0, 430.0)) - 500.0).abs() < 1e-6);
    }

    #[test]
    fn a_landmark_is_filed_by_its_size() {
        let centre = geodesy::to_ecef(Geodetic::from_degrees(37.507, -122.117, 0.0));
        // Level 12's tiles are 4.9 km from south to north and 3.9 km
        // across here; level 13's half that.
        assert_eq!(owner(centre, 1330.0).level, 12);
        assert_eq!(owner(centre, 900.0).level, 13);
        assert_eq!(owner(centre, 25.0).level, 18);
        assert_eq!(owner(centre, 1330.0), TileId::containing(12, 37.507, -122.117));
        assert_eq!(digest(b"abc"), "ba7816bf8f01cfea");
    }

    /// Landmarks spread over the Bay Area and the world: at the poles,
    /// on both sides of the antimeridian.
    fn spread() -> Vec<Entry> {
        let places = [(37.5, -122.1, 1301.0), (37.4, -122.0, 20.0), (37.41, -122.01, 400.0), (37.8, -122.4, 60.0), (-16.5, 179.99, 30.0), (-16.5, -179.99, 30.0), (89.99, 0.0, 30.0), (-90.0, 0.0, 300.0), (0.0, 0.0, 5.0)];
        places
            .iter()
            .map(|&(lat, lon, radius)| {
                let mut e = entry();
                let centre = geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0));
                e.centre = centre.to_array();
                e.half = [[radius / 2.0, 0.0, 0.0], [0.0, radius / 2.0, 0.0], [0.0, 0.0, radius / 2.0]];
                e.radius = radius;
                let tile = owner(centre, radius);
                e.tile = [tile.level as u32, tile.x, tile.y];
                e
            })
            .collect()
    }

    #[test]
    fn every_landmark_is_in_one_cell_and_every_cell_holds_what_is_under_it() {
        let landmarks = spread();
        let cells = cells(&landmarks);
        let mut seen = vec![0; landmarks.len()];
        fn walk(cells: &[Cell], landmarks: &[Entry], n: u32, seen: &mut [u32]) -> Vec<(DVec3, f64, f64)> {
            let cell = &cells[n as usize];
            let mut under: Vec<(DVec3, f64, f64)> = cell.landmarks.iter().map(|&l| {
                seen[l as usize] += 1;
                let e = &landmarks[l as usize];
                (e.centre(), e.radius, culled_thickness(e.thickness, e.radius))
            }).collect();
            for &c in &cell.cells {
                assert!(c > n, "a cell after those over it");
                under.extend(walk(cells, landmarks, c, seen));
            }
            let centre = DVec3::from_array(cell.centre);
            for (c, r, t) in &under {
                assert!(centre.distance(*c) + r <= cell.radius, "cell {n} leaves a landmark out");
                assert!(*t <= cell.thickness);
            }
            // Nothing is a chain of empty cells.
            assert!(!(cell.landmarks.is_empty() && cell.cells.len() == 1));
            under
        }
        walk(&cells, &landmarks, 0, &mut seen);
        assert_eq!(seen, vec![1; landmarks.len()]);
        assert!(super::cells(&[]).is_empty());
    }

    #[test]
    fn a_region_with_no_landmark_near_is_passed_over_at_once() {
        use std::cell::Cell as Counter;
        // A thousand landmarks around the bay, none anywhere else.
        let landmarks: Vec<Entry> = (0..1000)
            .map(|n| {
                let mut e = entry();
                let (lat, lon) = (37.3 + (n / 40) as f64 * 0.02, -122.5 + (n % 40) as f64 * 0.02);
                let centre = geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0));
                e.centre = centre.to_array();
                e.half = [[10.0, 0.0, 0.0], [0.0, 10.0, 0.0], [0.0, 0.0, 10.0]];
                e.radius = 17.4;
                e.thickness = 20.0;
                let tile = owner(centre, e.radius);
                e.tile = [tile.level as u32, tile.x, tile.y];
                e
            })
            .collect();
        let index = Index::new(landmarks, Vec::new());
        let looked = Counter::new(0);
        struct Counting<'a, S>(Tree<'a, S>, &'a Counter<usize>);
        impl<S: Fn(usize, usize) -> scene::Status> scene::Tree for Counting<'_, S> {
            type Id = Item;
            type Draw = (usize, usize);
            fn roots(&self, out: &mut Vec<Item>) { self.0.roots(out) }
            fn node(&self, item: Item) -> scene::Node { self.1.set(self.1.get() + 1); self.0.node(item) }
            fn children(&self, item: Item, out: &mut Vec<Item>) { self.0.children(item, out) }
            fn status(&self, item: Item, level: usize) -> scene::Status { self.0.status(item, level) }
            fn tolerance(&self, item: Item, level: usize) -> f64 { self.0.tolerance(item, level) }
            fn draw(&self, item: Item, level: usize, parts: u64) -> Option<(usize, usize)> { self.0.draw(item, level, parts) }
        }
        let tree = Counting(Tree { index: &index, status: |_, _| scene::Status::Ready, only: None }, &looked);
        // Over the Alps, looking down.
        let at = geodesy::to_ecef(Geodetic::from_degrees(46.5, 8.0, 3000.0));
        let rotation = glam::DQuat::from_rotation_arc(DVec3::NEG_Z, -at.normalize());
        let eye = scene::Eye { position: at, rotation, fov_y: 1.0, aspect: 1.5, pixels: 720.0 };
        let chosen = scene::traverse(&tree, &eye.view(), FLAT_ENOUGH, scene::Limits::default());
        assert!(chosen.draws.is_empty());
        assert_eq!(looked.get(), 1);
        // Over the bay, looking down from 20 km: a few hundred, looked
        // for among not many more.
        let at = geodesy::to_ecef(Geodetic::from_degrees(37.7, -122.1, 20_000.0));
        let rotation = glam::DQuat::from_rotation_arc(DVec3::NEG_Z, -at.normalize());
        let eye = scene::Eye { position: at, rotation, fov_y: 1.0, aspect: 1.5, pixels: 720.0 };
        looked.set(0);
        let chosen = scene::traverse(&tree, &eye.view(), FLAT_ENOUGH, scene::Limits::default());
        // Those 35 m across and farther than about 30 km under the slant
        // of the view are under a pixel (`SPECK`) and passed over.
        assert!(chosen.draws.len() > 50 && chosen.draws.len() < 500, "{}", chosen.draws.len());
        assert!(looked.get() < 4 * chosen.draws.len() + 100, "{} looked at for {}", looked.get(), chosen.draws.len());
    }

    #[test]
    fn a_landmark_under_a_pixel_is_passed_over() {
        // A tower 300 m tall and 30 m thick on Sutro's hill, seen from
        // the level at Lake Tahoe's height, 250 km east, and from 20 km.
        let mut e = entry();
        let centre = geodesy::to_ecef(Geodetic::from_degrees(37.755, -122.453, 400.0));
        e.centre = centre.to_array();
        e.half = [[15.0, 0.0, 0.0], [0.0, 15.0, 0.0], [0.0, 0.0, 150.0]];
        e.radius = 151.5;
        e.thickness = 30.0;
        let tile = owner(centre, e.radius);
        e.tile = [tile.level as u32, tile.x, tile.y];
        let index = Index::new(vec![e], Vec::new());
        let tree = Tree { index: &index, status: |_, _| scene::Status::Ready, only: None };
        let seen_from = |lon: f64, height: f64| {
            let at = geodesy::to_ecef(Geodetic::from_degrees(37.755, lon, height));
            let rotation = glam::DQuat::from_rotation_arc(DVec3::NEG_Z, (centre - at).normalize());
            let eye = scene::Eye { position: at, rotation, fov_y: 1.0, aspect: 1.5, pixels: 720.0 };
            scene::traverse(&tree, &eye.view(), FLAT_ENOUGH, scene::Limits::default()).draws.len()
        };
        // 300 m at 250 km is 0.6 of a pixel here, though 30 m is more
        // than GONE of one.
        assert_eq!(seen_from(-119.6, 8000.0), 0);
        assert_eq!(seen_from(-122.226, 2000.0), 1);
    }

    #[test]
    fn a_region_s_lights_are_cut_into_tiles_without_losing_one() {
        let light = |lat: f64, lon: f64| lights::Light {
            what: format!("{lat} {lon}"),
            at: geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0)).to_array(),
            ground: true,
            mount: 2.0,
            facing: 0.0,
            fixture: lights::Fixture::Beacon,
            phase: 0.0,
        };
        // Across a tile's edge, the antimeridian and about a pole.
        let all = vec![light(37.4, -122.1), light(37.6, -122.1), light(37.4, -121.9), light(-16.0, 179.99), light(-16.0, -179.99), light(89.99, 10.0)];
        let set = lights::Set { format: lights::FORMAT, name: "test".into(), attribution: Vec::new(), sources: Vec::new(), lights: all.clone() };
        let cut = cut(&set);
        let mut back: Vec<lights::Light> = cut.iter().flat_map(|(_, s)| s.lights.clone()).collect();
        back.sort_by(|a, b| a.what.cmp(&b.what));
        let mut all = all;
        all.sort_by(|a, b| a.what.cmp(&b.what));
        assert_eq!(back, all);
        for (tile, part) in &cut {
            let (centre, radius) = bounds(&part.lights);
            for l in &part.lights {
                let g = geodesy::from_ecef(DVec3::from_array(l.at));
                assert_eq!(*tile, TileId::containing(LIGHT_LEVEL, g.lat.to_degrees(), g.lon.to_degrees()));
                assert!(centre.distance(DVec3::from_array(l.at)) + RELIEF <= radius + 1e-6);
            }
        }
    }
}
