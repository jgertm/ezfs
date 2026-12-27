//! The panel of a German fighter of 1940: altitude, compass and boost over
//! airspeed, turn and bank, the propeller's pitch and engine speed, and the
//! fuel under them. The places are those of a photograph of a Bf 109 E-3
//! (Aeronautical Research Council, R&M 2361, fig. 3); the faces are our own.
use super::{Color, FACE, Face, GOLD, WHITE, arc, disc, drum, hand, instrument_mount, knob, pointer, polar, radial, slip_glass};
use render::ui::Frame;
use sim::Telemetry;
use sim::telemetry::Drive;

const RED: Color = [0.95, 0.16, 0.12, 1.];
const GREEN: Color = [0.16, 0.72, 0.34, 1.];
const KMH: f64 = 3.6;
/// Pa in a technical atmosphere, at.
const ATA: f64 = 98_066.5;

/// What the dials are marked with, by the aircraft's handbook.
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct Marks {
    /// The most for the flaps and in a dive, km/h indicated.
    pub airspeed: [f32; 2],
    /// Continuous and the most, ata.
    pub boost: [f32; 2],
    /// Continuous and the most, rev/min of the crankshaft.
    pub rpm: [f32; 2],
    /// Turns of the crankshaft for one of the propeller.
    pub gear: f32,
    /// The hour of the pitch clock with the blades at the fine stop, and the
    /// hours that it goes back for each radian.
    pub clock: [f32; 2],
    /// What the tank holds, and what warns, l; and kg in a litre.
    pub tank: [f32; 3],
}

/// A round scale from `from` at -150 degrees to `to` at 150: a line each
/// `step`, and a figure each `each` lines, over `unit`.
struct Scale {
    from: f32,
    to: f32,
    step: f32,
    each: i32,
    unit: f32,
}

impl Scale {
    fn angle(&self, v: f32) -> f32 {
        -150. + (v.clamp(self.from, self.to) - self.from) * 300. / (self.to - self.from)
    }

    fn draw(&self, f: &mut Frame, x: f32, y: f32, name: &str) {
        let count = ((self.to - self.from) / self.step).round() as i32;
        for n in 0..=count {
            let (v, major) = (self.from + n as f32 * self.step, n % self.each == 0);
            radial(f, x, y, self.angle(v), if major { 40. } else { 43.5 }, 47., if major { 1.7 } else { 0.8 }, WHITE);
            if major {
                let [tx, ty] = polar(x, y, 31.5, self.angle(v));
                let figure = v / self.unit;
                let figure = if self.unit == 1. && self.to < 10. { format!("{figure:.1}") } else { format!("{figure:.0}") };
                Face::Dial.centered(f, tx, ty - 4., 8.5, &figure, WHITE);
            }
        }
        Face::Dial.centered(f, x, y + 15., 6., name, WHITE);
    }

    /// Yellow up to the red line, by `marks`.
    fn limits(&self, f: &mut Frame, x: f32, y: f32, [from, most]: [f32; 2]) {
        arc(f, x, y, 45.5, (self.angle(from), self.angle(most)), GOLD);
        radial(f, x, y, self.angle(most), 39., 48., 2.6, RED);
    }
}

const AIRSPEED: Scale = Scale { from: 50., to: 750., step: 50., each: 2, unit: 1. };
const BOOST: Scale = Scale { from: 0.6, to: 1.8, step: 0.05, each: 4, unit: 1. };
const RPM: Scale = Scale { from: 0., to: 3600., step: 200., each: 3, unit: 100. };

/// Hundreds of metres on the scale, a turn for a kilometre, and the
/// kilometres in the window.
fn altimeter(f: &mut Frame, x: f32, y: f32, altitude: f64) {
    for n in 0..50 {
        let major = n % 5 == 0;
        radial(f, x, y, n as f32 * 7.2, if major { 40. } else { 44. }, 47., if major { 1.6 } else { 0.7 }, WHITE);
        if major {
            let [tx, ty] = polar(x, y, 33., n as f32 * 7.2);
            Face::Dial.centered(f, tx, ty - 4., 9., &(n / 5).to_string(), WHITE);
        }
    }
    let km = (altitude / 1000.) as f32;
    f.rect(x - 9., y + 9., 18., 14., [0.003, 0.004, 0.004, 1.]);
    Face::Dial.centered(f, x, y + 11.5, 9., &format!("{:.0}", km.floor()), WHITE);
    Face::Dial.centered(f, x + 17., y + 13., 6., "KM", WHITE);
    pointer(f, x, y, km.rem_euclid(1.) * 360., 41.);
}

/// The blades' pitch as the time on a clock, which goes back as they get coarser.
fn clock(f: &mut Frame, x: f32, y: f32, hours: f32) {
    for n in 0..60 {
        let major = n % 5 == 0;
        radial(f, x, y, n as f32 * 6., if major { 41. } else { 44.5 }, 47., if major { 1.6 } else { 0.7 }, WHITE);
        if major {
            let [tx, ty] = polar(x, y, 33., n as f32 * 6.);
            Face::Dial.centered(f, tx, ty - 4., 8.5, &(if n == 0 { 12 } else { n / 5 }).to_string(), WHITE);
        }
    }
    hand(f, x, y, hours * 30., 24., 5., WHITE);
    pointer(f, x, y, hours.rem_euclid(1.) * 360., 38.);
}

fn turn(f: &mut Frame, x: f32, y: f32, bank: f32, beta: f32) {
    for (angle, mark) in [(-20., "L"), (0., ""), (20., "R")] {
        radial(f, x, y + 8., angle, 36., 45., 2.4, WHITE);
        let [tx, ty] = polar(x, y + 8., 43., angle * 1.9);
        Face::Dial.centered(f, tx, ty - 4., 8., mark, WHITE);
    }
    radial(f, x, y + 8., bank, 0., 41., 3.2, WHITE);
    slip_glass(f, x, y + 26., beta);
}

fn fuel(f: &mut Frame, x: f32, y: f32, litres: f32, [full, low, _]: [f32; 3]) {
    disc(f, x, y, 27., 0., 0., [[0.08, 0.085, 0.085, 1.]; 2]);
    disc(f, x, y, 25., 0., 0., [FACE; 2]);
    let angle = |v: f32| -120. + 240. * (v / full).clamp(0., 1.);
    for n in 0..=4 {
        let v = full * n as f32 / 4.;
        radial(f, x, y, angle(v), 19., 24., 1.5, WHITE);
        if n % 2 == 0 {
            let [tx, ty] = polar(x, y, 13., angle(v));
            Face::Dial.centered(f, tx, ty - 3., 6., &format!("{v:.0}"), WHITE);
        }
    }
    arc(f, x, y, 22.5, (angle(0.), angle(low)), RED);
    Face::Dial.centered(f, x, y + 15., 5., "L", WHITE);
    pointer(f, x, y, angle(litres), 20.);
}

fn lamp(f: &mut Frame, x: f32, y: f32, name: &str, lit: bool, color: Color) {
    disc(f, x, y, 7., 0., 0., [[0.10, 0.105, 0.105, 1.]; 2]);
    let glass = if lit { color } else { [color[0] * 0.15, color[1] * 0.15, color[2] * 0.15, 1.] };
    disc(f, x, y, 5.4, 0., 0., [glass; 2]);
    Face::Dial.centered(f, x, y + 9., 5.5, name, [0.62, 0.64, 0.61, 1.]);
}

pub(super) fn draw(f: &mut Frame, t: &Telemetry, omega: glam::DVec3, drive: &Drive, m: &Marks) {
    // The board, round under the deck in front of the windscreen.
    let mut outline = vec![[-8., 380.], [-8., 176.], [14., 132.], [40., 92.], [72., 58.], [110., 32.], [160., 13.], [216., 7.]];
    outline.extend([[272., 13.], [322., 32.], [360., 58.], [392., 92.], [418., 132.], [440., 176.], [440., 380.]]);
    f.polygon(&outline, [0.040, 0.043, 0.045, 1.]);
    let (upper, lower) = (102., 210.);
    let dials = [(108., upper), (216., upper), (324., upper), (54., lower), (162., lower), (270., lower), (378., lower)];
    for (x, y) in dials {
        disc(f, x, y, 52., 0., 0., [FACE; 2]);
    }

    altimeter(f, 108., upper, t.altitude);
    drum(f, 216., upper, t.heading.to_degrees() as f32);
    BOOST.draw(f, 324., upper, "ATA");
    BOOST.limits(f, 324., upper, m.boost);
    pointer(f, 324., upper, BOOST.angle((drive.manifold / ATA) as f32), 38.);

    AIRSPEED.draw(f, 54., lower, "KM/H");
    radial(f, 54., lower, AIRSPEED.angle(m.airspeed[0]), 41., 48., 2.4, GOLD);
    radial(f, 54., lower, AIRSPEED.angle(m.airspeed[1]), 39., 48., 2.6, RED);
    pointer(f, 54., lower, AIRSPEED.angle((t.ias * KMH) as f32), 38.);
    turn(f, 162., lower, super::turn_needle(t, omega), t.beta as f32);
    let [fine, back] = m.clock;
    clock(f, 270., lower, fine - back * drive.blades as f32);
    RPM.draw(f, 378., lower, "RPM X 100");
    RPM.limits(f, 378., lower, m.rpm);
    pointer(f, 378., lower, RPM.angle(t.rpm as f32 * m.gear), 38.);
    f.put_kept("metric fighter mounts", &[], |f| dials.iter().for_each(|&(x, y)| instrument_mount(f, x, y)));
    knob(f, 216., upper + 36.);

    let litres = t.fuel.iter().sum::<f64>() as f32 / m.tank[2];
    fuel(f, 216., 295., litres, m.tank);
    lamp(f, 262., 290., "FUEL", litres < m.tank[1], RED);
    let gear = t.gear.unwrap_or(0.);
    lamp(f, 138., 290., "DOWN", gear == 0., GREEN);
    lamp(f, 166., 290., "UP", gear == 1., RED);
}
