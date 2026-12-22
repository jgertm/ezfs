//! Which of the page's fetches go on the wire, and when.
//!
//! The site is served over plain HTTP/1.1, on which a browser opens at
//! most six connections to a host and queues every other request in its
//! own order, which the page cannot change once it has asked. Each kind
//! of file asked for tiles of its own as it pleased: buildings, bridges,
//! landmarks and lights with no limit at all. In a climb over a city on
//! a LAN the browser held two dozen terrain tiles behind them for a
//! minute and a half, and the ground stayed coarse. (HTTP/2 would carry
//! every request on one connection, but browsers speak it only over
//! TLS, which a LAN server without a certificate they trust cannot.)
//!
//! So every file goes through this gate, which holds `SLOTS` on the wire
//! and lets the rest wait here, where the page decides, in this order:
//!
//! 1. Files the page starts with (`Kind::Start`), first, then the
//!    pages of the landmarks' list (`Kind::Pages`), small, and each the
//!    way to every mesh under it: behind the meshes in the landmarks'
//!    one slot, 76 pages took 20 s of a start at 10 Mbit/s.
//! 2. Terrain, up to `TERRAIN_SHARE` on the wire.
//! 3. Each other kind that is waiting and has nothing on the wire, the
//!    one let through least lately first: no kind starves.
//! 4. Each kind under its share, in order of `Kind`.
//! 5. Whatever waits, in order of `Kind`.
//!
//! A program that only draws stills has no wire and no flight to spare:
//! it opens the gate (`widen`).
//!
//! A kind's files go in the order it asked for them. What each kind
//! fetched, and how long it waited, is counted for telemetry (`take`).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

/// Files on the wire at once: one fewer than the browser's six, which
/// leaves telemetry's posts a connection of their own.
pub const SLOTS: u32 = 5;
/// How many of them terrain may have while other kinds wait.
pub const TERRAIN_SHARE: u32 = SLOTS - 1;
/// And any other kind.
pub const SHARE: u32 = 1;

/// What a file is, by where it is served; in order of what the page
/// needs first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Start,
    Pages,
    Terrain,
    Roads,
    Landmarks,
    Buildings,
    Bridges,
    Lights,
}

pub const KINDS: [Kind; 8] = [Kind::Start, Kind::Pages, Kind::Terrain, Kind::Roads, Kind::Landmarks, Kind::Buildings, Kind::Bridges, Kind::Lights];

impl Kind {
    /// The kind of a file by its path. A set of lights is a file of its
    /// own beside its landmark or bridge (`lights::request`); a kind's
    /// index, which the page reads as it starts, is a file it starts
    /// with, and so are the landmarks' collision volumes
    /// (`landmarks::SOLIDS`); the terrain index's pages, which come as
    /// the tiles do, are terrain.
    pub fn of(path: &str) -> Kind {
        let path = path.split('?').next().unwrap_or(path);
        let indexes = ["terrain/terrain.json", "land/land.json", "roads/roads.json", "landmarks/index.json", "buildings/buildings.json", "bridges/bridges.json"];
        if indexes.iter().any(|index| path == format!("assets/{index}")) || crate::landmarks::SOLIDS.contains(&path) {
            Kind::Start
        } else if path.starts_with("assets/landmarks/landmarks_pages/") {
            Kind::Pages
        } else if path.ends_with(".lights.json") {
            Kind::Lights
        } else if path.starts_with("assets/terrain/") || path.starts_with("assets/land/") {
            Kind::Terrain
        } else if path.starts_with("assets/roads/") {
            Kind::Roads
        } else if path.starts_with("assets/landmarks/") {
            Kind::Landmarks
        } else if path.starts_with("assets/buildings/") {
            Kind::Buildings
        } else if path.starts_with("assets/bridges/") {
            Kind::Bridges
        } else {
            Kind::Start
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Start => "start",
            Kind::Pages => "pages",
            Kind::Terrain => "terrain",
            Kind::Roads => "roads",
            Kind::Landmarks => "landmarks",
            Kind::Buildings => "buildings",
            Kind::Bridges => "bridges",
            Kind::Lights => "lights",
        }
    }

    fn share(self, limits: Limits) -> u32 {
        match self {
            Kind::Start | Kind::Pages => limits.slots,
            Kind::Terrain => limits.terrain,
            _ => limits.other,
        }
    }
}

/// How many files may be on the wire at once: all told, of terrain, and of
/// any other kind while others wait.
#[derive(Clone, Copy)]
struct Limits {
    slots: u32,
    terrain: u32,
    other: u32,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { slots: SLOTS, terrain: TERRAIN_SHARE, other: SHARE }
    }
}

/// Lets `slots` files through at once, of whatever kind.
pub fn widen(slots: u32) {
    GATE.with(|gate| gate.borrow_mut().limits = Limits { slots, terrain: slots, other: slots });
}

/// A fetch let through when `granted`.
struct Ticket {
    kind: Kind,
    /// The order it asked in.
    number: u64,
    asked: f64,
    granted: Cell<bool>,
    waker: RefCell<Option<Waker>>,
}

#[derive(Default)]
struct Gate {
    limits: Limits,
    on_wire: [u32; KINDS.len()],
    waiting: Vec<Rc<Ticket>>,
    asked: u64,
    /// When each kind was last let through, by the count of those let
    /// through.
    let_through: u64,
    last: [u64; KINDS.len()],
    /// Each kind's files come since the page started.
    come: [u32; KINDS.len()],
    /// And those that failed: neither is waited for any longer.
    ended: [u32; KINDS.len()],
    counts: [telemetry::Fetches; KINDS.len()],
}

thread_local! {
    static GATE: RefCell<Gate> = RefCell::new(Gate::default());
}

fn now() -> f64 {
    crate::platform::now()
}

impl Gate {
    /// The waiting ticket to let through next, if a slot is free: the
    /// module's order.
    fn next(&self) -> Option<usize> {
        if self.on_wire.iter().sum::<u32>() >= self.limits.slots {
            return None;
        }
        // The first a kind asked for, of those `pick` allows.
        let first = |pick: &dyn Fn(Kind) -> bool| {
            self.waiting.iter().enumerate().filter(|(_, t)| pick(t.kind)).min_by_key(|(_, t)| t.number).map(|(i, _)| i)
        };
        let on = |kind: Kind| self.on_wire[kind as usize];
        first(&|k| k == Kind::Start)
            .or_else(|| first(&|k| k == Kind::Pages))
            .or_else(|| first(&|k| k == Kind::Terrain && on(k) < self.limits.terrain))
            .or_else(|| {
                let idle = KINDS.iter().filter(|&&k| on(k) == 0 && first(&|w| w == k).is_some()).min_by_key(|&&k| self.last[k as usize]);
                idle.and_then(|&kind| first(&|k| k == kind))
            })
            .or_else(|| KINDS.iter().find_map(|&kind| (on(kind) < kind.share(self.limits)).then(|| first(&|k| k == kind)).flatten()))
            .or_else(|| KINDS.iter().find_map(|&kind| first(&|k| k == kind)))
    }

    /// Lets through what may go.
    fn dispatch(&mut self) {
        while let Some(i) = self.next() {
            let ticket = self.waiting.swap_remove(i);
            let kind = ticket.kind as usize;
            self.on_wire[kind] += 1;
            self.let_through += 1;
            self.last[kind] = self.let_through;
            let counts = &mut self.counts[kind];
            counts.started += 1;
            counts.longest_wait_ms = counts.longest_wait_ms.max((now() - ticket.asked).round());
            ticket.granted.set(true);
            if let Some(waker) = ticket.waker.borrow_mut().take() {
                waker.wake();
            }
        }
    }
}

/// A file on the wire: its slot is given back when this is dropped.
pub struct Slot {
    kind: Kind,
    /// When the file was asked for, ms.
    asked: f64,
    bytes: u64,
    ok: bool,
}

impl Slot {
    /// Counts the file as come, of `bytes`.
    pub fn done(mut self, bytes: usize) {
        self.bytes = bytes as u64;
        self.ok = true;
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        GATE.with(|gate| {
            let mut gate = gate.borrow_mut();
            let kind = self.kind as usize;
            gate.on_wire[kind] -= 1;
            gate.ended[kind] += 1;
            if self.ok {
                gate.come[kind] += 1;
                gate.counts[kind].done += 1;
                gate.counts[kind].bytes += self.bytes;
                gate.counts[kind].longest_ms = gate.counts[kind].longest_ms.max((now() - self.asked).round());
                gate.counts[kind].total_ms += (now() - self.asked).round();
            } else {
                gate.counts[kind].failed += 1;
            }
            gate.dispatch();
        });
        crate::loading::progress();
    }
}

struct Wait(Rc<Ticket>);

impl Future for Wait {
    type Output = ();
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0.granted.get() {
            return Poll::Ready(());
        }
        *self.0.waker.borrow_mut() = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// Waits for a slot for a file at `path`.
pub async fn slot(path: &str) -> Slot {
    let kind = Kind::of(path);
    let ticket = GATE.with(|gate| {
        let mut gate = gate.borrow_mut();
        gate.asked += 1;
        let ticket = Rc::new(Ticket { kind, number: gate.asked, asked: now(), granted: Cell::new(false), waker: RefCell::new(None) });
        gate.waiting.push(ticket.clone());
        gate.dispatch();
        ticket
    });
    crate::loading::progress();
    let asked = ticket.asked;
    Wait(ticket).await;
    Slot { kind, asked, bytes: 0, ok: false }
}

/// What the loading bar counts (`loading::progress`): of every kind but
/// the files the page starts with, the files done with, come or failed,
/// and those waiting or on the wire.
pub fn tally() -> (u32, u32) {
    GATE.with(|gate| {
        let gate = gate.borrow();
        let others = KINDS.iter().filter(|&&k| k != Kind::Start);
        let ended = others.clone().map(|&k| gate.ended[k as usize]).sum();
        let waiting = gate.waiting.iter().filter(|t| t.kind != Kind::Start).count() as u32 + others.map(|&k| gate.on_wire[k as usize]).sum::<u32>();
        (ended, waiting)
    })
}

/// How many files of the kinds other than terrain, and than those the
/// page starts with, have come since the page started.
pub fn others_come() -> u32 {
    GATE.with(|gate| {
        let gate = gate.borrow();
        KINDS.iter().filter(|&&k| k != Kind::Start && k != Kind::Terrain).map(|&k| gate.come[k as usize]).sum()
    })
}

/// What each kind fetched since the last call, and what it has waiting
/// and on the wire now, for telemetry: kinds that did nothing are left
/// out.
pub fn take() -> BTreeMap<String, telemetry::Fetches> {
    GATE.with(|gate| {
        let mut gate = gate.borrow_mut();
        let mut out = BTreeMap::new();
        for kind in KINDS {
            let i = kind as usize;
            let mut counts = std::mem::take(&mut gate.counts[i]);
            counts.waiting = gate.waiting.iter().filter(|t| t.kind == kind).count() as u32;
            counts.on_wire = gate.on_wire[i];
            if counts != telemetry::Fetches::default() {
                out.insert(kind.name().to_string(), counts);
            }
        }
        out
    })
}
