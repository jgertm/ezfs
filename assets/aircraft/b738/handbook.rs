//! The published figures of the 737-800 as flights: see
//! reference/performance.toml for the conditions.
use flightlab::fitting::Check;
use flightlab::measure;
use flightlab::reference::Reference;
use flightlab::transport::{aloft, cruise_checks, flap, greatest_lift, lift, stall, steady};
use flightlab::trim::{Problem, Steady, Trimmed};
use flightlab::{FOOT, KNOT};
use sim::Aircraft;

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

    // The differences of the ranges are read to about 6%.
    checks.extend(cruise_checks(r, 0.08));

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

