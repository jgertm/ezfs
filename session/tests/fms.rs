//! The FMS, end to end in each aircraft through the page's own frame
//! (`flight::tick_along`, 60 frames a second, hands off): it starts in the
//! air on a path in time and flies it, in still air, in wind, in
//! the living air and in turbulence, and the errors across, in height, in time and in airspeed
//! are held to published tolerances. The paths are made as recordings are:
//! points some seconds apart, heights in steps of 25 ft.
use flightpath::{Path, Point};
use glam::DVec3;
use input::{Inputs, Keys, Tracking};
use session::actions::{change, Action};
use session::flight::{self, Flight};
use sim::atmosphere::{Turbulence, Weather};
use sim::geodesy::{Geodetic, ned_frame, to_ecef};
use sim::{Aircraft, Earth};

const FRAME: f64 = 1.0 / 60.0;
const KNOT: f64 = 1852.0 / 3600.0;
const FOOT: f64 = 0.3048;
const MILE: f64 = 1852.0;

/// What 95% of a flight keeps within, by the reference named:
/// across, "The 95 percent FTE should not exceed 0.25 NM on the FAS of an
/// RNP APCH" (FAA AC 90-105A, A.3.1.2);
const ACROSS: f64 = 0.25 * MILE;
/// in time, "95% compliance with accuracy levels of +/-10 seconds for time
/// of arrival control operations that involve the descent phase" (RTCA
/// SC-227's, as NASA/TM-2020-5005117 has it);
const LATE: f64 = 10.0;
/// in airspeed, "airspeed +/-10 knots" (FAA-S-ACS-11A, AA.VI.B.S8).
const SPEED: f64 = 10.0 * KNOT;
/// And in height all of it: 75 ft in still air and a steady wind (AC
/// 90-105A, B.3.2), and in turbulence 160 ft, the least total error along a
/// vertical path in AC 20-138D, table 6.
const HEIGHT: f64 = 75.0 * FOOT;
const TURBULENT_HEIGHT: f64 = 160.0 * FOOT;
/// What it flies across the path itself, well inside that.
const NEAR: f64 = 30.0;
/// 2026-04-20, 14:00 in Palo Alto.
const START: f64 = 1_776_718_800.0;

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

/// A stretch of a path: seconds, and in them the turn, deg, the climb, ft,
/// and the change of true airspeed, kt.
type Leg = (f64, f64, f64, f64);

/// The points of legs flown from `at` heading `course`, deg, at `knots`
/// through the air of `earth`, in its mean wind, one each `every` seconds.
fn path(at: Geodetic, course: f64, knots: f64, earth: &Earth, legs: &[Leg], every: f64) -> Path {
    const STEP: f64 = 0.1;
    let (mut lat, mut lon, mut height) = (at.lat, at.lon, at.height);
    let (mut course, mut speed, mut t) = (course.to_radians(), knots * KNOT, 0.0);
    let mut points = vec![];
    let mut due = 0.0;
    for &(seconds, turn, climb, faster) in legs {
        let steps = (seconds / STEP).round() as usize;
        for i in 0..steps {
            if t >= due - 1e-6 {
                let height = (height / FOOT / 25.0).round() * 25.0 * FOOT;
                points.push(Point::new(START + t, Geodetic { lat, lon, height }));
                due += every;
            }
            // Turns, climbs and changes of speed begin and end within a
            // few seconds, a climb at a twentieth of a g.
            let ramp = (climb.abs() * FOOT / seconds / 0.5).max(4.0).min(seconds / 2.0);
            let s = (i as f64 + 0.5) * STEP;
            let share = (s / ramp).min((seconds - s) / ramp).min(1.0) * STEP / (seconds - ramp);
            course += turn.to_radians() * share;
            height += climb * FOOT * share;
            speed += faster * KNOT * share;
            let here = to_ecef(Geodetic { lat, lon, height });
            let wind = ned_frame(lat, lon).conjugate() * earth.wind(here);
            let on = sim::geodesy::local(here).offset((DVec3::new(course.cos(), course.sin(), 0.0) * speed + wind) * STEP);
            (lat, lon) = (on.lat, on.lon);
            t += STEP;
        }
    }
    Path::new(points).unwrap()
}

struct Case {
    name: &'static str,
    aircraft: &'static str,
    path: Path,
    /// From, deg, and how strong, kt.
    wind: (f64, f64),
    air: Air,
}

/// The same wind everywhere; the game's living air, whose wind grows and
/// turns with height and which is as rough as that wind and the sun make
/// it; or moderate turbulence, in which a light aircraft meets
/// downdraughts for a minute that all its power does not climb against.
/// Over a plain: the sun stirs little over the sea.
#[derive(Clone, Copy, PartialEq)]
enum Air {
    Steady,
    Living,
    Moderate,
}

/// A second of a flight on a path.
struct Second {
    /// Where the aircraft is from where the path has it then, by the
    /// reference itself and not by the FMS: across, m, up, m; and its time
    /// behind, s; the airspeed over the one asked for, m/s.
    across: f64,
    height: f64,
    late: f64,
    speed: f64,
    bank: f64,
    load: f64,
    throttle: f64,
    /// How far the throttle moved in the second, both ways together.
    moved: f64,
    engaged: bool,
    stalled: bool,
}

fn air(wind: (f64, f64), air: Air) -> Earth<'static> {
    let wind = Weather::wind_from(wind.0.to_radians(), wind.1 * KNOT);
    let turbulence = if air == Air::Moderate { Turbulence::Moderate } else { Turbulence::Auto };
    Earth { weather: Weather { wind, turbulence, ..Weather::STANDARD }, utc: (air != Air::Steady).then_some(START), ground: &|_, _| 5.0, ..Earth::SMOOTH }
}

/// Flies the case from `from` seconds into its path to near its end.
fn fly(case: &Case) -> Vec<Second> {
    let ac = aircraft(case.aircraft);
    let earth = &air(case.wind, case.air);
    let start = flight::begin_on(&ac, earth, &case.path, START + 10.0).expect("a start").solved(&ac, earth);
    let seconds = (case.path.span().1 - START - 30.0) as usize;
    let (keys, tracking) = (Keys::new(), Tracking::default());
    let mut f = start;
    (0..seconds)
        .map(|_| {
            let mut moved = 0.0;
            for _ in 0..60 {
                let before = f.controls.throttle;
                f = flight::tick_along(&ac, earth, Some(&case.path), &f, &Inputs::new(&keys, &tracking), FRAME);
                moved += (f.controls.throttle - before).abs();
            }
            let t = sim::telemetry(&ac, &Earth::SMOOTH, &f.state);
            // The nearest point of the path, looked for by brute force.
            let here = |t: f64| case.path.at(t);
            let away = |t: f64| { let p = here(t).place; to_ecef(Geodetic { height: 0.0, ..p }).distance(to_ecef(Geodetic { lat: sim::geodesy::from_ecef(f.state.pos).lat, lon: sim::geodesy::from_ecef(f.state.pos).lon, height: 0.0 })) };
            let nearest = (-300..=300).map(|i| f.fms.along + i as f64 * 0.05).min_by(|a, b| away(*a).total_cmp(&away(*b))).unwrap();
            let on = here(nearest);
            let ned = ned_frame(on.place.lat, on.place.lon).conjugate() * (f.state.pos - to_ecef(on.place));
            let v = on.velocity;
            Second {
                across: (ned.y * v.x - ned.x * v.y) / v.truncate().length(),
                height: sim::geodesy::from_ecef(f.state.pos).height - on.place.height,
                late: f.utc - nearest,
                speed: f.fms.off.speed,
                bank: t.roll.to_degrees(),
                load: f.state.load_factor,
                throttle: f.controls.throttle,
                moved,
                engaged: f.fms.engaged && f.autopilot.engaged && f.autothrottle.engaged(),
                stalled: t.stalled,
            }
        })
        .collect()
}

/// A circuit in a figure of eight, with a climb, a descent, a change of
/// speed and turns both ways: `scale` seconds for each part.
fn pattern(faster: f64, climb: f64, rate: f64) -> Vec<Leg> {
    let turn = |degrees: f64| (degrees.abs() / rate, degrees, 0.0, 0.0);
    vec![
        (60.0, 0.0, 0.0, 0.0),
        turn(90.0),
        (90.0, 0.0, climb, 0.0),
        (40.0, 0.0, 0.0, 0.0),
        turn(-135.0),
        (60.0, 0.0, 0.0, faster),
        (30.0, 0.0, 0.0, 0.0),
        // A descending turn.
        (180.0 / rate, 180.0, -0.5 * climb, 0.0),
        (60.0, 0.0, -0.5 * climb, -faster),
        turn(-45.0),
        (60.0, 0.0, 0.0, 0.0),
    ]
}

fn cases(of: &[&str]) -> Vec<Case> {
    // Palo Alto, over the date line, over the North Atlantic, and south.
    let at = |lat, lon, feet: f64| Geodetic::from_degrees(lat, lon, feet * FOOT);
    let each: [(&str, [&str; 4], Geodetic, f64, f64, Vec<Leg>); 9] = [
        ("c172sp", ["172 still", "172 wind 20 kt", "172 living air", "172 moderate"], at(37.46, -122.11, 2000.0), 30.0, 95.0, pattern(-15.0, 600.0, 3.0)),
        ("pc21", ["PC-21 still", "PC-21 wind 40 kt", "PC-21 living air", "PC-21 moderate"], at(-17.0, 179.95, 8000.0), 300.0, 220.0, pattern(40.0, 3000.0, 2.0)),
        ("f4u", ["F4U still", "F4U wind 40 kt", "F4U living air", "F4U moderate"], at(9.5, 160.0, 8000.0), 200.0, 200.0, pattern(30.0, 2500.0, 2.0)),
        ("t38a", ["T-38A still", "T-38A wind 40 kt", "T-38A living air", "T-38A moderate"], at(33.9, -117.9, 12_000.0), 80.0, 380.0, pattern(-40.0, 5000.0, 1.5)),
        ("t38a", ["T-38A high, still", "T-38A high, wind 80 kt", "T-38A high, living air", "T-38A high, moderate"], at(70.0, 20.0, 33_000.0), 80.0, 500.0, pattern(20.0, 1500.0, 1.0)),
        ("b738", ["737 still", "737 wind 40 kt", "737 living air", "737 moderate"], at(37.6, -122.4, 8000.0), 280.0, 290.0, pattern(-30.0, 2500.0, 1.5)),
        ("b738", ["737 high, still", "737 high, wind 80 kt", "737 high, living air", "737 high, moderate"], at(-45.0, 170.0, 34_000.0), 200.0, 452.0, pattern(-10.0, 1000.0, 1.0)),
        ("crj7", ["CRJ still", "CRJ wind 40 kt", "CRJ living air", "CRJ moderate"], at(45.5, -73.8, 8000.0), 60.0, 280.0, pattern(-30.0, 2500.0, 1.5)),
        ("crj7", ["CRJ high, still", "CRJ high, wind 80 kt", "CRJ high, living air", "CRJ high, moderate"], at(60.0, -100.0, 34_000.0), 130.0, 447.0, pattern(-10.0, 1000.0, 1.0)),
    ];
    each.into_iter()
        .filter(|(aircraft, ..)| of.contains(aircraft))
        .flat_map(|(aircraft, names, from, course, knots, legs)| {
            let strong = if knots >= 440.0 { 80.0 } else if knots > 150.0 { 40.0 } else { 20.0 };
            let weathers = [((0.0, 0.0), Air::Steady), ((course + 110.0, strong), Air::Steady), ((course + 40.0, 0.5 * strong), Air::Living), ((course + 40.0, 0.5 * strong), Air::Moderate)];
            names.into_iter().zip(weathers).map(|(name, (wind, kind))| Case { name, aircraft, path: path(from, course, knots, &air(wind, kind), &legs, 5.0), wind, air: kind }).collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn it_flies_a_path_by_its_times() {
    by_its_times(&["c172sp", "pc21", "f4u"]);
}

#[test]
fn the_t38_flies_a_path_by_its_times() {
    by_its_times(&["t38a"]);
}

#[test]
fn the_737_flies_a_path_by_its_times() {
    by_its_times(&["b738"]);
}

#[test]
fn the_crj_flies_a_path_by_its_times() {
    by_its_times(&["crj7"]);
}

fn by_its_times(of: &[&str]) {
    let cases = cases(of);
    let flown = laps::parallel::map_singly(&cases, |_, case| fly(case));
    for (case, flown) in cases.iter().zip(&flown) {
        let most = |of: fn(&Second) -> f64| flown.iter().map(|s| of(s).abs()).fold(0.0, f64::max);
        // The value that 95% of the time is under.
        let usual = |of: fn(&Second) -> f64| {
            let mut all: Vec<f64> = flown.iter().map(|s| of(s).abs()).collect();
            all.sort_by(f64::total_cmp);
            all[all.len() * 95 / 100]
        };
        println!(
            "{:<24} across {:5.0} m ({:4.0})  height {:4.0} ft ({:3.0})  late {:4.1} s ({:3.1})  speed {:4.1} kt ({:3.1})  bank {:3.0}  g {:.2}..{:.2}  throttle {:.2}..{:.2} moves {:.3}/s  {}",
            case.name,
            most(|s| s.across), usual(|s| s.across),
            most(|s| s.height) / FOOT, usual(|s| s.height) / FOOT,
            most(|s| s.late), usual(|s| s.late),
            most(|s| s.speed) / KNOT, usual(|s| s.speed) / KNOT,
            most(|s| s.bank),
            flown.iter().map(|s| s.load).fold(9.0, f64::min), flown.iter().map(|s| s.load).fold(0.0, f64::max),
            flown.iter().map(|s| s.throttle).fold(9.0, f64::min), flown.iter().map(|s| s.throttle).fold(0.0, f64::max),
            flown.iter().map(|s| s.moved).sum::<f64>() / flown.len() as f64,
            if flown.iter().all(|s| s.engaged) { "" } else { "LET GO" },
        );
        assert!(flown.iter().all(|s| s.engaged && !s.stalled), "{}: let go", case.name);
        assert!(usual(|s| s.across) < ACROSS && most(|s| s.across) < NEAR, "{}: across", case.name);
        if case.air == Air::Moderate {
            // Back on the path and in time by its end.
            let end = flown.last().unwrap();
            assert!(end.height.abs() < TURBULENT_HEIGHT && end.late.abs() < LATE, "{}: {} m, {} s at the end", case.name, end.height, end.late);
            continue;
        }
        assert!(usual(|s| s.late) < LATE, "{}: late", case.name);
        assert!(usual(|s| s.speed) < SPEED, "{}: speed", case.name);
        assert!(most(|s| s.height) < if case.air == Air::Living { TURBULENT_HEIGHT } else { HEIGHT }, "{}: height", case.name);
        assert!(case.air == Air::Living || flown.iter().all(|s| (0.8..1.45).contains(&s.load)), "{}: load factor", case.name);
    }
}

/// Still air, and level ground at a height above the ellipsoid.
fn over<'a>(ground: &'a dyn Fn(f64, f64) -> f64) -> Earth<'a> {
    Earth { ground, ..Earth::SMOOTH }
}

fn on(ac: &Aircraft, earth: &Earth, path: &Path, f: &Flight, seconds: f64, held: &[&str]) -> Flight {
    let keys: Keys = held.iter().map(|k| k.to_string()).collect();
    let tracking = Tracking::default();
    (0..(seconds / FRAME).round() as usize).fold(*f, |f, _| flight::tick_along(ac, earth, Some(path), &f, &Inputs::new(&keys, &tracking), FRAME))
}

const EACH: [(&str, f64); 4] = [("c172sp", 95.0), ("pc21", 220.0), ("f4u", 200.0), ("t38a", 350.0)];
const AIRLINERS: [(&str, f64); 2] = [("b738", 290.0), ("crj7", 280.0)];

/// The stick takes it over at once, the throttle by itself, and nothing
/// jumps; asked to, it goes back to the path.
#[test]
fn the_pilot_takes_over_and_gives_back() {
    takes_over(&EACH);
}

#[test]
fn the_airliners_takes_over() {
    takes_over(&AIRLINERS);
}

fn takes_over(each: &[(&str, f64)]) {
    laps::parallel::map_singly(each, |_, &(id, knots)| {
        let ac = aircraft(id);
        let earth = &Earth::SMOOTH;
        let path = path(Geodetic::from_degrees(37.0, -122.0, 2000.0), 45.0, knots, &Earth::SMOOTH, &[(120.0, 0.0, 0.0, 0.0), (120.0, 0.0, 300.0, 0.0), (60.0, 90.0, 0.0, 0.0), (400.0, 0.0, 0.0, 0.0)], 5.0);
        let f = flight::begin_on(&ac, earth, &path, START + 10.0).unwrap().solved(&ac, earth);
        assert!(f.fms.engaged && f.autopilot.engaged && f.autothrottle.engaged() && f.utc == START + 10.0);
        let f = on(&ac, earth, &path, &f, 60.0, &[]);
        assert!(f.fms.engaged);

        // The throttle: the autothrottle is off, the rest goes on.
        let alone = on(&ac, earth, &path, &f, FRAME, &["KeyR"]);
        assert!(!alone.autothrottle.engaged() && alone.fms.engaged && alone.autopilot.engaged, "{id}");
        assert!(alone.controls.throttle > f.controls.throttle && alone.controls.throttle < f.controls.throttle + 0.02, "{id}");
        assert!(on(&ac, earth, &path, &alone, 20.0, &[]).fms.engaged, "{id}");

        // The stick: the pilot flies, from the attitude and the trim there.
        let taken = on(&ac, earth, &path, &f, FRAME, &["KeyD"]);
        assert!(!taken.fms.engaged && !taken.autopilot.engaged && taken.autothrottle.engaged(), "{id}");
        assert_eq!((taken.controls.trim, taken.controls.flaps, taken.controls.gear), (f.controls.trim, f.controls.flaps, f.controls.gear), "{id}");
        assert!((taken.controls.throttle - f.controls.throttle).abs() < 0.01, "{id}");
        assert!((taken.state.omega - f.state.omega).length() < 0.03 && (taken.state.load_factor - f.state.load_factor).abs() < 0.05, "{id}");
        let speed = taken.autothrottle.speed;
        let taken = on(&ac, earth, &path, &taken, 0.4, &["KeyD"]);
        let mut taken = on(&ac, earth, &path, &taken, 10.0, &[]);
        assert_eq!(taken.autothrottle.speed, speed, "{id}: the autothrottle holds its speed");
        assert!(taken.fms.engaged == taken.autopilot.engaged && !taken.fms.engaged, "{id}");

        // Given back from a bank, off the path.
        change(&ac, &mut taken, Action::Autopilot, 0);
        let mut taken = on(&ac, earth, &path, &taken, FRAME, &[]);
        (0..3).for_each(|_| change(&ac, &mut taken, Action::Vertical, 1));
        let back = on(&ac, earth, &path, &taken, 250.0, &[]);
        println!("{id}: back on the path {:?}", back.fms.off);
        assert!(back.fms.engaged, "{id}");
        assert!(back.fms.off.across.abs() < NEAR && back.fms.off.height.abs() < HEIGHT && back.fms.off.late.abs() < LATE, "{id}: {:?}", back.fms.off);

        // Another vertical mode ends VNAV alone: NAV goes on along the path.
        let mut nav = f;
        change(&ac, &mut nav, Action::Vertical, -1);
        change(&ac, &mut nav, Action::Vertical, -1);
        change(&ac, &mut nav, Action::Vertical, -1);
        let nav = on(&ac, earth, &path, &nav, 60.0, &[]);
        assert!(nav.fms.engaged && !nav.fms.vertical && !nav.autopilot.levelling && nav.autopilot.changing.is_none(), "{id}");
        assert!(nav.fms.off.across.abs() < NEAR, "{id}: {:?}", nav.fms.off);

        // Another heading is only selected; flown, it ends them both.
        let mut turned = f;
        change(&ac, &mut turned, Action::Heading, 1);
        assert!(on(&ac, earth, &path, &turned, 5.0, &[]).fms.engaged, "{id}");
        change(&ac, &mut turned, Action::Heading, 0);
        let turned = on(&ac, earth, &path, &turned, 5.0, &[]);
        assert!(!turned.fms.engaged && turned.autopilot.engaged && turned.autopilot.path.is_none() && turned.autopilot.heading.is_some(), "{id}");
    });
}

/// A path the aircraft cannot follow: it flies on inside its limits, says
/// how far off it is, and is back when the path is one it can fly.
#[test]
fn it_flies_on_safely_where_it_cannot_follow() {
    cannot_follow(&EACH);
}

#[test]
fn the_airliners_cannot_follow() {
    cannot_follow(&AIRLINERS);
}

fn cannot_follow(each: &[(&str, f64)]) {
    laps::parallel::map_singly(each, |_, &(id, knots)| {
        let ac = aircraft(id);
        // Eight times standard rate, a climb and a dive of 12,000 ft/min
        // through the ground, and twice the speed.
        let legs = [(60.0, 0.0, 0.0, 0.0), (15.0, 360.0, 0.0, 0.0), (30.0, 0.0, 6000.0, 0.0), (20.0, 0.0, 0.0, knots), (60.0, 0.0, -14_000.0, 0.0), (20.0, 0.0, 6000.0, -knots), (400.0, 0.0, 0.0, 0.0)];
        let path = path(Geodetic::from_degrees(-33.0, 151.0, 2000.0), 45.0, knots, &Earth::SMOOTH, &legs, 1.0);
        let ground = |_: f64, _: f64| 0.0;
        let earth = &over(&ground);
        let mut f = flight::begin_on(&ac, earth, &path, START + 10.0).unwrap().solved(&ac, earth);
        let (mut low, mut loads, mut fast, mut bank, mut far, mut beyond) = (f64::MAX, (1.0f64, 1.0f64), 0.0f64, 0.0f64, 0.0f64, [false; 2]);
        for second in 0..550 {
            f = on(&ac, earth, &path, &f, 1.0, &[]);
            let t = sim::telemetry(&ac, earth, &f.state);
            assert!(f.fms.engaged && !f.state.crashed && !t.stalled, "{id}: {second} s: stalled {}, {:?}", t.stalled, f.fms.off);
            low = low.min(t.height);
            loads = (loads.0.min(f.state.load_factor), loads.1.max(f.state.load_factor));
            fast = fast.max(t.strain.speed);
            bank = bank.max(t.roll.abs().to_degrees());
            far = far.max(f.fms.off.height.abs());
            beyond = [beyond[0] | f.fms.beyond.bank, beyond[1] | f.fms.beyond.speed];
        }
        println!("{id}: {low:.0} m above the ground at the least, {:.2}..{:.2} g, {fast:.2} of its speed, {bank:.0} degrees of bank, {far:.0} m off in height; at the end {:?}", loads.0, loads.1, f.fms.off);
        assert!(low > 100.0 * FOOT, "{id}: {low} m");
        assert!(loads.0 > 0.3 && loads.1 < 2.5, "{id}: {loads:?}");
        assert!(fast < 1.0 && bank < 50.0, "{id}: speed {fast}, bank {bank}");
        assert!(far > 200.0 && beyond == [true; 2], "{id}: {beyond:?}");
        assert!(f.fms.off.across.abs() < NEAR && f.fms.off.height.abs() < HEIGHT, "{id}: {:?}", f.fms.off);
    });
}

/// An approach that ends on the ground: slow, with the flaps out and the
/// gear down, and the pilot's from 200 ft.
#[test]
fn it_hands_over_an_approach_at_two_hundred_feet() {
    approaches(&[("c172sp", 90.0, 65.0), ("pc21", 180.0, 105.0), ("f4u", 170.0, 100.0), ("t38a", 280.0, 185.0)]);
}

/// At 5 kt over their reference speeds (`assets/aircraft/*/reference`).
#[test]
fn the_airliners_approach() {
    approaches(&[("b738", 210.0, 146.0), ("crj7", 210.0, 140.0)]);
}

fn approaches(each: &[(&str, f64, f64)]) {
    laps::parallel::map_singly(each, |_, &(id, knots, slow)| {
        let ac = aircraft(id);
        // Three degrees down, 1,900 ft: from the speed over the approach.
        let down = 1900.0 * FOOT / (3f64.to_radians().tan() * slow * KNOT);
        let legs = [(60.0, 0.0, 0.0, 0.0), (90.0, 0.0, 0.0, slow - knots), (60.0, 0.0, 0.0, 0.0), (down, 0.0, -1900.0, 0.0), (30.0, 0.0, 0.0, 0.0)];
        let air = path(Geodetic::from_degrees(37.0, -122.0, 1950.0 * FOOT), 45.0, knots, &Earth::SMOOTH, &legs, 5.0);
        let landed = |p: &Point| Point { on_ground: p.utc > START + 210.0 + down, ..*p };
        let path = Path::new(air.points().iter().map(landed).collect()).unwrap();
        let earth = &Earth::SMOOTH;
        let mut f = flight::begin_on(&ac, earth, &path, START + 10.0).unwrap().solved(&ac, earth);
        assert_eq!(f.controls.flaps, 0.0, "{id}");
        let mut before = f;
        for _ in 0..(300.0 + down) as usize {
            before = f;
            f = on(&ac, earth, &path, &f, 1.0, &[]);
            if !f.fms.engaged { break; }
        }
        let t = sim::telemetry(&ac, earth, &before.state);
        println!("{id}: {:.0} ft, {:.0} kt, flaps {:.2}, gear {:?}, {:?}", t.height / FOOT, t.ias / KNOT, t.flap, t.gear, before.fms.off);
        assert!(!f.fms.engaged && f.autopilot.engaged && f.autothrottle.engaged(), "{id}");
        assert!((180.0..260.0).contains(&(t.height / FOOT)), "{id}: {} ft", t.height / FOOT);
        assert!((t.ias / KNOT - slow).abs() < 10.0 && t.flap > 0.3 && t.gear.is_none_or(|g| g == 0.0), "{id}");
        let on = on(&ac, earth, &path, &f, 60.0, &[]);
        assert!(on.autopilot.engaged && sim::telemetry(&ac, earth, &on.state).height > 100.0 * FOOT, "{id}: goes on level");
    });
}

/// The points of a receiver far away: one in half a minute, heights in
/// steps of 25 ft, and a gap of an hour, joined in the middle. At its end
/// the autopilot holds the height and the heading, and the autothrottle the
/// speed.
#[test]
fn it_flies_few_points_and_a_long_gap_to_the_end() {
    few_points(&EACH);
}

#[test]
fn the_airliners_few_points() {
    few_points(&AIRLINERS);
}

fn few_points(each: &[(&str, f64)]) {
    laps::parallel::map_singly(each, |_, &(id, knots)| {
        let ac = aircraft(id);
        let earth = &Earth::SMOOTH;
        let legs = [(120.0, 0.0, 0.0, 0.0), (180.0, 0.0, 1200.0, 0.0), (60.0, 90.0, 0.0, 0.0), (3600.0, 0.0, 0.0, 0.0), (60.0, -60.0, 0.0, 0.0), (120.0, 0.0, 0.0, 0.0)];
        let full = path(Geodetic::from_degrees(52.0, 179.0, 2000.0), 60.0, knots, &Earth::SMOOTH, &legs, 30.0);
        let gap = START + 420.0..START + 3900.0;
        let stepped = |p: &Point| Point { height: (p.height / (25.0 * FOOT)).round() * 25.0 * FOOT, ..*p };
        let path = Path::new(full.points().iter().filter(|p| !gap.contains(&p.utc)).map(stepped).collect()).unwrap();
        let end = path.span().1;
        // Before the gap, and from in the middle of it to the end.
        for (from, seconds) in [(START + 60.0, 420.0), (START + 3700.0, end - START - 3700.0)] {
            let mut f = flight::begin_on(&ac, earth, &path, from).unwrap().solved(&ac, earth);
            let mut most = [0.0f64; 3];
            for _ in 0..(seconds - 5.0) as usize {
                f = on(&ac, earth, &path, &f, 1.0, &[]);
                assert!(f.fms.engaged, "{id}");
                most = [most[0].max(f.fms.off.across.abs()), most[1].max(f.fms.off.height.abs()), most[2].max(f.fms.off.late.abs())];
            }
            println!("{id}: off at the most {most:.1?} (m, m, s)");
            assert!(most[0] < ACROSS && most[1] < HEIGHT && most[2] < LATE, "{id}: {most:?}");
            if from + seconds >= end {
                let before = sim::telemetry(&ac, earth, &f.state);
                let f = on(&ac, earth, &path, &f, 60.0, &[]);
                let after = sim::telemetry(&ac, earth, &f.state);
                assert!(!f.fms.engaged && f.autopilot.engaged && f.autothrottle.engaged(), "{id}");
                assert!((after.altitude - before.altitude).abs() < HEIGHT && (after.ias - before.ias).abs() < SPEED, "{id}");
            }
        }
    });
}

/// A crash while the FMS flies is not the player's to be shown, and one
/// after a take-over is.
#[test]
fn its_crash_is_not_shown_as_the_players() {
    let ac = aircraft("c172sp");
    let earth = &Earth::SMOOTH;
    let air = path(Geodetic::from_degrees(37.0, -122.0, 600.0), 45.0, 95.0, earth, &[(60.0, 0.0, 0.0, 0.0)], 5.0);
    let flown = flight::begin_on(&ac, earth, &air, START).unwrap().solved(&ac, earth);
    assert!(flown.fms.engaged);
    let shown = |before: &Flight| {
        let crashed = Flight { state: sim::State { crashed: true, ..before.state }, ..*before };
        session::ending::after(&ac, earth, before, &before.state, &crashed, None).wreck.is_some()
    };
    assert!(!shown(&flown));
    assert!(shown(&Flight { fms: Default::default(), ..flown }));
}
