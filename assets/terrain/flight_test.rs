//! Scripted flights over the built terrain.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs;

use sim::geodesy;
use sim::{Aircraft, Controls, DT, Earth, Geodetic, State, Telemetry, step, telemetry};
use terrain::{Geoid, TileId, Tiles};

fn aircraft() -> Aircraft {
    Aircraft::from_json(&fs::read_to_string("assets/aircraft/c172sp/flight.json").unwrap()).unwrap()
}

/// The world as built: every tile is there to be read when a flight gets
/// to it.
struct World {
    geoid: Geoid,
    tiles: RefCell<Tiles>,
    /// The finest cells of the index whose tiles are all loaded: the
    /// index is asked for a point's tiles once for each.
    whole: RefCell<HashSet<TileId>>,
}

impl World {
    fn open() -> World {
        World {
            geoid: Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap(),
            tiles: RefCell::new(Tiles::new(built::index().clone())),
            whole: RefCell::default(),
        }
    }

    /// Ground height above the ellipsoid at a point in radians, loading
    /// whatever tiles it takes to know it in full detail.
    fn ground(&self, lat: f64, lon: f64) -> f64 {
        let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
        let mut tiles = self.tiles.borrow_mut();
        if self.whole.borrow_mut().insert(TileId::containing(tiles.index.deepest(), lat, lon)) {
            for id in tiles.chain(lat, lon) {
                if !tiles.is_loaded(id) {
                    let path = tiles.index.locate(id).unwrap();
                    tiles.insert(terrain::decode(&fs::read(&path).unwrap()).unwrap());
                }
            }
        }
        tiles.height(lat, lon).unwrap()
    }

    fn sea_level(&self, lat: f64, lon: f64) -> f64 {
        self.geoid.height(lat.to_degrees(), lon.to_degrees())
    }

    /// Runs `f` with this world as the simulation's earth.
    fn with_earth<R>(&self, f: impl FnOnce(&Earth) -> R) -> R {
        let ground = |lat: f64, lon: f64| self.ground(lat, lon);
        let sea_level = |lat: f64, lon: f64| self.sea_level(lat, lon);
        f(&Earth {
            ground: &ground,
            sea_level: &sea_level,
            weather: sim::atmosphere::Weather::STANDARD,
            ..Earth::SMOOTH
        })
    }
}

/// Flies for `duration` seconds and returns the telemetry once a second.
fn fly(
    ac: &Aircraft,
    earth: &Earth,
    start: State,
    duration: f64,
    mut pilot: impl FnMut(&State, &Telemetry) -> Controls,
) -> (State, Vec<Telemetry>) {
    let steps = (duration / DT).round() as usize;
    let per_second = (1.0 / DT).round() as usize;
    let mut trace = Vec::new();
    let mut s = start;
    for i in 0..steps {
        let t = telemetry(ac, earth, &s);
        if i % per_second == 0 {
            trace.push(t);
        }
        s = step(ac, earth, &s, &pilot(&s, &t), DT);
    }
    (s, trace)
}

/// Distance over the ground between two states, m.
fn moved(from: &State, to: &State) -> f64 {
    let ned = geodesy::local(from.pos).frame.conjugate() * (to.pos - from.pos);
    ned.truncate().length()
}

const BRAKES: Controls = Controls {
    pitch: 0.0,
    roll: 0.0,
    yaw: 0.0,
    throttle: 0.0,
    brake: 1.0,
    trim: 0.0,
    flaps: 0.0,
    cutoff: false,
    shut: [false; sim::jet::MAX_JETS],
    gear: 0.0,
    airbrake: 0.0,
    spoilers_armed: false,
    autobrake: 0,
    reverse: 0.0,
    roll_trim: 0.0,
    yaw_trim: 0.0,
    damper_off: false,
    by_position: false,
    governor_off: false,
    grip: None,
};

#[test]
fn stands_on_the_runway_at_palo_alto() {
    let ac = aircraft();
    World::open().with_earth(|earth| {
        let (lat, lon) = (37.4611f64.to_radians(), -122.1150f64.to_radians());
        let start = State::parked(&ac, earth, lat, lon, 5.55);
        let (end, _) = fly(&ac, earth, start, 20.0, |_, _| BRAKES);
        let t = telemetry(&ac, earth, &end);

        assert!(t.on_ground && !end.crashed);
        assert!(moved(&start, &end) < 0.1, "drifted {} m", moved(&start, &end));
        // The field is a couple of metres above sea level, 30 m below the
        // ellipsoid.
        assert!((0.0..5.0).contains(&t.altitude), "{} m above sea level", t.altitude);
        assert!((0.5..1.5).contains(&t.height), "{} m above the ground", t.height);
        let above_ellipsoid = geodesy::from_ecef(end.pos).height;
        assert!((-33.0..-27.0).contains(&above_ellipsoid), "{above_ellipsoid} m above the ellipsoid");
    });
}

#[test]
fn takes_off_from_livermore() {
    let ac = aircraft();
    World::open().with_earth(|earth| {
        // Runway 25R, from its eastern end.
        let (lat, lon) = (37.6940f64.to_radians(), -121.8070f64.to_radians());
        let heading = 255f64.to_radians();
        let start = State::parked(&ac, earth, lat, lon, heading);
        let field = telemetry(&ac, earth, &start).altitude;
        assert!((110.0..130.0).contains(&field), "Livermore is at {field} m");

        let mut straight = flightlab::Straight::new(&Controls::default(), heading);
        let pilot = |s: &State, t: &Telemetry| {
            let pitch = if t.ias < 28.0 {
                0.0
            } else {
                let target = if t.on_ground { 6f64 } else { 8f64 }.to_radians();
                (4.0 * (target - t.pitch) - 1.5 * s.omega.y).clamp(-1.0, 1.0)
            };
            let (roll, yaw) = straight.fly(s, t);
            let off = (heading - t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            let (roll, yaw) =
                if t.on_ground { (0.0, (3.0 * off - 1.5 * s.omega.z).clamp(-1.0, 1.0)) } else { (roll, yaw) };
            Controls { throttle: 1.0, pitch, roll, yaw, ..Controls::held() }
        };
        let (end, trace) = fly(&ac, earth, start, 60.0, pilot);
        let t = telemetry(&ac, earth, &end);

        assert!(!end.crashed);
        let liftoff = trace.iter().position(|t| !t.on_ground).expect("never left the ground");
        assert!(liftoff < 35, "took {liftoff} s to lift off");
        assert!(t.altitude > field + 80.0, "only climbed to {} m", t.altitude);
        assert!(t.height > 60.0, "{} m above the ground", t.height);
    });
}

#[test]
fn holds_on_a_slope_with_brakes_and_rolls_without() {
    let ac = aircraft();
    World::open().with_earth(|earth| {
        // The steepest way uphill from a point, and how steep it is there.
        let steepest = |lat: f64, lon: f64| {
            // Measured between where the nose wheel and the main wheels
            // stand, so that it is the slope the aircraft sits on.
            let rise = |heading: f64, ahead: f64, behind: f64| {
                let here = geodesy::local(geodesy::to_ecef(Geodetic { lat, lon, height: 0.0 }));
                let at = |along: f64| {
                    let p = here.offset(glam::DVec3::new(along * heading.cos(), along * heading.sin(), 0.0));
                    (earth.ground)(p.lat, p.lon)
                };
                (at(ahead) - at(-behind)) / (ahead + behind)
            };
            let (heading, slope) = (0..36)
                .map(|n| (n as f64 * 10.0).to_radians())
                .map(|heading| (heading, rise(heading, 1.3, 0.35)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            // And how far the ground falls over the 10 m behind it, which
            // the aircraft rolls back over: the ground is drawn as flat
            // triangles 10 m across, and the slope under the wheels alone
            // may be one facet's.
            (heading, slope, rise(heading, 0.0, 10.0))
        };
        // A moderate hillside somewhere in the Diablo foothills.
        let (lat, lon, uphill, slope) = (0..400)
            .map(|n| (37.80f64.to_radians(), (-121.99 + n as f64 * 0.0005).to_radians()))
            .map(|(lat, lon)| {
                let (uphill, slope, behind) = steepest(lat, lon);
                (lat, lon, uphill, slope, behind)
            })
            .find(|&(_, _, _, slope, behind)| (0.08..0.12).contains(&slope) && (0.06..0.12).contains(&behind))
            .map(|(lat, lon, uphill, slope, _)| (lat, lon, uphill, slope))
            .expect("no moderate slope along the line");

        let start = State::parked(&ac, earth, lat, lon, uphill);
        let (held, _) = fly(&ac, earth, start, 20.0, |_, _| BRAKES);
        let t = telemetry(&ac, earth, &held);
        assert!(!held.crashed && t.on_ground);
        assert!(moved(&start, &held) < 0.5, "slid {} m on the brakes", moved(&start, &held));
        // Standing nose up the slope as it does on the level, and a little more: holding itself on
        // the brakes shifts weight off the nose wheel onto the mains.
        let extra = t.pitch - slope.atan() - telemetry(&ac, earth, &start).pitch;
        assert!((0.0..0.06).contains(&extra), "pitch {} on a slope of {slope}", t.pitch);

        // Brakes off, it rolls backwards down the hill.
        let (rolled, _) = fly(&ac, earth, held, 10.0, |_, _| Controls::default());
        assert!(!rolled.crashed);
        assert!(moved(&held, &rolled) > 5.0, "rolled only {} m", moved(&held, &rolled));
        let lower = telemetry(&ac, earth, &held).altitude - telemetry(&ac, earth, &rolled).altitude;
        assert!(lower > 0.3, "ended {lower} m lower");
    });
}

#[test]
fn flies_into_mount_diablo() {
    let ac = aircraft();
    let world = World::open();
    world.with_earth(|earth| {
        // Level at 900 m above sea level, 8 km west of the summit and
        // heading for it; the summit is at 1173 m.
        let start = Geodetic::from_degrees(37.8816, -122.005, 0.0);
        let height = 900.0 + (earth.sea_level)(start.lat, start.lon);
        let start = State::at(Geodetic { height, ..start }, 90f64.to_radians(), 50.0);
        // Trimmed for level flight at this speed, a pilot keeping the
        // wings level and the heading.
        let trimmed = flightlab::trim::trim(&ac, &Earth::SMOOTH, &flightlab::trim::Problem::level(900.0, 50.0));
        let start = State { pos: start.pos, vel: start.att * (trimmed.state.att.conjugate() * trimmed.state.vel), att: start.att, ..trimmed.state };
        let cruise = |earth_heading: f64| {
            let mut straight = flightlab::Straight::new(&trimmed.controls, earth_heading);
            move |s: &State, t: &Telemetry| {
                let (roll, yaw) = straight.fly(s, t);
                Controls { roll, yaw, ..trimmed.controls }
            }
        };
        let (end, trace) = fly(&ac, earth, start, 240.0, cruise(90f64.to_radians()));
        assert!(end.crashed, "flew through the mountain");
        let last = trace.last().unwrap();
        assert!(last.altitude > 600.0, "came down at {} m", last.altitude);
        // The ground rose to meet it: it was well clear to begin with.
        assert!(trace[0].height > 500.0, "started {} m above the ground", trace[0].height);

        // The same flight with no terrain carries on.
        let sea_level = |lat: f64, lon: f64| world.sea_level(lat, lon);
        let bare = Earth {
            ground: &sea_level,
            sea_level: &sea_level,
            weather: sim::atmosphere::Weather::STANDARD,
            ..Earth::SMOOTH
        };
        let (end, _) = fly(&ac, &bare, start, 240.0, cruise(90f64.to_radians()));
        assert!(!end.crashed);
    });
}

/// A wind of 20 kt from the west rises before Mount Diablo and sinks
/// behind it, and a crest there shelters a place in its lee.
#[test]
fn the_wind_rises_before_mount_diablo_and_sinks_behind_it() {
    let world = World::open();
    world.with_earth(|earth| {
        let wind = sim::atmosphere::Weather::wind_from(270f64.to_radians(), 10.0);
        let weather = sim::atmosphere::Weather { wind, turbulence: sim::atmosphere::Turbulence::Off, ..earth.weather };
        let earth = Earth { weather, utc: Some(0.0), ..*earth };
        let there = |lon: f64, above: f64| {
            let place = Geodetic::from_degrees(37.8816, lon, 0.0);
            let height = (earth.ground)(place.lat, place.lon) + above;
            let local = geodesy::local(geodesy::to_ecef(Geodetic { height, ..place }));
            // Up, m/s.
            let up = -(local.frame.conjugate() * earth.wind(geodesy::to_ecef(local.geodetic))).z;
            (up, sim::wind::Slow::at(&earth, &local).wake)
        };
        let lons = |from: f64| (0..20).map(move |i| from + 0.001 * f64::from(i));
        let mean = |from: f64| lons(from).map(|lon| there(lon, 150.0).0).sum::<f64>() / 20.0;
        let (before, behind) = (mean(-121.936), mean(-121.912));
        println!("{before:.2} m/s before the summit, {behind:.2} m/s behind it");
        assert!(before > 1.0 && behind < -1.0, "{before} m/s before, {behind} m/s behind");
        assert!(lons(-121.912).any(|lon| there(lon, 30.0).1 > 0.5), "no wake in the lee");
        // Over the flat land of the Central Valley it stays level.
        let flat = there(-121.45, 150.0);
        assert!(flat.0.abs() < 0.2 && flat.1 == 0.0, "{flat:?}");
    });
}
