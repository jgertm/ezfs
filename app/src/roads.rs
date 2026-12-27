//! Roads in the browser: which tiles of them are loaded, which each
//! terrain tile is drawn with, and fetching more. `road` says what a
//! tile of roads is; `render/shaders/roads.wgsl` draws it.
//!
//! Roads are cut along the terrain's quadtree and indexed as terrain
//! is (`terrain::Index`, with a root of its own), so a terrain tile's
//! roads are the tile of roads with its address: fetched under a digest
//! when the terrain tile is first drawn, and until it has arrived the
//! nearest tile of roads above it that has, which holds the same roads
//! less the classes too small to see from where that tile serves. The
//! shader fades a class out before the level that first holds it gives
//! way to the one above (`road::rules`), so nothing appears when the
//! finer tile takes over, except where it arrives late.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use render::{RoadStyle, RoadsDraw, TileDraw};
use road::RoadTile;
use terrain::{Fetch, Index, Item, Page, Presence, TileId};
use crate::platform::Error;

use crate::assets;
use crate::terrain_view;

/// The root of the roads' index.
pub const INDEX: &str = "assets/roads/roads.json";

/// How many files may be on their way at once, tiles and pages of the
/// index together: the terrain has twice as many.
const MAX_IN_FLIGHT: usize = 12;

/// The level of the tiles of roads the glow field is made from, wherever
/// the camera is and whatever tiles the view has fetched: the level whose
/// tiles' grids of upward light (`road::grid::upward` at its finest, 64
/// cells a side) are nearest the field's cells (`render::GLOW_FIELD_CELL`,
/// 1 km): 0.70 degrees / 64, 1.2 km north to south. Made from whichever
/// tiles had arrived, the field, and with it the sky's glow and the
/// exposure, depended on what the page had fetched before, for this
/// scene or one set in the page before it.
pub const GLOW_LEVEL: u8 = 9;

/// How many frames a tile may go undrawn before its table is dropped.
const KEEP_FRAMES: u64 = 600;

pub struct Roads {
    index: Index,
    /// Tables that have arrived and are not yet in the renderer.
    arrived: Vec<(TileId, Vec<u32>)>,
    /// Tiles in the renderer, and the frame each was last drawn in.
    held: ids::KeyMap<TileId, u64>,
    in_flight: HashSet<Item>,
    /// Addresses that could not be fetched or read; not asked for again.
    failed: HashSet<String>,
    /// Whose rules the tiles that have arrived were made by, and whose
    /// street lights the renderer has: what lights them.
    jurisdiction: Option<road::Jurisdiction>,
    lit_by: Option<road::Jurisdiction>,
    /// What each tile of `GLOW_LEVEL` that has arrived sends up at
    /// night, kept when its table is dropped: the glow field is made from
    /// it (`glow_of`).
    upward: ids::KeyMap<TileId, Vec<f32>>,
    /// Whether tiles of `GLOW_LEVEL` have arrived since `upward` was
    /// last read.
    pub upward_changed: bool,
    /// The tiles the buildings' tree has roots in: over them the page
    /// draws the buildings, and their light near the camera is their
    /// windows', not the ground's (`road::grid::BUILDINGS_WORD`).
    pub buildings: Vec<TileId>,
}

pub type Shared = Rc<RefCell<Roads>>;

pub async fn open() -> Result<Shared, Error> {
    let json = assets::load_text(INDEX).await?;
    let index = Index::from_json(&json).map_err(|e| Error::from(&format!("{INDEX}: {e}")))?;
    Ok(Rc::new(RefCell::new(Roads {
        index,
        arrived: Vec::new(),
        held: Default::default(),
        in_flight: Default::default(),
        failed: Default::default(),
        jurisdiction: None,
        lit_by: None,
        upward: Default::default(),
        upward_changed: false,
        buildings: Vec::new(),
    })))
}

/// What each style of road is painted with, for the renderer.
pub fn styles() -> Vec<RoadStyle> {
    let flag = |on: bool| if on { 1.0 } else { 0.0 };
    road::rules::STYLES
        .iter()
        .map(|paint| RoadStyle {
            line: [paint.half_width, paint.stripe, paint.cycle, paint.double],
            kind: [flag(paint.centre), flag(paint.edges), flag(paint.lanes), flag(paint.rails)],
        })
        .collect()
}

/// The length of a unit of a tile of roads, m: east at its southern
/// edge, east at its northern edge, and north.
fn metres(id: TileId) -> [f32; 3] {
    let unit = id.size() / road::grid::SIDE as f64;
    let east = |lat: f64| (road::tile::metres_per_degree(lat)[0] * unit) as f32;
    let middle = id.south() + id.size() / 2.0;
    [east(id.south()), east(id.south() + id.size()), (road::tile::metres_per_degree(middle)[1] * unit) as f32]
}

/// How to draw terrain tile `on` with the roads of `roads`, a tile at
/// its level or above.
fn draw(on: TileId, roads: TileId) -> RoadsDraw {
    let down = on.level - roads.level;
    let scale = 1.0 / (1u32 << down) as f32;
    let side = road::grid::SIDE;
    RoadsDraw {
        key: terrain_view::key(roads),
        place: [
            scale,
            scale,
            (on.x - (roads.x << down)) as f32 * side * scale,
            (on.y - (roads.y << down)) as f32 * side * scale,
        ],
        metres: metres(roads),
    }
}

/// The roads to light something laid on the ground of tile `on` with
/// (an airport's pavement, `render::pavement`): the tile of roads the
/// terrain drawn there has, where the terrain is drawn.
pub fn for_tile(draws: &[TileDraw], on: TileId) -> Option<RoadsDraw> {
    draws.iter().find_map(|d| {
        let at = terrain_view::tile(d.key);
        (at.level <= on.level && on.ancestor(at.level) == at).then_some(d.roads).flatten().map(|roads| self::draw(on, terrain_view::tile(roads.key)))
    })
}

/// What a frame's terrain needs of the roads.
#[derive(Default)]
pub struct Selection {
    /// Tiles of roads to fetch, most wanted first.
    pub fetch: Vec<TileId>,
    /// The tiles of roads drawn.
    pub drawn: Vec<TileId>,
    /// Whether every terrain tile is drawn with its own roads.
    pub complete: bool,
}

/// The tile of `GLOW_LEVEL` that holds a place, degrees, and the place's
/// cell of what the tile sends up.
pub fn glow_cell(lat: f64, lon: f64) -> (TileId, usize) {
    let id = TileId::containing(GLOW_LEVEL, lat, lon);
    let side = road::grid::FAR;
    let i = (((lon - id.west()) / id.size() * side as f64) as usize).min(side - 1);
    let j = (((lat - id.south()) / id.size() * side as f64) as usize).min(side - 1);
    (id, j * side + i)
}

impl Roads {
    /// What the land sends up at a place (`glow_cell`), lm/m²: 0 where
    /// there is none, or its tile has not arrived (`glow_needs` says when
    /// all have).
    pub fn glow_of(&self, tile: TileId, cell: usize) -> f32 {
        self.upward.get(&tile).map_or(0.0, |cells| cells[cell])
    }

    /// The tiles of `GLOW_LEVEL` the glow field about a place may reach,
    /// `reach` metres every way, that have not arrived, and whether
    /// none is left to come: the field is complete only with all of
    /// them, so that it is the same whatever was fetched before.
    pub fn glow_needs(&self, lat: f64, lon: f64, reach: f64) -> (Vec<TileId>, bool) {
        let metres = road::tile::metres_per_degree(lat);
        let (dlat, dlon) = (reach / metres[1], reach / metres[0].max(1.0));
        let (sw, ne) = (TileId::containing(GLOW_LEVEL, lat - dlat, lon - dlon), TileId::containing(GLOW_LEVEL, lat + dlat, lon + dlon));
        let mut fetch = Vec::new();
        let mut complete = true;
        for x in sw.x.min(ne.x)..=sw.x.max(ne.x) {
            for y in sw.y.min(ne.y)..=sw.y.max(ne.y) {
                let id = TileId { level: GLOW_LEVEL, x, y };
                if self.upward.contains_key(&id) || matches!(self.index.presence(id), Presence::Absent) {
                    continue;
                }
                if self.index.towards(id).iter().all(|fetch| self.failed.contains(&fetch.address())) {
                    continue;
                }
                complete = false;
                fetch.push(id);
            }
        }
        (fetch, complete)
    }

    /// Whether nothing is on its way.
    pub fn is_idle(&self) -> bool {
        self.in_flight.is_empty() && self.arrived.is_empty()
    }

    /// Gives each terrain tile to draw its roads.
    pub fn select(&self, draws: &mut [TileDraw]) -> Selection {
        let mut out = Selection { complete: true, ..Selection::default() };
        let deepest = self.index.deepest();
        for draw in draws {
            let on = terrain_view::tile(draw.key);
            // The tile of roads with the terrain tile's address, or the
            // finest there is above it.
            let own = if on.level > deepest { on.ancestor(deepest) } else { on };
            match self.index.presence(own) {
                // No roads here at any level: a tile exists if a tile
                // below it does.
                Presence::Absent => continue,
                Presence::Present(_) | Presence::Unknown => {
                    if !self.held.contains_key(&own) {
                        let gone = self.index.towards(own).iter().all(|fetch| self.failed.contains(&fetch.address()));
                        if !gone {
                            out.complete = false;
                            out.fetch.push(own);
                        }
                    }
                }
            }
            let held = (0..=own.level).rev().map(|level| own.ancestor(level)).find(|id| self.held.contains_key(id));
            if let Some(roads) = held {
                draw.roads = Some(self::draw(on, roads));
                out.drawn.push(roads);
            }
        }
        // Coarse tiles first: they serve the most ground.
        out.fetch.sort_by_key(|id| id.level);
        out.fetch.dedup();
        out
    }

    /// Drops every table that was not drawn in `frame`: see `prune` in
    /// lib.rs.
    pub fn prune(&mut self, renderer: &mut render::Renderer, frame: u64) {
        self.held.retain(|&id, last| {
            let keep = *last == frame;
            if !keep {
                renderer.drop_roads(terrain_view::key(id));
            }
            keep
        });
    }

    /// Hands the renderer the tables that have arrived, notes what was
    /// drawn in `frame`, and drops what has not been drawn for a while.
    pub fn settle(&mut self, renderer: &mut render::Renderer, drawn: &[TileId], frame: u64) {
        if let Some(j) = self.jurisdiction.filter(|j| self.lit_by != Some(*j)) {
            renderer.set_road_lighting(&road::lighting::table(j), &light_colours(j));
            self.lit_by = Some(j);
        }
        for (id, mut table) in self.arrived.drain(..) {
            let covered = self.buildings.iter().any(|b| if id.level >= b.level { id.ancestor(b.level) == *b } else { b.ancestor(id.level) == id });
            if covered && table.len() > road::grid::BUILDINGS_WORD {
                table[road::grid::BUILDINGS_WORD] = 1;
            }
            renderer.upload_roads(terrain_view::key(id), &table);
            self.held.insert(id, frame);
        }
        for id in drawn {
            self.held.insert(*id, frame);
        }
        self.held.retain(|&id, last| {
            let keep = frame - *last <= KEEP_FRAMES;
            if !keep {
                renderer.drop_roads(terrain_view::key(id));
            }
            keep
        });
    }
}

fn white(kelvin: f32) -> glam::Vec3 {
    lights::Colour::White { kelvin }.rgb()
}

/// The street lights' white under a jurisdiction's rules.
fn street_white(jurisdiction: road::Jurisdiction) -> glam::Vec3 {
    white(road::lighting::lighting(road::Class::Street, jurisdiction).map_or(3000.0, |l| l.kelvin))
}

/// The mean colour of the land's light that is not its streets'.
fn other_light() -> glam::Vec3 {
    road::lighting::OTHER_LAMPS.iter().map(|&(share, kelvin)| share * white(kelvin)).sum()
}

/// `RoadStyles::light_colours` in roads.wgsl.
fn light_colours(jurisdiction: road::Jurisdiction) -> [[f32; 4]; 6] {
    let [a, b, c, d] = road::lighting::OTHER_LAMPS;
    let lamp = |(_, kelvin): (f32, f32), to: f32| white(kelvin).extend(to).to_array();
    [
        street_white(jurisdiction).extend(0.0).to_array(),
        lamp(a, a.0),
        lamp(b, a.0 + b.0),
        lamp(c, a.0 + b.0 + c.0),
        lamp(d, 1.0),
        other_light().extend(0.0).to_array(),
    ]
}

/// The mean colour of all of a city's light, for the glow over it.
pub fn city_light() -> glam::Vec3 {
    let other = road::lighting::OTHER_TO_STREETS;
    (street_white(road::Jurisdiction::UsCa) + other * other_light()) / (1.0 + other)
}

async fn fetch(roads: &Shared, fetch: &Fetch) -> Result<(), Error> {
    let address = fetch.address();
    let error = |e: &dyn std::fmt::Display| Error::from(&format!("{address}: {e}"));
    match fetch.item {
        Item::Tile(id) => {
            // The table the shader reads was worked out when the tile
            // was written, all but the far field's vehicles, which
            // `cells` adds: off the frame's thread where there is one.
            let (held, words, jurisdiction) = assets::load_decoded(&address, |bytes| {
                let (held, words) = RoadTile::cells(&bytes)?;
                Ok((held, words, RoadTile::jurisdiction(&bytes)?))
            })
            .await?;
            if held != id {
                return Err(error(&"holds another tile"));
            }
            let mut r = roads.borrow_mut();
            r.jurisdiction = Some(jurisdiction);
            if id.level == GLOW_LEVEL {
                r.upward.insert(id, road::grid::upward(&words, 0));
                r.upward_changed = true;
            }
            r.arrived.push((id, words));
        }
        Item::Page(root) => {
            let page = assets::load_light(&address, |bytes| Page::decode(&bytes).map_err(|e| e.to_string())).await?;
            if page.root != root {
                return Err(error(&"holds another page"));
            }
            roads.borrow_mut().index.insert_page(page).map_err(|e| error(&e))?;
        }
    }
    Ok(())
}

/// Starts fetching what it takes to come by the `wanted` tiles of
/// roads, as far as the limit on concurrent fetches allows.
pub fn request(roads: &Shared, wanted: impl IntoIterator<Item = TileId>) {
    start(roads, wanted, false);
}

/// `request`, asking only for what is known to exist: a page further
/// down only once the page above it says there is one. For the glow
/// field's tiles, which reach beyond the blocks the roads were made for,
/// where a page asked for ahead would not be there.
pub fn request_known(roads: &Shared, wanted: impl IntoIterator<Item = TileId>) {
    start(roads, wanted, true);
}

fn start(roads: &Shared, wanted: impl IntoIterator<Item = TileId>, known: bool) {
    let start: Vec<Fetch> = {
        let r = roads.borrow();
        let free = MAX_IN_FLIGHT.saturating_sub(r.in_flight.len());
        let mut seen = HashSet::new();
        wanted
            .into_iter()
            .flat_map(|id| r.index.towards(id))
            .filter(|fetch| fetch.certain || !known)
            .filter(|fetch| seen.insert(fetch.item))
            .filter(|fetch| !r.in_flight.contains(&fetch.item) && !r.failed.contains(&fetch.address()))
            .take(free)
            .collect()
    };
    for wanted in start {
        roads.borrow_mut().in_flight.insert(wanted.item);
        let roads = roads.clone();
        crate::platform::spawn(async move {
            let result = fetch(&roads, &wanted).await;
            let mut r = roads.borrow_mut();
            r.in_flight.remove(&wanted.item);
            // A page asked for ahead of the one above it may not exist,
            // and what could not be fetched is not asked for again.
            if result.is_err() {
                r.failed.insert(wanted.address());
                if !wanted.certain {
                    crate::platform::may_be_absent(&wanted.address());
                }
            }
        });
    }
}
