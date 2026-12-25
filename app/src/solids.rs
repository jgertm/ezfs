//! What the aircraft flown can strike and a camera can run into
//! (`solids::World`): asks for the files along its path and where the ground
//! observer stands, and has them read, off the frame thread where there is
//! another. Nothing waits for it: a start loads none of these files, nor does
//! a page that only shows a picture.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use glam::DVec3;
use landmark::index::Index;
use sim::{Aircraft, State};
use sim::solid::Solid;
use solids::{Course, File, Read, Source, World};

use crate::{assets, bridges, buildings, landmarks};

/// How long a flight goes on before its solids are looked for again, s.
const AGAIN: f64 = 0.2;

/// How long a flight flies before it asks for solids while its first
/// picture is not complete, s: the picture's files come first.
const HEAD_START: f64 = 3.0;

/// A file smaller than this is read in a millisecond, and so waits for no
/// turn (`turn::heavy`), bytes.
const LIGHT: u64 = 16_000;

pub struct Solids {
    world: World,
    /// How long the flight has flown, and when it asks next, s.
    flown: f64,
    next: f64,
    /// `State::time` when they were last asked about.
    time: f64,
}

pub type Shared = Rc<RefCell<Solids>>;

pub fn open(bridges: &bridges::Shared, buildings: &buildings::Shared) -> Shared {
    let world = World::new(bridges.borrow().root.clone(), buildings.borrow().root.clone());
    Rc::new(RefCell::new(Solids { world, flown: 0.0, next: HEAD_START, time: 0.0 }))
}

impl Solids {
    /// What stands near an aircraft in a state, for `sim::Earth::solids`: not
    /// what it is inside of when that comes, or when its flight starts.
    pub fn stand(&mut self, ac: &Aircraft, state: &State) -> Arc<[Arc<Solid>]> {
        if state.time < self.time {
            self.world.start();
        }
        self.time = state.time;
        self.world.enter(|solid| sim::solid::is_within(ac, solid, state));
        self.world.solids()
    }

    /// What is held, for tests: how many, bytes, and whether a file asked
    /// for has not come.
    pub fn told(&self) -> (usize, usize, bool) {
        (self.world.solids().len(), self.world.bytes(), self.world.waits())
    }

    /// Whether a file asked for has not come.
    pub fn waits(&self) -> bool {
        self.world.waits()
    }

    /// The flight has flown `dt` more seconds: what it needs next, if it is
    /// time to ask, or `now`.
    fn flown(&mut self, dt: f64, now: bool, index: &Index, state: &State, eyes: &[DVec3], lines: &[Course]) -> Option<solids::Wanted> {
        self.flown += dt;
        if self.flown < self.next && !now {
            return None;
        }
        self.next = self.flown + AGAIN;
        Some(self.world.ask(index, &std::iter::once(Course::of(state)).chain(eyes.iter().copied().map(Course::at)).chain(lines.iter().copied()).collect::<Vec<_>>()))
    }
}

/// A frame of a flight flown for `dt` seconds. `eyes`: where the ground
/// observer stands and will (`Observer::stands`); the first picture needs
/// what is round there itself. `lines`: those that somebody looks at the
/// aircraft along. `complete`: whether that picture was. `now`: ask in this frame, as a film does.
#[allow(clippy::too_many_arguments)]
pub fn frame(solids: &Shared, landmarks: &landmarks::Shared, buildings: &buildings::Shared, state: &State, eyes: &[DVec3], lines: &[Course], dt: f64, complete: bool, now: bool) {
    let first = (complete || !eyes.is_empty()) && solids.borrow().next == HEAD_START;
    let Some(wanted) = solids.borrow_mut().flown(dt, now || first, &landmarks.borrow().index, state, eyes, lines) else { return };
    request(solids, landmarks, buildings, wanted);
}

/// How high the highest thing by some places is above the ellipsoid, m, once
/// what stands there is known: None before.
pub fn highest(solids: &Shared, landmarks: &landmarks::Shared, buildings: &buildings::Shared, places: &[Course]) -> Option<Option<f64>> {
    let mut wanted = solids.borrow_mut().world.ask(&landmarks.borrow().index, places);
    wanted.pages.retain(|&n| !landmarks.borrow().index.cells[n as usize].page_failed);
    if wanted.files.is_empty() && wanted.pages.is_empty() && !solids.borrow().waits() {
        return Some(solids.borrow().world.top());
    }
    request(solids, landmarks, buildings, wanted);
    None
}

fn request(solids: &Shared, landmarks: &landmarks::Shared, buildings: &buildings::Shared, wanted: solids::Wanted) {
    landmarks::request_pages(landmarks, &wanted.pages);
    for file in wanted.files {
        let there = match file.source {
            Source::Buildings(id) => buildings.borrow().tile(id),
            _ => None,
        };
        let solids = solids.clone();
        crate::platform::spawn(async move {
            let source = file.source;
            // One that cannot be had holds nothing, and is asked for again
            // only when the flight comes back to it.
            let path = file.path.clone();
            let read = read(file, there).await.unwrap_or_else(|why| {
                // `assets` has said why, but for a file that a page could
                // not fetch.
                if cfg!(target_arch = "wasm32") {
                    crate::platform::unread(&format!("{path}: nothing to strike: {}", crate::said(&why)));
                }
                Read::default()
            });
            solids.borrow_mut().world.put(source, read);
        });
    }
}

async fn read(file: File, there: Option<Arc<building::tile::Tile>>) -> Result<Read, crate::platform::Error> {
    if let Some(tile) = there {
        return assets::aside(move || Read::buildings(tile)).await.map_err(crate::platform::Error::from);
    }
    let address = format!("{}?v={}", file.path, file.digest);
    match file.bytes < LIGHT {
        true => assets::load_light(&address, move |bytes| file.read(&bytes)).await,
        false => assets::load_decoded(&address, move |bytes| file.read(&bytes)).await,
    }
}
