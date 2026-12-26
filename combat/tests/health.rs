//! How the player's aircraft heals from the enemies' rounds.

use combat::health::{HEALS, WAITS};
use combat::{Combat, Flown, Wound};
use sim::damage::{Damage, Part};
use sim::{Aircraft, DT, Earth, State};

mod common;
use common::{FRAME, aircraft};

const EARTH: Earth = Earth { loads_break: true, ..Earth::SMOOTH };

/// A round in peace, and a pilot in the player's place who flies a circle.
struct Flight<'a> {
    ac: &'a Aircraft,
    round: Combat,
    pilot: combat::enemy::Enemy,
}

fn begin(ac: &Aircraft) -> Flight<'_> {
    let place = combat::field::Place { lat: 0.65, lon: -2.13, heading: 1.0 };
    let round = Combat { peace: true, ..combat::begin(ac, &EARTH, &place) };
    let start = combat::field::start(ac, &EARTH, &place);
    // Far from all others.
    let at = sim::geodesy::Geodetic { height: 3000.0, ..start.at };
    let middle = sim::geodesy::to_ecef(at);
    let post = combat::enemy::Post { at: middle, radius: 2500.0, right: true };
    let pilot = combat::enemy::start(ac, 0, at, start.heading, start.speed, post, 0.5);
    Flight { ac, round, pilot }
}

impl Flight<'_> {
    /// A frame further on, hit by `wounds`.
    fn frame(&mut self, wounds: &[Wound]) -> State {
        let before = self.pilot.state;
        let nobody = combat::enemy::Player { pos: before.pos, vel: before.vel, acc: glam::DVec3::ZERO, att: before.att, flies: false, game: false, hunted: true, utc: None, air: None, light: combat::look::Light::default() };
        (0..FRAME as u64).for_each(|i| self.pilot = self.pilot.advance(self.ac, &EARTH, &nobody, &[], self.round.place, self.round.steps + i));
        let c = combat::tick(self.round.clone(), self.ac, &EARTH, Flown { before: &before, after: &self.pilot.state }, false, FRAME);
        let hurt = c.hurt + wounds.len() as f64 * 0.05;
        let (round, state) = combat::suffered(Combat { wounds: wounds.to_vec(), hurt, ..c }, self.ac, &self.pilot.state);
        (self.round, self.pilot.state) = (round, state);
        state
    }

    fn until(&mut self, time: f64) -> State {
        while self.round.time() < time {
            self.frame(&[]);
        }
        self.pilot.state
    }
}

fn wound(part: Part, worn: f64) -> Wound {
    Wound { part, worn, fire: None }
}

/// Hits all over, a tank on fire and a wing tip with its aileron shot off:
/// `WAITS` after the last hit it begins, a hit starts the wait again, and
/// `HEALS` later the aircraft is whole. Nothing of it upsets the flight.
#[test]
fn an_aircraft_heals_and_flies_on() {
    for id in ["f4u", "t38a", "bf109"] {
        let ac = aircraft(id);
        let mut f = begin(&ac);
        f.until(8.0);
        let mut hits: Vec<Wound> = [Part::LeftWing, Part::Elevator, Part::Engine1, Part::Fuselage, Part::Tank1].map(|p| wound(p, 0.4)).to_vec();
        hits.extend([wound(Part::LeftTip, 2.0), wound(Part::LeftAileron, 2.0), wound(Part::Rudder, 2.0)]);
        hits[4].fire = Some(Part::Tank1);
        let hit = f.frame(&hits);
        assert!(hit.damage.off(Part::LeftTip) && hit.damage.off(Part::LeftAileron) && hit.damage.fire(Part::Tank1) > 0.0);
        let at = f.round.time();
        // A hit late in the wait.
        let burnt = f.until(at + 0.8 * WAITS);
        assert!(burnt.damage.worn(Part::Tank1) > hit.damage.worn(Part::Tank1), "it burns on");
        f.frame(&[wound(Part::Fuselage, 0.1)]);
        let last = f.round.time();
        let hurt = f.round.hurt;
        let waits = f.until(last + 0.95 * WAITS);
        assert!(waits.damage.off(Part::LeftTip) && f.round.hurt == hurt && !f.round.health.heals());

        let (mut was, mut turned, mut jolts, mut pulls, mut seen) = (waits, None, 0.0f64, 0.0f64, 0.0);
        while !f.pilot.state.damage.is_whole() {
            let s = f.frame(&[]);
            // How fast its turns change, and how much that does in a frame.
            let turns = (s.omega - was.omega) / (FRAME as f64 * DT);
            jolts = jolts.max(turned.map_or(0.0, |turned: glam::DVec3| turns.distance(turned)));
            turned = Some(turns);
            pulls = pulls.max((s.load_factor - was.load_factor).abs());
            // What came off is seen to grow, and not to jump.
            let now = if s.damage.off(Part::LeftTip) { 0.0 } else { f.round.health.grown(&s.damage, Part::LeftTip) };
            assert!(now >= seen && now - seen < 0.02, "{seen} to {now}");
            (was, seen) = (s, now);
            assert!(f.round.time() - last < WAITS + HEALS + 1.0, "{:?}", s.damage);
        }
        println!("{id}: whole {:.1} s after the last hit; a frame changes how it turns by {jolts:.2} rad/s^2, and the load by {pulls:.3} g", f.round.time() - last);
        assert!(seen == 1.0 && f.round.health.grows.is_empty() && f.round.time() - last > WAITS + 5.0);
        assert!(jolts < 1.2 && pulls < 0.15, "{jolts} {pulls}");
        assert!(!f.pilot.state.crashed && combat::fights(&ac, &f.pilot.state));
        f.until(last + WAITS + HEALS);
        assert_eq!(f.round.hurt, 0.0);
    }
}

/// What the pilot broke stays broken, and what the rounds did to the same
/// part heals.
#[test]
fn an_overload_does_not_heal() {
    let ac = aircraft("f4u");
    let mut f = begin(&ac);
    let bent = Damage::default().struck(&ac, Part::RightWing, 0.1).struck(&ac, Part::RightFlap, 1.0);
    f.pilot.state.damage = bent;
    f.frame(&[wound(Part::RightWing, 0.2), wound(Part::LeftFlap, 3.0)]);
    let end = f.until(WAITS + HEALS + 2.0);
    assert!((end.damage.worn(Part::RightWing) - 0.1).abs() < 1e-9 && end.damage.gone(Part::RightFlap));
    assert_eq!(end.damage.worn(Part::LeftFlap), 0.0);
    // A new wave heals that too, and evenly.
    f.pilot.state.damage = Damage::default().struck(&ac, Part::RightWing, 0.6);
    f.round.health = f.round.health.clone().eased(&f.pilot.state.damage);
    let mut was = f.pilot.state.damage.worn(Part::RightWing);
    while was > 0.0 {
        let now = f.frame(&[]).damage.worn(Part::RightWing);
        assert!(now < was && was - now < 0.01, "{was} to {now}");
        was = now;
    }
}

/// Rounds alone never take off what the aircraft cannot fly without. It is
/// lost to so many of them in a short time.
#[test]
fn only_concentrated_fire_is_deadly() {
    let ac = aircraft("f4u");
    let mut f = begin(&ac);
    let vital = [Part::LeftWing, Part::RightWing, Part::Elevator, Part::Fin, Part::Propeller, Part::Engine1, Part::Fuselage, Part::LeftTail];
    let hit = f.frame(&vital.map(|p| wound(p, 5.0)));
    assert!(vital.iter().all(|&p| !hit.damage.gone(p)) && combat::fights(&ac, &hit) && !hit.crashed);
    // The same hits, one after the other in time to heal, or together.
    for (every, survives) in [(WAITS + 0.05 * HEALS + 0.2, true), (0.5, false)] {
        let mut f = begin(&ac);
        for n in 0..24 {
            f.until(f64::from(n) * every);
            f.frame(&[wound(Part::Fuselage, 0.1)]);
        }
        f.frame(&[]);
        assert_eq!(!f.pilot.state.crashed, survives, "every {every} s: {}", f.round.hurt);
    }
}

/// The same frames give the same healing, also from a saved round.
#[test]
fn healing_is_repeatable() {
    let ac = aircraft("f4u");
    let mut f = begin(&ac);
    f.frame(&[wound(Part::LeftAileron, 2.0), wound(Part::Tank1, 0.4)]);
    f.until(WAITS + 3.0);
    let saved = serde_json::to_string(&f.round).unwrap();
    let again = Flight { ac: &ac, round: serde_json::from_str(&saved).unwrap(), pilot: f.pilot };
    let (mut a, mut b) = (f, again);
    let until = a.round.time() + 100.0 * FRAME as f64 * DT;
    assert_eq!(a.until(until).damage, b.until(until).damage);
    assert_eq!(a.round.health, b.round.health);
}
