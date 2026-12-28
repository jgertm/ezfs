//! The front panel of a 1960s jet trainer, after the T-38A's: T.O.
//! 1T-38A-1 (1967), figure 1-8. Dimensions and lettering are estimates.
use super::{Color, FACE, Face, GOLD, WHITE, disc, instrument_mount, pointer, polar, radial, ring};
use render::ui::Frame;
use sim::Telemetry;

const PANEL: Color = [0.075, 0.085, 0.09, 1.];
/// The attitude sphere, grey above and black below.
pub(super) const SPHERE: [Color; 2] = [[0.36, 0.40, 0.42, 1.], [0.025, 0.027, 0.03, 1.]];
/// The attitude face: the airframe file's `panel.attitude` has it too.
const ATTITUDE: (f32, f32, f32) = (168., 62., 42.);
const KNOTS: f64 = 1.943844;

/// A scale of `steps` long marks, five short ones to each, with the text
/// that `label` gives for a long mark.
fn marks(f: &mut Frame, (x, y, r): (f32, f32, f32), angle: impl Fn(f32) -> f32, steps: usize, size: f32, label: impl Fn(usize) -> String) {
    for i in 0..=steps * 5 {
        let long = i % 5 == 0;
        let a = angle(i as f32 / (steps * 5) as f32);
        radial(f, x, y, a, if long { r - 6. } else { r - 3. }, r, if long { 1.5 } else { 0.7 }, WHITE);
        if long {
            let [tx, ty] = polar(x, y, r - 13., a);
            Face::Dial.centered(f, tx, ty - size * 0.5, size, &label(i / 5), WHITE);
        }
    }
}

/// A number in a window.
fn window(f: &mut Frame, x: f32, y: f32, width: f32, text: &str) {
    f.rect(x - width * 0.5, y - 6., width, 12., [0.003, 0.004, 0.004, 1.]);
    Face::Dial.centered(f, x, y - 4., 8., text, WHITE);
}

/// Knots over the dial's sweep: the low speeds have the wider marks.
fn airspeed_angle(knots: f32) -> f32 {
    let points = [(0., 0.), (80., 20.), (200., 140.), (400., 240.), (800., 345.)];
    let k = knots.clamp(0., 800.);
    let i = points.windows(2).position(|w| k <= w[1].0).unwrap_or(points.len() - 2);
    let ((k0, a0), (k1, a1)): ((f32, f32), (f32, f32)) = (points[i], points[i + 1]);
    a0 + (a1 - a0) * (k - k0) / (k1 - k0)
}

fn airspeed(f: &mut Frame, x: f32, y: f32, t: &Telemetry) {
    for k in (80..=800).step_by(10) {
        let long = k % 100 == 0;
        if k > 400 && k % 50 != 0 {
            continue;
        }
        let a = airspeed_angle(k as f32);
        radial(f, x, y, a, if long { 40. } else { 43. }, 46., if long { 1.5 } else { 0.7 }, WHITE);
        if long && (k <= 400 || k % 200 == 0) {
            let [tx, ty] = polar(x, y, 33., a);
            Face::Dial.centered(f, tx, ty - 4., 8., &format!("{}", k / 100), WHITE);
        }
    }
    Face::Dial.centered(f, x, y - 20., 5., "KNOTS", WHITE);
    Face::Dial.centered(f, x, y - 13., 5., "X 100", WHITE);
    window(f, x, y + 16., 26., &format!("{:.2}", t.mach));
    Face::Dial.centered(f, x, y + 25., 5., "MACH", WHITE);
    pointer(f, x, y, airspeed_angle((t.ias * KNOTS) as f32), 38.);
}

fn attitude(f: &mut Frame, t: &Telemetry) {
    let (x, y, r) = ATTITUDE;
    let scale = r / 35.;
    let pitch = t.pitch.to_degrees() as f32 * scale;
    let (sin, cos) = (t.roll as f32).sin_cos();
    let point = |u: f32, v: f32| [x + cos * u + sin * v, y - sin * u + cos * v];
    disc(f, x, y, r, pitch, t.roll as f32, SPHERE);
    for deg in (-90_i32..=90).step_by(5) {
        let h = pitch - deg as f32 * scale;
        if h.abs() > r - 3. {
            continue;
        }
        let half = if deg == 0 { (r * r - h * h).sqrt() - 1. } else if deg % 10 == 0 { 11. } else { 5. };
        f.line(point(-half, h), point(half, h), if deg == 0 { 1.3 } else { 0.8 }, WHITE);
    }
    ring(f, x, y, r + 2., 4., 0.035, -0.02);
    // The bank scale is at the bottom of the case.
    for a in [-90_f32, -60., -30., -20., -10., 0., 10., 20., 30., 60., 90.] {
        radial(f, x, y, 180. + a, r + 0.5, r + if a % 30. == 0. { 6. } else { 4. }, 1.2, WHITE);
    }
    let bank = 180. - t.roll.to_degrees() as f32;
    let (tip, left, right) = (polar(x, y, r - 1., bank), polar(x, y, r - 7., bank - 5.), polar(x, y, r - 7., bank + 5.));
    f.polygon(&[tip, left, right], WHITE);
    // The aircraft is fixed to the case.
    for sign in [-1., 1.] {
        f.line([x + sign * 26., y], [x + sign * 9., y], 2.5, GOLD);
        f.line([x + sign * 9., y], [x + sign * 5., y + 5.], 1.6, GOLD);
    }
    f.line([x - 1.5, y], [x + 1.5, y], 2.5, GOLD);
}

fn altimeter(f: &mut Frame, x: f32, y: f32, t: &Telemetry) {
    let feet = (t.altitude * 3.28084) as f32;
    marks(f, (x, y, 46.), |k| k * 360., 10, 9., |n| if n == 10 { String::new() } else { n.to_string() });
    window(f, x, y - 12., 32., &format!("{:05}", (feet / 100.).floor().max(0.) as i32 * 100));
    Face::Dial.centered(f, x, y + 11., 5.5, "ALT", WHITE);
    Face::Dial.centered(f, x, y + 18., 5., "FEET", WHITE);
    pointer(f, x, y, feet * 0.36, 40.);
}

fn turn_and_slip(f: &mut Frame, x: f32, y: f32, t: &Telemetry, omega: glam::DVec3) {
    let rate = (omega.y * t.roll.sin() + omega.z * t.roll.cos()) / t.pitch.cos().abs().max(0.01);
    for a in [-24., 0., 24.] {
        radial(f, x, y + 14., a, 38., 46., 3., WHITE);
    }
    Face::Dial.centered(f, x, y - 2., 5., "4 MIN TURN", WHITE);
    // One needle width is a turn of 1.5 degrees a second.
    radial(f, x, y + 14., (rate.to_degrees() as f32 / 1.5).clamp(-2., 2.) * 12., 14., 40., 3., WHITE);
    let u = (t.beta as f32 * 100.).clamp(-20., 20.);
    f.rect(x - 25., y + 20., 50., 10., [0.40, 0.43, 0.39, 1.]);
    disc(f, x + u, y + 25., 4.2, 0., 0., [FACE; 2]);
    for side in [-6., 6.] {
        f.line([x + side, y + 20.], [x + side, y + 30.], 0.8, WHITE);
    }
}

fn heading(f: &mut Frame, x: f32, y: f32, t: &Telemetry) {
    let heading = t.heading.to_degrees() as f32;
    f.rotated([x, y], -heading.to_radians(), |card| {
        for n in 0..72 {
            let a = n as f32 * 5.;
            radial(card, x, y, a, if n % 2 == 0 { 40. } else { 43. }, 46., if n % 2 == 0 { 1.2 } else { 0.7 }, WHITE);
            if n % 6 == 0 {
                let label = ["N", "3", "6", "E", "12", "15", "S", "21", "24", "W", "30", "33"][n / 6];
                card.rotated([x, y], a.to_radians(), |legend| Face::Dial.centered(legend, x, y - 38., 8.5, label, WHITE));
            }
        }
    });
    f.polygon(&[[x - 4., y - 48.], [x + 4., y - 48.], [x, y - 40.]], GOLD);
    for (a, b, width) in [([0., -20.], [0., 18.], 2.), ([-14., -2.], [14., -2.], 2.), ([-6., 14.], [6., 14.], 1.6)] {
        f.line([x + a[0], y + a[1]], [x + b[0], y + b[1]], width, GOLD);
    }
}

/// Thousands of feet a minute to six, with wide marks below one.
fn climb_angle(thousands: f32) -> f32 {
    let v = thousands.clamp(-6., 6.);
    let a = if v.abs() < 1. { v.abs() * 70. } else { 70. + (v.abs() - 1.) * 20. };
    -90. + a.copysign(v)
}

fn climb(f: &mut Frame, x: f32, y: f32, t: &Telemetry) {
    for tenths in (-60_i32..=60).filter(|n| n.abs() < 10 && n % 2 == 0 || n % 10 == 0) {
        let long = tenths % 10 == 0;
        let a = climb_angle(tenths as f32 / 10.);
        radial(f, x, y, a, if long { 40. } else { 43. }, 46., if long { 1.5 } else { 0.7 }, WHITE);
        if matches!(tenths.abs(), 0 | 10 | 20 | 40 | 60) {
            let [tx, ty] = polar(x, y, 32., a);
            Face::Dial.centered(f, tx, ty - 4., 8., &format!("{}", tenths.abs() / 10), WHITE);
        }
    }
    Face::Dial.centered(f, x + 8., y - 14., 5., "VERTICAL", WHITE);
    Face::Dial.centered(f, x + 8., y + 12., 5., "1000 FPM", WHITE);
    pointer(f, x, y, climb_angle((t.vertical_speed * 196.8504 / 1000.) as f32), 38.);
}

/// A small gauge, from 0 to `most` over 270 degrees.
fn gauge(f: &mut Frame, x: f32, y: f32, value: f32, most: f32, label: &str) {
    disc(f, x, y, 25., 0., 0., [FACE; 2]);
    let angle = |k: f32| -135. + 270. * k;
    for n in 0..=10 {
        radial(f, x, y, angle(n as f32 / 10.), if n % 2 == 0 { 17. } else { 19. }, 22., 1., WHITE);
    }
    Face::Dial.centered(f, x, y + 9., 5., label, WHITE);
    Face::Dial.centered(f, x, y - 13., 7., &format!("{value:.0}"), WHITE);
    radial(f, x, y, angle((value / most).clamp(0., 1.)), -4., 17., 2., WHITE);
    disc(f, x, y, 2.3, 0., 0., [[0.20, 0.21, 0.21, 1.]; 2]);
    ring(f, x, y, 24., 2.5, 0.075, 0.035);
}

pub(super) fn draw(f: &mut Frame, t: &Telemetry, omega: glam::DVec3) {
    let rim = [[-10., 40.], [4., 14.], [40., 0.], [396., 0.], [432., 14.], [446., 40.]];
    let mut outline = rim.to_vec();
    outline.extend([[446., 290.], [-10., 290.]]);
    f.polygon(&outline, PANEL);
    for edge in rim.windows(2) {
        f.line(edge[0], edge[1], 4., [0.03, 0.033, 0.035, 1.]);
    }
    let rounds = [(60., 62.), (276., 62.), (60., 176.), (168., 176.), (276., 176.)];
    for (x, y) in rounds {
        disc(f, x, y, 50., 0., 0., [FACE; 2]);
    }
    airspeed(f, 60., 62., t);
    attitude(f, t);
    altimeter(f, 276., 62., t);
    turn_and_slip(f, 60., 176., t, omega);
    heading(f, 168., 176., t);
    climb(f, 276., 176., t);
    f.put_kept("jet mounts", &[], |f| rounds.iter().for_each(|&(x, y)| instrument_mount(f, x, y)));
    // The engines, side by side.
    for (jet, x) in t.jets.iter().flatten().zip([352., 408.]) {
        gauge(f, x, 40., (jet.speed * 100.) as f32, 110., "RPM");
        // How far the nozzle is open goes with the afterburner.
        gauge(f, x, 100., (jet.reheat * 100.) as f32, 100., "NOZZLE");
    }
    let lamp = |f: &mut Frame, y: f32, text: &str, lit: Option<Color>| {
        f.rect(338., y, 84., 16., lit.unwrap_or([0.02, 0.022, 0.024, 1.]));
        Face::Dial.centered(f, 380., y + 4., 8., text, if lit.is_some() { FACE } else { [0.25, 0.27, 0.27, 1.] });
    };
    let gear = t.gear.unwrap_or(0.);
    lamp(f, 142., "GEAR DOWN", (gear < 0.01).then_some([0.16, 0.72, 0.34, 1.]));
    lamp(f, 164., "GEAR TRANSIT", (gear > 0.01 && gear < 0.99).then_some([0.85, 0.12, 0.08, 1.]));
    lamp(f, 186., "SPEED BRAKE", t.airbrake.is_some_and(|out| out > 0.01).then_some(GOLD));
    f.rect(338., 208., 84., 16., [0.003, 0.004, 0.004, 1.]);
    Face::Dial.centered(f, 380., 212., 8., &format!("FLAPS {:.0} PCT", t.flap * 100.), WHITE);
    // Each fuel system's quantity, to 50 lb as the gauges read.
    let [left, right] = [t.fuel[0], t.fuel[1]].map(|kg| (kg / 0.453_592_37 / 50.).round() * 50.);
    f.rect(338., 230., 84., 30., [0.003, 0.004, 0.004, 1.]);
    Face::Dial.centered(f, 380., 234., 8., "FUEL LB", WHITE);
    Face::Dial.centered(f, 380., 248., 8., &format!("{left:.0} {right:.0}"), if t.fuel_low { GOLD } else { WHITE });
}
