//! The published figures of the 737-800 as flights: see
//! reference/performance.toml for the conditions.
use flightlab::fitting::Check;
use flightlab::measure;
use flightlab::reference::Reference;
use flightlab::trim::{self, Problem, Steady, Trimmed, trim};
use flightlab::{Day, FOOT, KNOT};
use sim::atmosphere::{G0, SEA_LEVEL_DENSITY};
use sim::{Aircraft, Earth, Part, State, powerplant};

/// The flap lever's place for a setting in degrees.
pub fn flap(ac: &Aircraft, name: &str) -> f64 {
    ac.flap_positions().iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("flaps {name}")).1
}

/// A standard day with the ground out of the way.
pub fn aloft() -> Day {
    Day { elevation: -1000.0, ..Day::STANDARD }
}

/// The lift coefficient and the moment coefficient about the centre of
/// gravity at an angle of attack of the body, deg, with the flow settled.
pub fn settled(ac: &Aircraft, flap: f64, degrees: f64) -> measure::Coefficients {
    aloft().earth(|earth| {
        let level = Problem::level(1500.0, 120.0 * KNOT);
        let p = Problem { flap, tab: 0.3, stick_free: false, ..level };
        let x = Steady { alpha: degrees.to_radians(), throttle: 0.0, ..level.start };
        let c = trim::controls(&p, &x);
        let s = trim::state(&p, &x, &State::at(flightlab::site(), 0.0, 60.0));
        let s = trim::settle(ac, earth, s, &c, 400);
        measure::coefficients(ac, earth, &s, &c).0
    })
}

/// The lift coefficient of the complete aircraft at an angle of attack of
/// the body, deg.
pub fn lift(ac: &Aircraft, flap: f64, degrees: f64) -> f64 {
    settled(ac, flap, degrees).lift
}

/// The greatest of a figure over the angles of attack, and its angle, deg.
fn greatest(of: impl Fn(f64) -> f64) -> (f64, f64) {
    (24..50).map(|i| 0.5 * i as f64).map(|a| (of(a), a)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
}

/// The greatest lift coefficient, and its angle of attack, deg.
pub fn greatest_lift(ac: &Aircraft, flap: f64) -> (f64, f64) {
    greatest(|a| lift(ac, flap, a))
}

/// The stall speed at one g (14 CFR 25.103), m/s: from the greatest steady
/// lift, less what the tail gives up to hold the aircraft there.
pub fn stall(ac: &Aircraft, flap: f64) -> f64 {
    let tail = ac.strips.iter().filter(|s| matches!(s.part, Part::LeftTail | Part::RightTail));
    let arm = -tail.map(|s| s.at.x).fold(0.0, f64::min);
    let (most, _) = greatest(|a| {
        let c = settled(ac, flap, a);
        c.lift + c.pitch * ac.chord / arm
    });
    (2.0 * ac.mass * G0 / (SEA_LEVEL_DENSITY * ac.wing_area * most)).sqrt()
}

/// A trim with a path angle or a throttle and any flaps.
pub fn steady(ac: &Aircraft, earth: &Earth, p: Problem, flap: f64) -> Option<Trimmed> {
    [0.05, 0.1, 0.0, 0.15, 0.2].into_iter().find_map(|alpha| {
        let t = trim(ac, earth, &Problem { flap, start: Steady { alpha, ..p.start }, ..p });
        t.converged.then_some(t)
    })
}

/// The first jet's speed over its rated one.
fn n1(t: &Trimmed) -> f64 {
    100.0 * t.state.jets[0].speed
}

pub fn checks(r: &Reference) -> Vec<Check> {
    let mut checks = Vec::new();

    for row in r.table("stall").rows() {
        let [setting, weight, vref] = ["flap", "weight_kg", "vref_kias"].map(|c| row.get(c));
        checks.push(Check::new(format!("VREF, flaps {setting}, {weight} kg"), "KIAS", vref, 0.03 * vref, true, move |ac, _| {
            let ac = ac.loaded(weight, 0.0);
            Some(1.23 * stall(&ac, flap(&ac, &format!("{setting}"))) / KNOT)
        }));
    }

    // Up to the greatest lift. How fast the lift falls after it is not in the fit.
    let curve = r.table("lift");
    let (angle, before) = (curve.condition("greatest_deg"), curve.condition("before_deg"));
    let part = curve.row(&[("alpha_deg", before)]).get("of_greatest");
    checks.push(Check::new("angle of the greatest lift, flaps 40", "deg", angle, 2.0, true, |ac, _| Some(greatest_lift(ac, 1.0).1)));
    checks.push(Check::new(format!("lift at {before} deg of the greatest, flaps 40"), "", part, 0.05, true, move |ac, _| {
        Some(lift(ac, 1.0, before) / greatest_lift(ac, 1.0).0)
    }));

    let cruise = r.table("cruise");
    let (h, tas) = (cruise.condition("altitude_ft") * FOOT, cruise.condition("ktas") * KNOT);
    for row in cruise.rows() {
        let [weight, used] = ["weight_kg", "kg_per_nmi"].map(|c| row.get(c));
        // The differences of the ranges are read to about 6%.
        checks.push(Check::new(format!("cruise, {weight} kg"), "kg/nmi", used, 0.08 * used, true, move |ac, _| {
            let ac = ac.loaded(weight, 0.0);
            aloft().earth(|earth| {
                let t = steady(&ac, earth, Problem::level(h, tas), 0.0)?;
                Some(powerplant(&ac, earth, &t.state, &t.controls).fuel_flow / tas * 1852.0)
            })
        }));
    }

    let v = |k: &str| r.value("flight", k);
    let weight = v("weight_kg");
    let (speed, rate) = (v("approach_kias") * KNOT, v("approach_ft_min") * FOOT / 60.0);
    let approach = move |ac: &Aircraft, of: &dyn Fn(&Trimmed) -> f64| {
        let ac = ac.loaded(weight, 0.0);
        aloft().earth(|earth| {
            let h = 350.0;
            let tas = measure::true_airspeed(speed, h, earth);
            let level = Problem::level(h, tas);
            let p = Problem { start: Steady { gamma: (rate / tas).asin(), ..level.start }, ..level };
            Some(of(&steady(&ac, earth, p, flap(&ac, "30"))?))
        })
    };
    checks.push(Check::new("approach, flaps 30, N1", "%", v("approach_n1"), 4.0, true, move |ac, _| approach(ac, &n1)));
    checks.push(Check::new("approach, flaps 30, pitch", "deg", v("approach_pitch_deg"), 1.5, true, move |ac, _| {
        approach(ac, &|t| (t.steady.alpha + t.steady.gamma).to_degrees())
    }));

    // The gear is up in the recorder's climb and down in a trim with flaps:
    // the drag of the gear is taken out.
    let kias = v("climb_kias");
    checks.push(Check::new("go-around, flaps 15, thrust less drag", "g", v("climb_accel_g"), 0.03, true, move |ac, _| {
        let ac = ac.loaded(weight, 0.0);
        aloft().earth(|earth| {
            let h = 700.0;
            let mut up = ac.clone();
            up.bodies.iter_mut().filter(|b| b.retracts).for_each(|b| b.drag = Default::default());
            let p = Problem::at_throttle(h, measure::true_airspeed(kias * KNOT, h, earth), 1.0);
            let t = steady(&up, earth, Problem { start: Steady { gamma: 0.2, ..p.start }, ..p }, flap(&ac, "15"))?;
            Some(t.steady.gamma.sin())
        })
    }));
    checks
}

