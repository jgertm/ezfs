//! The panel of a light helicopter with a piston engine: a row of lamps over
//! vertical speed, airspeed and both tachometers, and heading, altitude and
//! manifold pressure under them; then the fuel. The places are those of the
//! R22's (its handbook, RTR 061, p. 7-21); the faces are our own.
use super::{Color, FACE, Face, GOLD, WHITE, altimeter, climb_dial, dial, disc, heading_card, instrument_mount, pointer, polar, radial};
use render::ui::Frame;
use sim::Telemetry;
use sim::telemetry::Drive;

const GREEN: Color = [0.16, 0.72, 0.34, 1.];
const RED: Color = [0.95, 0.16, 0.12, 1.];
/// Pa in an inch of mercury.
const INCH: f64 = 3386.389;

/// What the dials are marked with, by the aircraft's handbook.
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct Marks {
    /// The green arc of the airspeed, KIAS; the red line is at its end.
    pub airspeed: [f32; 2],
    /// Speeds that rotor and engine pass quickly, %.
    pub avoid: [f32; 2],
    /// The green arc of both tachometers, %, and the rotor's red lines.
    pub turns: [f32; 2],
    pub limits: [f32; 2],
    /// The yellow arc of the manifold pressure, inHg; the red line is at its
    /// end.
    pub manifold: [f32; 2],
    /// What each tank holds, kg, in the order of the loading's.
    pub tanks: [f32; 2],
}

fn arc(f: &mut Frame, x: f32, y: f32, radius: f32, (from, to): (f32, f32), color: Color) {
    let n = ((to - from).abs() / 4.).ceil().max(1.) as i32;
    let at = |i: i32| polar(x, y, radius, from + (to - from) * i as f32 / n as f32);
    for i in 0..n {
        f.line(at(i), at(i + 1), 2.6, color);
    }
}

/// The engine's speed on the left scale and the rotor's on the right one, %.
fn turns(f: &mut Frame, x: f32, y: f32, engine: f32, rotor: f32, m: &Marks) {
    let place = |percent: f32| ((percent - 50.) / 60.).clamp(-0.08, 1.04) * 118.;
    let left = |percent: f32| 211. + place(percent);
    let right = |percent: f32| 149. - place(percent);
    let [low, high] = m.limits;
    let [from, to] = m.turns;
    for (side, bounds) in [(&left as &dyn Fn(f32) -> f32, RED), (&right, GOLD)] {
        for (a, b, color) in [(m.avoid[0], m.avoid[1], GOLD), (low, from, bounds), (from, to, GREEN), (to, high, bounds)] {
            arc(f, x, y, 45.5, (side(a), side(b)), color);
        }
        for percent in (50..=110).step_by(5) {
            let major = percent % 10 == 0;
            radial(f, x, y, side(percent as f32), if major { 39. } else { 41.5 }, 44., if major { 1.4 } else { 0.7 }, WHITE);
            if major {
                let [tx, ty] = polar(x, y, 32., side(percent as f32));
                Face::Dial.centered(f, tx, ty - 3.5, 7., &percent.to_string(), WHITE);
            }
        }
    }
    for percent in m.limits {
        radial(f, x, y, right(percent), 39., 47., 2., RED);
    }
    Face::Dial.centered(f, x, y - 43., 6., "RPM %", WHITE);
    Face::Dial.centered(f, x - 11., y + 33., 7., "E", WHITE);
    Face::Dial.centered(f, x + 11., y + 33., 7., "R", WHITE);
    // A needle for each, from a hub of its own.
    pointer(f, x - 5., y, left(engine), 30.);
    pointer(f, x + 5., y, right(rotor), 30.);
}

/// Inches of mercury in the manifold.
fn manifold(f: &mut Frame, x: f32, y: f32, inches: f32, m: &Marks) {
    let at = |v: f32| -140. + (v.clamp(9., 36.) - 10.) * 280. / 25.;
    for v in 10..=35 {
        let major = v % 5 == 0;
        radial(f, x, y, at(v as f32), if major { 40. } else { 43. }, 46.5, if major { 1.6 } else { 0.7 }, WHITE);
        if major {
            let [tx, ty] = polar(x, y, 32., at(v as f32));
            Face::Dial.centered(f, tx, ty - 4., 8.5, &v.to_string(), WHITE);
        }
    }
    arc(f, x, y, 45.5, (at(m.manifold[0]), at(m.manifold[1])), GOLD);
    radial(f, x, y, at(m.manifold[1]), 39., 47.5, 2.4, RED);
    Face::Dial.centered(f, x, y - 18., 5.5, "MANIFOLD", WHITE);
    Face::Dial.centered(f, x, y + 13., 5.5, "IN HG", WHITE);
    pointer(f, x, y, at(inches), 38.);
}

/// A tank's gauge, from empty at the left to full.
fn tank(f: &mut Frame, x: f32, y: f32, name: &str, share: f32) {
    f.rect(x, y, 92., 24., FACE);
    for n in 0..=4 {
        let at = x + 10. + n as f32 * 18.;
        f.line([at, y + 14.], [at, y + if n % 2 == 0 { 21. } else { 18. }], 1., WHITE);
    }
    Face::Dial.centered(f, x + 10., y + 2., 6., "E", WHITE);
    Face::Dial.centered(f, x + 46., y + 2., 6., name, WHITE);
    Face::Dial.centered(f, x + 82., y + 2., 6., "F", WHITE);
    let at = x + 10. + 72. * share.clamp(0., 1.);
    f.line([at, y + 11.], [at, y + 23.], 2.2, GOLD);
}

/// A lamp and what it is for: dark, or lit.
fn lamp(f: &mut Frame, x: f32, y: f32, name: &str, lit: bool, color: Color) {
    let dark = color.map(|v| v * 0.16);
    disc(f, x, y, 6.6, 0., 0., [[0.10, 0.105, 0.105, 1.]; 2]);
    let glass = if lit { color } else { [dark[0], dark[1], dark[2], 1.] };
    disc(f, x, y, 5.2, 0., 0., [glass; 2]);
    for (line, word) in name.split(' ').enumerate() {
        Face::Dial.centered(f, x, y + 6.6 + 6.4 * line as f32, 4.4, word, if lit { color } else { [0.5, 0.52, 0.5, 1.] });
    }
}

pub(super) fn draw(f: &mut Frame, t: &Telemetry, drive: &Drive, m: &Marks) {
    let rows = [82., 190.];
    // The panel itself, rounded over the lamps.
    let mut outline: Vec<[f32; 2]> = (0..=16).map(|i| 180. + i as f32 * 11.25).map(|a| [168. - 170. * a.to_radians().cos(), 34. - 34. * (-a.to_radians().sin()).max(0.).sqrt()]).map(|[x, y]| [336. - x, y]).collect();
    outline.extend([[338., 330.], [-2., 330.]]);
    f.polygon(&outline, [0.045, 0.048, 0.050, 1.]);

    let amber = GOLD;
    let lamps = [
        ("CLUTCH", false, amber),
        ("MR TEMP", false, amber),
        ("MR CHIP", false, amber),
        ("STARTER", drive.starter, amber),
        ("TR CHIP", false, amber),
        ("LOW FUEL", t.fuel_low, amber),
        ("LOW RPM", drive.low, RED),
        ("ALT", drive.stopped, RED),
        ("OIL", drive.stopped, RED),
        ("GOV OFF", drive.ungoverned, amber),
        ("FULL", drive.full, amber),
    ];
    for (i, (name, lit, color)) in lamps.into_iter().enumerate() {
        let across = i as f32 - 5.;
        lamp(f, 168. + across * 26.5, 9. + across * across * 0.2, name, lit, color);
    }

    for y in rows {
        for x in [60., 168., 276.] {
            disc(f, x, y, 52., 0., 0., [FACE; 2]);
        }
    }
    let [top, low] = rows;
    climb_dial(f, 60., top, t.vertical_speed, (4, 5, "100 FPM", 2.), 31.);

    let knots = (t.ias * 1.943844) as f32;
    let speed = |v: f32| -160. + v / 130. * 320.;
    dial(f, 168., top, -160., 320., 130., 13, knots.clamp(0., 130.), "KNOTS");
    let [slow, fast] = m.airspeed;
    arc(f, 168., top, 45.5, (speed(slow), speed(fast)), GREEN);
    radial(f, 168., top, speed(fast), 40., 47.5, 2.6, RED);

    let rotor = t.rotor.map_or((0., 0.), |r| (r.engine * r.percent / r.speed.max(1e-6), r.percent));
    turns(f, 276., top, rotor.0 as f32, rotor.1 as f32, m);

    heading_card(f, 60., low, t.heading.to_degrees() as f32);
    altimeter(f, 168., low, t.altitude, 9.);
    manifold(f, 276., low, (drive.manifold / INCH) as f32, m);
    for y in rows {
        for x in [60., 168., 276.] {
            instrument_mount(f, x, y);
        }
    }
    for (i, name) in ["MAIN FUEL", "AUX FUEL"].into_iter().enumerate() {
        tank(f, 66. + i as f32 * 112., 262., name, t.fuel[i] as f32 / m.tanks[i].max(0.1));
    }
}
