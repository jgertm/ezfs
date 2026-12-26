//! Scripted flights among what the game draws of the Bay Area, read from
//! the site's files as the game reads them: under the large bridges and
//! into them, and low over San Francisco by the hundred, each held to the
//! drawn triangles by a test of its own.

use std::path::Path;
use std::sync::Arc;

use flightlab::trim::{Problem, Trimmed, trim};
use flightlab::Straight;
use glam::{DQuat, DVec3};
use landmark::index::{Entry, Index, Page};
use sim::geodesy::{Geodetic, ned_frame, to_ecef};
use sim::solid::{HARD, Solid};
use sim::{Aircraft, Controls, DT, Earth, State, step, telemetry};
use solids::{Course, World};

/// Mean sea level about San Francisco, m above the ellipsoid (EGM2008).
const SEA: f64 = -32.5;

fn sea(_: f64, _: f64) -> f64 {
    SEA
}

fn earth(solids: &[Arc<Solid>]) -> Earth<'_> {
    Earth { ground: &sea, sea_level: &sea, solids, ..Earth::SMOOTH }
}

/// One test at a time: each uses every core, and one of them measures.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ALONE.lock().unwrap_or_else(|e| e.into_inner())
}

const AIRCRAFT: [&str; 10] = ["c172sp", "pa28", "sr22", "f4u", "bf109", "pc21", "t38a", "b738", "crj7", "r22"];

struct Site {
    files: site::Site,
    index: Index,
    world: World,
    read: u64,
    /// Which landmarks it has.
    has: fn(&Entry) -> bool,
}

impl Site {
    fn open() -> Site {
        let root = Path::new(".");
        let tars = std::fs::read_to_string("solids/tars.index").unwrap();
        let files = site::Site::open_indexed(root, &tars).unwrap();
        let text = |path: &str| String::from_utf8(files.read(path).unwrap()).unwrap();
        let world = World::new(
            landmark::bridges::Root::from_json(&text("assets/bridges/bridges.json")).unwrap(),
            building::tile::Root::from_json(&text("assets/buildings/buildings.json")).unwrap(),
        );
        let index = Index::from_root_json(&text("assets/landmarks/index.json")).unwrap();
        Site { files, index, world, read: 0, has: |_| true }
    }

    /// Everything a flight asks for, at once.
    fn near(&mut self, course: &Course) -> Arc<[Arc<Solid>]> {
        self.all(std::slice::from_ref(course))
    }

    fn all(&mut self, courses: &[Course]) -> Arc<[Arc<Solid>]> {
        loop {
            let wanted = self.world.ask(&self.index, courses);
            if wanted.pages.is_empty() && wanted.files.is_empty() {
                return self.world.solids();
            }
            // From the last: a page's cells are numbered on from those there.
            for cell in wanted.pages {
                let path = self.index.cells[cell as usize].page.as_ref().unwrap().path.clone();
                let page = Page::from_json(&String::from_utf8(self.files.read(&path).unwrap()).unwrap()).unwrap();
                self.index.merge(cell as usize, page, self.has);
            }
            let read = laps::parallel::map(&wanted.files, |_, file| {
                let bytes = self.files.read(&file.path).unwrap_or_else(|e| panic!("{}: {e}", file.path));
                assert_eq!(file.bytes, bytes.len() as u64, "{}", file.path);
                (file.source, bytes.len(), file.clone().read(&bytes).unwrap())
            });
            for (source, bytes, read) in read {
                self.read += bytes as u64;
                self.world.put(source, read);
            }
            self.world.enter(|_| false);
        }
    }
}

/// A trimmed flight moved to a place, on a heading, rad.
fn placed(t: &Trimmed, at: DVec3, heading: f64) -> State {
    let g = sim::geodesy::from_ecef(at);
    let here = flightlab::site();
    let turn = ned_frame(g.lat, g.lon) * DQuat::from_rotation_z(heading) * ned_frame(here.lat, here.lon).conjugate();
    State { pos: at, vel: turn * t.state.vel, att: turn * t.state.att, ..t.state }
}

/// The flight on for `seconds` or until it crashes, held straight and level.
fn fly(ac: &Aircraft, earth: &Earth, t: &Trimmed, start: State, heading: f64, seconds: f64) -> State {
    let mut straight = Straight::new(&t.controls, heading);
    let height = telemetry(ac, earth, &start).altitude;
    let mut s = start;
    for _ in 0..(seconds / DT) as usize {
        if s.crashed {
            break;
        }
        let now = telemetry(ac, earth, &s);
        let (roll, yaw) = straight.fly(&s, &now);
        let pitch = t.controls.pitch + 4.0 * (t.steady.alpha - now.pitch) - 1.0 * s.omega.y + 0.02 * (height - now.altitude);
        s = step(ac, earth, &s, &Controls { roll, yaw, pitch: pitch.clamp(-1.0, 1.0), ..t.controls }, DT);
    }
    s
}

fn at(lat: f64, lon: f64, above_sea: f64) -> DVec3 {
    to_ecef(Geodetic::from_degrees(lat, lon, SEA + above_sea))
}

/// `from` moved over the sea, m north and east.
fn moved(lat: f64, lon: f64, north: f64, east: f64) -> (f64, f64) {
    (lat + north / 111_000.0, lon + east / (111_320.0 * lat.to_radians().cos()))
}

/// The middle of a bridge's opening, found from its solids: where within
/// 170 m of a place the lowest thing over the water is highest, how high
/// that is, and the way the deck goes there, rad from north.
fn opening(solids: &[Arc<Solid>], lat: f64, lon: f64) -> ((f64, f64), f64, f64) {
    // In steps of 12 m.
    const REACH: i32 = 14;
    let within = |a: DVec3, b: DVec3, radius: f64| solids.iter().any(|s| s.crush == HARD && s.meets(&[a, b], radius));
    let hit = |a: DVec3, b: DVec3| within(a, b, 0.1);
    let columns: Vec<(i32, i32)> = (-REACH..=REACH).flat_map(|n| (-REACH..=REACH).map(move |e| (n, e))).collect();
    let underside = |(lat, lon): (f64, f64), foot: f64| {
        let (mut low, mut high) = (foot, 150.0);
        if !hit(at(lat, lon, low), at(lat, lon, high)) {
            return None;
        }
        while high - low > 0.1 {
            let middle = 0.5 * (low + high);
            if hit(at(lat, lon, foot), at(lat, lon, middle)) { high = middle } else { low = middle }
        }
        Some(low)
    };
    let under = laps::parallel::map(&columns, |_, &(n, e)| {
        let place = moved(lat, lon, 12.0 * n as f64, 12.0 * e as f64);
        // A deck and not a wire over the water beside it.
        let wide = |height: f64| {
            [(3.0, 0.0), (-3.0, 0.0), (0.0, 3.0), (0.0, -3.0)].iter().all(|&(n, e)| {
                let (lat, lon) = moved(place.0, place.1, n, e);
                hit(at(lat, lon, height - 1.0), at(lat, lon, height + 3.0))
            })
        };
        underside(place, 2.0).filter(|&height| wide(height)).map(|height| (place, height))
    });
    let (place, height) = under.into_iter().flatten().max_by(|a, b| a.1.total_cmp(&b.1)).expect("no bridge");
    // Just over its underside, the deck goes on along itself.
    let along = |heading: f64| {
        (-10..=10)
            .filter(|k| {
                let (lat, lon) = moved(place.0, place.1, heading.cos() * 15.0 * *k as f64, heading.sin() * 15.0 * *k as f64);
                hit(at(lat, lon, height - 1.0), at(lat, lon, height + 3.0))
            })
            .count()
    };
    let headings: Vec<f64> = (0..60).map(|k| (3.0 * k as f64).to_radians()).collect();
    let most = headings.iter().map(|&h| along(h)).max().unwrap();
    let best: Vec<f64> = headings.into_iter().filter(|&h| along(h) == most).collect();
    let mean = best.iter().fold((0.0, 0.0), |(s, c), h| (s + (2.0 * h).sin(), c + (2.0 * h).cos()));
    let along = 0.5 * mean.0.atan2(mean.1);
    // Between its piers: the middle of the longest stretch along it that
    // is free at half the height.
    let by = |k: i32| moved(place.0, place.1, along.cos() * 4.0 * k as f64, along.sin() * 4.0 * k as f64);
    let free = |k: &i32| {
        let ends = [-RUN, RUN].map(|d| moved(by(*k).0, by(*k).1, -along.sin() * d, along.cos() * d));
        // With room for the wings.
        !within(at(ends[0].0, ends[0].1, 0.5 * height), at(ends[1].0, ends[1].1, 0.5 * height), (0.4 * height).min(8.0))
    };
    let mut longest = (0, -1);
    let mut from = None;
    for k in -40..=41 {
        match (from, k < 41 && free(&k)) {
            (None, true) => from = Some(k),
            (Some(first), false) => {
                longest = std::cmp::max_by_key(longest, (first, k - 1), |(a, b)| b - a);
                from = None;
            }
            _ => {}
        }
    }
    assert!(longest.1 >= longest.0, "no way through between the piers");
    let middle = by((longest.0 + longest.1) / 2);
    (middle, underside(middle, 0.5 * height).expect("the deck goes on"), along)
}

/// How far before and beyond a bridge a flight goes, m: short of the next
/// one beside it.
const RUN: f64 = 130.0;

/// Near the middle of the widest opening of each large bridge.
const BRIDGES: [(&str, f64, f64); 7] = [
    ("Golden Gate", 37.8197, -122.4786),
    ("Bay Bridge, west", 37.7955, -122.3820),
    ("Bay Bridge, east", 37.8155, -122.3575),
    ("Richmond-San Rafael", 37.9345, -122.4340),
    ("San Mateo-Hayward", 37.5845, -122.2500),
    ("Dumbarton", 37.5070, -122.1170),
    ("Carquinez", 38.0610, -122.2255),
];

/// Whether something is less than 1.5 m under a point.
fn lies_on(solids: &[Arc<Solid>], point: DVec3) -> bool {
    let down = -point.normalize();
    solids.iter().flat_map(|s| s.triangles()).any(|[a, b, c]| {
        let out = (b - a).cross(c - a);
        let far = (a - point).dot(out) / down.dot(out);
        let at = point + down * far;
        (0.0..1.5).contains(&far) && [(a, b), (b, c), (c, a)].iter().all(|&(p, q)| (q - p).cross(at - p).dot(out) >= 0.0)
    })
}

#[test]
fn an_aircraft_flies_under_each_large_bridge_and_not_through_it() {
    let _alone = alone();
    let ac = flightlab::load("assets/aircraft/c172sp/flight.json");
    let speed = 55.0;
    let t = trim(&ac, &Earth::SMOOTH, &Problem::level(50.0, speed));
    let mut site = Site::open();
    for (name, lat, lon) in BRIDGES {
        let mut solids: Vec<Arc<Solid>> = Vec::new();
        for (north, east) in [(0.0, 0.0), (250.0, 250.0), (250.0, -250.0), (-250.0, 250.0), (-250.0, -250.0)] {
            let (lat, lon) = moved(lat, lon, north, east);
            let near = site.near(&Course::of(&State { pos: at(lat, lon, 30.0), vel: DVec3::ZERO, ..t.state }));
            let more: Vec<_> = near.iter().filter(|s| !solids.iter().any(|have| Arc::ptr_eq(have, s))).cloned().collect();
            solids.extend(more);
        }
        let ((lat, lon), height, along) = opening(&solids, lat, lon);
        let heading = along + std::f64::consts::FRAC_PI_2;
        let from = moved(lat, lon, -heading.cos() * RUN, -heading.sin() * RUN);
        let pass = |above_sea: f64| fly(&ac, &earth(&solids), &t, placed(&t, at(from.0, from.1, above_sea), heading), heading, 2.0 * RUN / speed);
        println!("{name}: {height:.1} m over the water at {lat:.4} {lon:.4}, the deck at {:.0}°", along.to_degrees());
        assert!(height > 12.0, "{name}: no opening");
        let under = pass(0.5 * height + 0.5);
        assert!(!under.crashed && under.damage.is_whole(), "{name}: struck under it, {:?}", under.damage);
        let into = pass(height + 1.2);
        assert!(into.crashed, "{name}: flew through its deck, {:?}", into.damage);
        // The wreck does not hang on the side of the deck.
        let end = (0..(20.0 / DT) as usize).fold(into, |s, _| step(&ac, &earth(&solids), &s, &t.controls, DT));
        let left = telemetry(&ac, &earth(&solids), &end).altitude;
        println!("  into it: {:?}, and at last {left:.1} m over the water at {:.1} m/s", into.damage, end.vel.length());
        assert!(left < 5.0 || lies_on(&solids, end.pos), "{name}: the wreck hangs {left} m over the water");
    }
    println!("{} MB read", site.read / 1_000_000);
}

/// The triangles near a flight, for a second opinion: no tree of boxes, and
/// the aircraft as points on its outside.
struct Drawn {
    triangles: Vec<[DVec3; 3]>,
}

/// Points on the outside of the aircraft, body axes, 0.6 m apart or less.
fn outside(ac: &Aircraft) -> Vec<DVec3> {
    let mut points = Vec::new();
    for s in &ac.strips {
        let (a, b) = (s.horseshoe.a, s.horseshoe.b);
        let spans = ((b - a).length() / 0.5).ceil() as usize;
        let chords = (s.chord / 0.5).ceil() as usize;
        for i in 0..=spans {
            for j in 0..=chords {
                points.push(a + (b - a) * (i as f64 / spans as f64) + s.chord_dir * s.chord * (0.25 - j as f64 / chords as f64));
            }
        }
    }
    for body in &ac.bodies {
        for w in body.profile.windows(2) {
            let steps = ((w[0][0] - w[1][0]).abs() / 0.5).ceil().max(1.0) as usize;
            for i in 0..=steps {
                let f = i as f64 / steps as f64;
                let c: [f64; 4] = std::array::from_fn(|k| w[0][k] + (w[1][k] - w[0][k]) * f);
                for k in 0..12 {
                    let (sin, cos) = (k as f64 * std::f64::consts::TAU / 12.0).sin_cos();
                    points.push(DVec3::new(c[0], c[1] + c[3] * sin, c[2] + c[3] * cos));
                }
            }
        }
    }
    let r = &ac.rotor;
    if r.present() {
        let across = r.axis.any_orthonormal_vector();
        for k in 0..32 {
            let (sin, cos) = (k as f64 * std::f64::consts::TAU / 32.0).sin_cos();
            // The simulation takes a square for the disc, with corners at
            // 0.9 of the radius: 0.63 is inside its sides. The tips beyond
            // them can graze an edge and not strike it.
            points.extend([0.3, 0.63].map(|f| r.hub + (across * cos + r.axis.cross(across) * sin) * r.radius * f));
        }
    }
    points
}

/// Whether a segment goes through a triangle (Moller and Trumbore, "Fast,
/// minimum storage ray/triangle intersection", J. Graphics Tools 2, 1997).
fn through(from: DVec3, to: DVec3, [a, b, c]: &[DVec3; 3]) -> bool {
    let way = to - from;
    let (e, f) = (*b - *a, *c - *a);
    let p = way.cross(f);
    let det = e.dot(p);
    if det.abs() < 1e-12 {
        return false;
    }
    let t = from - *a;
    let u = t.dot(p) / det;
    let q = t.cross(e);
    let v = way.dot(q) / det;
    let at = f.dot(q) / det;
    u >= 0.0 && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&at)
}

/// The distance from a point to a triangle (Ericson, "Real-time collision
/// detection", 2005, section 5.1.5).
fn distance(p: DVec3, [a, b, c]: &[DVec3; 3]) -> f64 {
    let edge = |a: DVec3, b: DVec3| {
        let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-30)).clamp(0.0, 1.0);
        p.distance(a + (b - a) * t)
    };
    let n = (*b - *a).cross(*c - *a);
    let inside = [(a, b), (b, c), (c, a)].iter().all(|(a, b)| (**b - **a).cross(p - **a).dot(n) >= 0.0);
    if inside && n.length_squared() > 0.0 { (p - *a).dot(n.normalize()).abs() } else { edge(*a, *b).min(edge(*b, *c)).min(edge(*c, *a)) }
}

impl Drawn {
    /// What is drawn within `reach` of the way from one point to another,
    /// of the buildings and the landmarks there.
    fn about(solids: &[Arc<Solid>], from: DVec3, to: DVec3, reach: f64) -> Drawn {
        let (low, high) = (from.min(to) - reach, from.max(to) + reach);
        let near = |t: &[DVec3; 3]| (t[0].min(t[1]).min(t[2]).cmple(high) & t[0].max(t[1]).max(t[2]).cmpge(low)).all();
        Drawn { triangles: solids.iter().filter(|s| s.crush == HARD).flat_map(|s| s.triangles()).filter(near).collect() }
    }
}

/// A number from 0 to 1, by the pass and what it is for.
fn random(pass: u32, what: u32) -> f64 {
    noise::xxh32(noise::WORLD_SEED, &[pass, what]) as f64 / u32::MAX as f64
}

/// Low over San Francisco, from the Financial District to the Mission: a
/// box, degrees.
const CITY: [[f64; 2]; 2] = [[37.755, 37.800], [-122.425, -122.395]];
const PASSES: u32 = 240;
/// How many steps after a point of the skin a piece inside it may strike.
const LATER: usize = 60;

#[test]
fn what_is_struck_low_over_the_city_is_what_is_drawn_there() {
    let _alone = alone();
    let fleet: Vec<(Aircraft, Trimmed)> = [("c172sp", 55.0), ("pa28", 57.0), ("sr22", 80.0), ("pc21", 110.0), ("f4u", 130.0), ("bf109", 110.0), ("t38a", 260.0), ("b738", 130.0), ("crj7", 130.0)]
        .iter()
        .map(|&(id, speed)| {
            let ac = flightlab::load(&format!("assets/aircraft/{id}/flight.json"));
            let t = trim(&ac, &Earth::SMOOTH, &Problem::level(50.0, speed));
            (ac, t)
        })
        .collect();
    let mut site = Site::open();
    // The passes in the order of their places, so that what one read is
    // there for the next.
    let mut passes: Vec<(u32, f64, f64)> = (0..PASSES).map(|n| (n, random(n, 0), random(n, 1))).collect();
    passes.sort_by_key(|&(_, a, o)| ((a * 6.0) as u32, (o * 100.0) as u32));
    let loaded: Vec<_> = passes
        .iter()
        .map(|&(n, a, o)| {
            let (ac, t) = &fleet[n as usize % fleet.len()];
            let (lat, lon) = (CITY[0][0] + a * (CITY[0][1] - CITY[0][0]), CITY[1][0] + o * (CITY[1][1] - CITY[1][0]));
            let start = placed(t, at(lat, lon, 25.0 + 130.0 * random(n, 2).powi(2)), std::f64::consts::TAU * random(n, 3));
            let solids: Vec<Arc<Solid>> = site.near(&Course::of(&start)).iter().filter(|s| s.crush == HARD).cloned().collect();
            (n, ac, t, start, solids)
        })
        .collect();
    let results = laps::parallel::map(&loaded, |_, (n, ac, t, start, solids)| {
        const STEPS: usize = 500;
        // The flight, and its first strike by the simulation: a little
        // longer, for what a point goes through at the end.
        let (free, solid) = (earth(&[]), earth(solids));
        let mut path = vec![*start];
        let mut struck = None;
        for i in 0..STEPS + LATER {
            let s = path[i];
            let next = step(ac, &free, &s, &t.controls, DT);
            if struck.is_none() && !step(ac, &solid, &s, &t.controls, DT).damage.is_whole() {
                struck = Some(i);
            }
            path.push(State { damage: Default::default(), crashed: false, ..next });
        }
        // By the triangles, one by one.
        let points = outside(ac);
        let reach = points.iter().map(|p| p.length()).fold(0.0, f64::max) + 2.0;
        let mut crossed = None;
        let mut nearest = f64::INFINITY;
        const LEAP: usize = 4;
        for i in (0..STEPS + LATER).step_by(LEAP) {
            let (a, b) = (&path[i], &path[i + LEAP]);
            let drawn = Drawn::about(solids, a.pos, b.pos, reach);
            if drawn.triangles.is_empty() {
                continue;
            }
            for &p in &points {
                let (from, to) = (a.pos + a.att * p, b.pos + b.att * p);
                for t in &drawn.triangles {
                    if i < STEPS && crossed.is_none() && through(from, to, t) {
                        crossed = Some(i);
                    }
                }
            }
            if struck.is_some_and(|k| (i..i + LEAP).contains(&k)) {
                let k = &path[struck.unwrap()];
                nearest = points.iter().flat_map(|&p| drawn.triangles.iter().map(move |t| distance(k.pos + k.att * p, t))).fold(f64::INFINITY, f64::min);
            }
            // What it goes through later says nothing more.
            if struck.is_some_and(|k| k < i) {
                break;
            }
        }
        (*n, struck, crossed, nearest, start.vel.length() * DT)
    });
    // What a step costs on the passes that strike nothing, µs.
    let (mut mean, mut worst) = ((0.0, 0), 0.0f64);
    for ((_, ac, t, start, solids), _) in loaded.iter().zip(&results).filter(|(_, r)| r.1.is_none()).take(24) {
        let time = |solids: &[Arc<Solid>]| {
            let earth = earth(solids);
            let began = std::time::Instant::now();
            (0..500).fold(*start, |s, _| step(ac, &earth, &s, &t.controls, DT));
            began.elapsed().as_secs_f64() / 500.0 * 1e6
        };
        let more = time(solids).min(time(solids)) - time(&[]).min(time(&[]));
        mean = (mean.0 + more, mean.1 + 1);
        worst = worst.max(more);
    }
    println!("the solids add {:.2} µs to a step in the mean of the passes, {worst:.2} µs in the worst", mean.0 / mean.1 as f64);
    let (mut hits, mut misses) = (0, 0);
    for (n, struck, crossed, nearest, step) in results {
        match (struck, crossed) {
            (None, None) => misses += 1,
            // The points are on the skin and the pieces a little inside it.
            (Some(at), _) => {
                hits += 1;
                assert!(nearest < 0.5 + step, "pass {n} struck something {nearest:.2} m away at step {at}");
            }
            (None, Some(at)) => panic!("pass {n} went through something drawn at step {at}"),
        }
        // A thing between two of the points is struck and not crossed.
        if let (Some(at), Some(by)) = (struck, crossed) {
            assert!(at < by + LATER, "pass {n}: struck at step {at}, went through something at {by}");
        }
    }
    println!("{hits} passes struck something and {misses} did not; {} solids held, {:.1} MB; {} MB read", site.world.solids().len(), site.world.bytes() as f64 / 1e6, site.read / 1_000_000);
    assert!(hits > 40 && misses > 40, "{hits} {misses}");
}

/// What the solids cost: their memory over the densest part of the city, and
/// a step of the flight among them against one with none.
/// A runway is free: each aircraft on its wheels, from end to end of each
/// runway about the Bay, on the line between the surveyed ends.
#[test]
fn no_runway_has_anything_on_it() {
    let _alone = alone();
    let mut site = Site::open();
    let airports = session::index::Index::from_json(&std::fs::read_to_string("assets/airports/airports.json").unwrap()).unwrap();
    let fleet = AIRCRAFT.map(|name| flightlab::load(&format!("assets/aircraft/{name}/flight.json")));
    let (mut runways, mut among) = (0, 0);
    for airport in &airports.airports {
        for runway in &airport.runways {
            let [a, b] = &runway.ends;
            if !((36.5..38.7).contains(&a.lat) && (-123.2..-121.0).contains(&a.lon)) {
                continue;
            }
            let [from, to] = [a, b].map(|e| to_ecef(Geodetic::from_degrees(e.lat, e.lon, e.height)));
            runways += 1;
            let (north, east) = ((b.lat - a.lat).to_radians(), (b.lon - a.lon).to_radians() * a.lat.to_radians().cos());
            let level = |_: f64, _: f64| a.height;
            let parked = fleet.each_ref().map(|ac| State::parked(ac, &Earth { ground: &level, sea_level: &level, ..Earth::SMOOTH }, a.lat.to_radians(), a.lon.to_radians(), east.atan2(north)));
            let solids = site.near(&Course::of(&State { vel: (to - from) / solids::AHEAD, ..parked[0] }));
            among += solids.len();
            for (ac, parked) in fleet.iter().zip(&parked) {
                for piece in &ac.skeleton.pieces {
                    let start = |c: &DVec3| parked.pos + parked.att * *c;
                    let swept: Vec<DVec3> = piece.corners[..piece.count].iter().flat_map(|c| [start(c), start(c) + (to - from)]).collect();
                    assert!(!solids.iter().any(|s| s.meets(&swept, piece.radius)), "{} {}: the {:?} of the {}", airport.icao, a.id, piece.part, ac.name);
                }
            }
        }
    }
    println!("{runways} runways, {among} solids beside them");
    assert!(runways > 30 && among > runways, "{runways} runways, {among} solids");
}

fn json(path: &str) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

fn numbers<const N: usize>(value: &serde_json::Value) -> [f64; N] {
    std::array::from_fn(|n| value[n].as_f64().unwrap())
}

/// Each parked light aircraft is solid, and nothing else that the game holds
/// there is in it: no building of any source, no tree, no fence.
#[test]
fn light_aircraft_stand_in_nothing() {
    let _alone = alone();
    let survey = json("assets/landmarks/light_aircraft.survey.json");
    let aircraft = survey.as_array().unwrap();
    // A solid meets no more than eight points at once: each part of an outline
    // is prisms of three of eight of its corners or fewer.
    let parts = laps::parallel::map(aircraft, |_, one| {
        let ground = one["ground"].as_f64().unwrap();
        one["outline"].as_array().unwrap().iter().flat_map(|part| {
            let part = part.as_array().unwrap();
            let at = |n: usize, height: f64| { let [lat, lon] = numbers(&part[n]); to_ecef(Geodetic::from_degrees(lat, lon, ground + height)) };
            let corners: Vec<usize> = (0..part.len().min(8)).map(|n| n * part.len() / part.len().min(8)).collect();
            corners[1..].windows(2).map(|n| [corners[0], n[0], n[1]].iter().flat_map(|&n| [at(n, 0.7), at(n, 2.0)]).collect()).collect::<Vec<Vec<DVec3>>>()
        }).collect::<Vec<_>>()
    });
    // Those of an airfield follow one another.
    let mut fields: Vec<std::ops::Range<usize>> = Vec::new();
    for (n, one) in aircraft.iter().enumerate() {
        match fields.last_mut() {
            Some(field) if aircraft[field.start]["airfield"] == one["airfield"] => field.end = n + 1,
            _ => fields.push(n..n + 1),
        }
    }
    let met = |has: fn(&Entry) -> bool| -> Vec<bool> {
        let mut site = Site { has, ..Site::open() };
        fields.iter().flat_map(|field| {
            let courses: Vec<Course> = parts[field.clone()].iter().map(|p| Course::at(p[0][0])).collect();
            let solids = site.all(&courses);
            laps::parallel::map(&parts[field.clone()], |_, prisms| solids.iter().any(|s| prisms.iter().any(|prism| s.meets(prism, 0.0))))
        }).collect()
    };
    let (others, own) = (met(|e| e.copies.is_none()), met(|e| e.copies.is_some()));
    let struck: Vec<String> = aircraft.iter().zip(&others).filter(|a| *a.1).map(|(one, _)| format!("{} {} {}", one["kind"], one["lat"], one["lon"])).collect();
    println!("{} aircraft at {} airfields; {} in something: {struck:#?}", aircraft.len(), fields.len(), struck.len());
    assert!(own.iter().all(|met| *met), "an aircraft that is not solid");
    assert!(struck.is_empty());
}

/// At the gates of the airports with jet bridges: each terminal and each
/// jet bridge is among the solids that the game holds there, a flight into a
/// jet bridge strikes it, and a start on the wheels at the stop of any stand,
/// in line with it either way, does not break the aircraft.
#[test]
fn jet_bridges_and_terminals_are_solid_and_a_start_at_a_stand_is_whole() {
    let _alone = alone();
    let mut site = Site::open();
    let fleet = AIRCRAFT.map(|name| flightlab::load(&format!("assets/aircraft/{name}/flight.json")));
    let speed = 55.0;
    let t = trim(&fleet[0], &Earth::SMOOTH, &Problem::level(50.0, speed));
    for name in ["ksfo", "koak", "ksjc"] {
        let airport = json(&format!("assets/airports/{name}_airport.airport.json"));
        let [origin, east, north] = ["origin", "east", "north"].map(|axis| DVec3::from_array(numbers(&airport["plan"][axis])));
        // A place on the plan, m above the ellipsoid.
        let place = |[x, y]: [f64; 2], height: f64| {
            let g = sim::geodesy::from_ecef(origin + east * x + north * y);
            to_ecef(Geodetic { height, ..g })
        };
        let still = |place: DVec3| Course::of(&State { pos: place, vel: DVec3::ZERO, ..t.state });

        let mut terminals = 0;
        for building in airport["buildings"].as_array().unwrap().iter().filter(|b| b["kind"] == "terminal") {
            let ground = building["ground"].as_f64().unwrap();
            let ([x, y], [ax, ay], [long, wide]) = (numbers(&building["centre"]), numbers(&building["axis"]), numbers(&building["half"]));
            let outline: Vec<[f64; 2]> = building["outline"].as_array().unwrap().iter().map(numbers).collect();
            let inside = |[x, y]: [f64; 2]| {
                let sides = outline.iter().zip(outline.iter().cycle().skip(1));
                sides.filter(|(a, b)| (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])).count() % 2 == 1
            };
            let places = (-8..=8).flat_map(|k| (-4..=4).map(move |n| (f64::from(k) / 9.0 * long, f64::from(n) / 5.0 * wide)));
            let feet: Vec<[f64; 2]> = places.map(|(along, across)| [x + ax * along - ay * across, y + ay * along + ax * across]).filter(|&p| inside(p)).collect();
            let roofs = feet
                .iter()
                .filter(|&&foot| {
                    let solids = site.near(&still(place(foot, ground)));
                    let mut roof = false;
                    for solid in solids.iter().filter(|s| s.crush == HARD) {
                        solid.crossings(place(foot, ground + 2.5), place(foot, ground + 60.0), &mut |_| roof = true);
                    }
                    roof
                })
                .count();
            println!("{name}: {} has a roof at {roofs} of {} places in its outline", building["name"], feet.len());
            assert!(feet.len() >= 15 && 10 * roofs >= 9 * feet.len(), "{name}: {}", building["name"]);
            terminals += 1;
        }

        let bridges = json(&format!("assets/landmarks/{name}_airliners.bridges.json"));
        let entries = json(&format!("assets/landmarks/{name}_airliners.entries.json"));
        let alone: Vec<Arc<Solid>> = entries
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["name"].as_str().unwrap().ends_with("jet bridges"))
            .flat_map(|e| solids::landmark(&site.files.read(e["levels"][0]["path"].as_str().unwrap()).unwrap()).unwrap())
            .collect();
        let bridges = bridges.as_array().unwrap();
        let passes: Vec<(&serde_json::Value, State, f64)> = bridges.iter().map(|bridge| {
            let [a, b] = ["rotunda", "end"].map(|end| {
                let [lat, lon, height] = numbers(&bridge[end]);
                to_ecef(Geodetic::from_degrees(lat, lon, height))
            });
            // The middle of the tunnel, over its floor.
            let g = sim::geodesy::from_ecef(0.5 * (a + b));
            let middle = to_ecef(Geodetic { height: g.height + 1.2, ..g });
            let held = site.near(&still(middle));
            assert!(held.iter().any(|s| s.meets(&[middle], 2.0)), "{name}: nothing to strike at the jet bridge of way {}", bridge["way"]);
            // Across it, with nothing else there.
            let local = ned_frame(g.lat, g.lon).conjugate() * (b - a);
            let heading = local.y.atan2(local.x) + std::f64::consts::FRAC_PI_2;
            let start = placed(&t, middle, heading);
            (&bridge["way"], State { pos: middle - start.vel * 0.5, ..start }, heading)
        }).collect();
        laps::parallel::map_singly(&passes, |_, (way, start, heading)| {
            let end = fly(&fleet[0], &earth(&alone), &t, *start, *heading, 1.0);
            assert!(!end.damage.is_whole(), "{name}: flew through the jet bridge of way {way}");
        });

        // The ground at a stand: that of the airliner nearest to it.
        let parked = json(&format!("assets/landmarks/{name}_airliners.survey.json"));
        let grounds: Vec<(DVec3, f64)> = parked
            .as_array()
            .unwrap()
            .iter()
            .map(|a| {
                let [lat, lon, ground] = ["lat", "lon", "ground"].map(|key| a[key].as_f64().unwrap());
                (to_ecef(Geodetic::from_degrees(lat, lon, ground)), ground)
            })
            .collect();
        let stands = airport["stands"].as_array().unwrap();
        // Beside or under the bridge of an airliner on this stand, or on one
        // that shares its gate.
        let within: Vec<(&serde_json::Value, &Aircraft, f64, State)> = laps::parallel::map_range(stands.len(), |n| {
            let stand = &stands[n];
            let line = stand["line"].as_array().unwrap();
            let [[x0, y0], stop] = [&line[line.len() - 2], &line[line.len() - 1]].map(numbers::<2>);
            let heading = (stop[0] - x0).atan2(stop[1] - y0);
            let there = place(stop, 0.0);
            let ground = grounds.iter().min_by(|a, b| a.0.distance(there).total_cmp(&b.0.distance(there))).unwrap().1;
            let level = |_: f64, _: f64| ground;
            let g = sim::geodesy::from_ecef(there);
            let starts = fleet.iter().flat_map(|ac| [(ac, 0.0), (ac, std::f64::consts::PI)]).map(|(ac, turn)| {
                (stand, ac, ground, State::parked(ac, &Earth { ground: &level, sea_level: &level, ..Earth::SMOOTH }, g.lat, g.lon, heading + turn))
            });
            starts.filter(|(_, ac, _, at)| alone.iter().any(|s| sim::solid::is_within(ac, s, at))).collect::<Vec<_>>()
        })
        .into_iter()
        .flatten()
        .collect();
        let worlds: Vec<World> = within
            .iter()
            .map(|(.., at)| {
                site.near(&still(at.pos));
                site.world.start();
                site.world.clone()
            })
            .collect();
        // The aircraft stands there whole on its parking brake, the solids listed as the game lists them.
        laps::parallel::map_singly(&within, |n, &(stand, ac, ground, at)| {
            let level = |_: f64, _: f64| ground;
            let (mut world, mut s) = (worlds[n].clone(), at);
            for _ in 0..(1.0 / DT) as usize {
                world.enter(|solid| sim::solid::is_within(ac, solid, &s));
                let solids = world.solids();
                s = step(ac, &Earth { ground: &level, sea_level: &level, solids: &solids, ..Earth::SMOOTH }, &s, &Controls { brake: 1.0, ..Controls::default() }, DT);
            }
            assert!(s.damage.is_whole() && !s.crashed, "{name}: the {} breaks at stand {} (way {}), {:?}", ac.name, stand["name"], stand["way"], s.damage);
        });
        let within = within.len();
        println!("{name}: {terminals} terminals, {} jet bridges, {} stands, {within} starts within a jet bridge", bridges.len(), stands.len());
        assert!(terminals > 0 && bridges.len() >= 25 && stands.len() >= 25, "{name}");
    }
}

#[test]
fn the_solids_cost_little() {
    let _alone = alone();
    let ac = flightlab::load("assets/aircraft/c172sp/flight.json");
    let mut site = Site::open();
    for (name, lat, lon, speed) in [("C172 over the Financial District", 37.7930, -122.4010, 55.0), ("400 m/s over the Mission", 37.7600, -122.4180, 400.0)] {
        let t = trim(&ac, &Earth::SMOOTH, &Problem::level(100.0, 55.0));
        let start = placed(&t, at(lat, lon, 160.0), 0.4);
        let fast = State { vel: start.vel * (speed / 55.0), ..start };
        let read = site.read;
        let began = std::time::Instant::now();
        let solids = site.near(&Course::of(&fast));
        let took = began.elapsed().as_secs_f64();
        let triangles: usize = solids.iter().map(|s| s.shape.triangles()).sum();
        let bytes: usize = solids.iter().map(|s| s.bytes()).sum();
        println!("{name}: {} solids, {triangles} triangles, {:.1} MB, {:.1} MB read, {took:.2} s", solids.len(), bytes as f64 / 1e6, (site.read - read) as f64 / 1e6);
        assert!(bytes < 64_000_000, "{bytes} bytes");
        // With three enemies of Air Combat that look at it, from as many sides.
        let looks = [(1.0, 0.3), (-0.8, 0.6), (0.1, -1.0)].map(|(n, e)| Course::between(start.pos, start.pos + start.att * DVec3::new(n, e, -0.3).normalize() * 600.0));
        let read = site.read;
        let watched = site.all(&[&[Course::of(&fast)], &looks[..]].concat());
        let held: usize = watched.iter().map(|s| s.bytes()).sum();
        let far = start.pos + start.att * DVec3::new(4000.0, 1200.0, -400.0);
        let began = std::time::Instant::now();
        let clear = (0..2000).filter(|_| std::hint::black_box(sim::sight::room(&watched, start.pos, far)) >= start.pos.distance(far)).count();
        println!("  with three that look at it: {} solids, {:.1} MB, {:.1} MB more read; a look takes {:.1} µs ({clear})", watched.len(), held as f64 / 1e6, (site.read - read) as f64 / 1e6, began.elapsed().as_secs_f64() / 2000.0 * 1e6);
        assert!(held < 64_000_000, "{held} bytes");
        // Down among the roofs, where every step tests triangles.
        for above in [160.0, 60.0] {
            let time = |solids: &[Arc<Solid>]| {
                let earth = earth(solids);
                let at = State { pos: at(lat, lon, above), ..start };
                let began = std::time::Instant::now();
                let end = (0..2000).fold(at, |s, _| State { damage: Default::default(), crashed: false, ..step(&ac, &earth, &s, &t.controls, DT) });
                assert!(end.pos.is_finite());
                began.elapsed().as_secs_f64() / 2000.0 * 1e6
            };
            let best = |solids: &[Arc<Solid>]| (0..5).map(|_| time(solids)).fold(f64::INFINITY, f64::min);
            // A camera to the side of it, and one on the ground 300 m away.
            let (aim, back, eye) = (at(lat, lon, above), at(lat, lon + 1.3e-4, above + 3.0), at(lat, lon + 3.4e-3, 1.7));
            let began = std::time::Instant::now();
            let sum: f64 = (0..2000).map(|_| std::hint::black_box(sim::sight::room(&solids, aim, back))).sum();
            let chase = began.elapsed().as_secs_f64() / 2000.0 * 1e6;
            let began = std::time::Instant::now();
            let seen = (0..2000).filter(|_| std::hint::black_box(sim::sight::within(&solids, eye) || sim::sight::is_free(&solids, eye, aim))).count();
            println!("  {above} m: the chase camera takes {chase:.1} µs ({:.1} m), the ground observer {:.1} µs ({seen})", sum / 2000.0, began.elapsed().as_secs_f64() / 2000.0 * 1e6);
            println!("  {above} m: a step takes {:.1} µs, and {:.1} µs without solids", best(&solids), best(&[]));
        }
    }
}

/// A wreck slides on among the parked aircraft of a small airport, with the
/// chase camera behind it.
#[test]
fn a_wreck_among_parked_aircraft_costs_little() {
    let _alone = alone();
    let ac = flightlab::load("assets/aircraft/pc21/flight.json");
    let mut site = Site::open();
    let survey = json("assets/landmarks/light_aircraft.survey.json");
    let parked: Vec<&serde_json::Value> = survey.as_array().unwrap().iter().filter(|a| (a["lat"].as_f64().unwrap() - 37.461).abs() < 0.01 && (a["lon"].as_f64().unwrap() + 122.115).abs() < 0.01).collect();
    assert!(parked.len() > 100);
    let t = trim(&ac, &Earth::SMOOTH, &Problem::level(100.0, 60.0));
    let mut costs = Vec::new();
    for one in parked.iter().step_by(parked.len() / 8) {
        let [lat, lon, ground] = ["lat", "lon", "ground"].map(|key| one[key].as_f64().unwrap());
        let level = |_: f64, _: f64| ground;
        let start = placed(&t, to_ecef(Geodetic::from_degrees(lat, lon, ground + 2.0)), 4.7);
        let start = State { pos: start.pos - start.vel * 0.3, vel: start.vel * 0.8, gear: 1.0, ..start };
        let solids = site.near(&Course::of(&start));
        let run = |solids: &[Arc<Solid>]| {
            let earth = Earth { ground: &level, sea_level: &level, solids, ..Earth::SMOOTH };
            let (mut s, mut steps) = (start, Vec::new());
            for _ in 0..(3.0 / DT) as usize {
                let began = std::time::Instant::now();
                s = step(&ac, &earth, &s, &t.controls, DT);
                steps.push(began.elapsed().as_secs_f64() * 1e6);
            }
            let back = s.pos + s.att * DVec3::new(-14.0, 0.0, -3.0);
            let began = std::time::Instant::now();
            let room: f64 = (0..200).map(|_| std::hint::black_box(sim::sight::room(solids, s.pos, back))).sum();
            (steps.iter().sum::<f64>() / steps.len() as f64, began.elapsed().as_secs_f64() / 200.0 * 1e6, room / 200.0, s)
        };
        let ((mean, camera, room, end), (free, ..)) = (run(&solids), run(&[]));
        let triangles: usize = solids.iter().map(|s| s.shape.triangles()).sum();
        println!("{} solids, {triangles} triangles: a step takes {mean:.1} µs, {free:.1} µs without them; the camera {camera:.1} µs ({room:.1} m); crashed {}", solids.len(), end.crashed);
        costs.push(mean - free);
    }
    let worst = costs.iter().copied().fold(0.0, f64::max);
    println!("the worst is {worst:.1} µs a step");
    // Four steps a frame: all of the shape for each point takes 30 ms a step.
    assert!(worst < 5000.0, "{worst} µs");
}

/// The files of a building come while an aircraft is inside it, as they can
/// after a start: it flies out through the wall whole. The building counts
/// once the aircraft is out.
#[test]
fn a_building_that_comes_round_an_aircraft_does_not_break_it() {
    let _alone = alone();
    let ac = flightlab::load("assets/aircraft/c172sp/flight.json");
    let speed = 60.0;
    let t = trim(&ac, &Earth::SMOOTH, &Problem::level(50.0, speed));
    let mut site = Site::open();
    // Westward over Market Street's towers, 90 m over the sea.
    let start = |k: i32| {
        let (lat, lon) = moved(37.7915, -122.3990, 15.0 * f64::from(k / 40 - 10), 15.0 * f64::from(k % 40 - 20));
        placed(&t, at(lat, lon, 90.0), -std::f64::consts::FRAC_PI_2)
    };
    let near = site.near(&Course::of(&start(420)));
    let within = |s: &State| near.iter().any(|solid| sim::solid::is_within(&ac, solid, s));
    let touches = |s: &State| near.iter().any(|solid| solid.meets(&[s.pos], ac.skeleton.reach));
    let inside: Vec<State> = (0..800).map(start).filter(|s| within(s) && !touches(s)).collect();
    println!("{} of 800 places are inside a building and clear of its walls", inside.len());
    assert!(inside.len() > 5);
    // Which fly out through the wall, the solids listed as the game lists them.
    let flown = laps::parallel::map_singly(&inside, |_, &from| {
        let mut world = site.world.clone();
        world.start();
        let (mut s, mut out) = (from, false);
        for _ in 0..1500 {
            world.enter(|solid| sim::solid::is_within(&ac, solid, &s));
            let solids = world.solids();
            s = step(&ac, &earth(&solids), &s, &t.controls, DT);
            if solids.len() == near.len() {
                out = true;
                break;
            }
            // The next building, of another file.
            if !s.damage.is_whole() {
                assert!(!solids.is_empty());
                break;
            }
        }
        // Held all the time, the same walls end the flight.
        let mut held = std::iter::successors(Some(from), |s| Some(step(&ac, &earth(&near), s, &t.controls, DT))).take(1500);
        assert!(held.any(|s| !s.damage.is_whole()));
        out
    });
    let out = flown.iter().filter(|out| **out).count();
    println!("{out} of them flew out whole");
    assert!(2 * out > inside.len());
}
