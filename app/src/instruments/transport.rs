//! The glass panel of a transport aircraft with two pilots and two engines.
//! The layout, the colours and the scales are our own.
use super::{Automatics, Color, Face, GOLD, SKY, WHITE, clip, polar, radial};
use render::ui::Frame;
use sim::Telemetry;

const PANEL: Color = [0.115, 0.125, 0.135, 1.];
pub(super) const BEZEL: Color = [0.045, 0.049, 0.054, 1.];
pub(super) const GLASS: Color = [0.006, 0.008, 0.010, 1.];
pub(super) const TAPE: Color = [0.075, 0.085, 0.095, 1.];
pub(super) const GREEN: Color = [0.20, 0.85, 0.42, 1.];
pub(super) const CYAN: Color = [0.30, 0.78, 0.92, 1.];
pub(super) const RED: Color = [0.95, 0.16, 0.12, 1.];
pub(super) const DIM: Color = [0.42, 0.45, 0.47, 1.];
pub(super) const GROUND: Color = [0.33, 0.20, 0.09, 1.];
pub(super) const KNOTS: f64 = 1.943844;
pub(super) const FEET: f64 = 3.28084;
pub(super) const FEET_PER_MINUTE: f64 = 196.8504;

/// What the displays of an aircraft have of its own: `[panel.transport]` of its airframe file.
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct Marks {
    /// The greatest operating speed, kt, and Mach number.
    pub airspeed: f64,
    pub mach: f64,
    /// The fan speed shown at the rated one, and its limit, %.
    pub fan: f32,
    pub fan_limit: f32,
    /// What the left, the centre and the right tank hold, kg.
    pub tanks: [f64; 3],
}

/// Panel pixels for each degree of pitch.
const LADDER: f32 = 3.4;

/// The size of a display's glass.
const SCREEN: [f32; 2] = [208., 214.];

pub(super) fn screen(f: &mut Frame, x: f32, y: f32, [w, h]: [f32; 2]) {
    f.rect(x - 9., y - 9., w + 18., h + 18., BEZEL);
    f.rect(x - 2., y - 2., w + 4., h + 4., GLASS);
}

/// The sky and the ground in a rectangle, with the pitch ladder. `x`, `y` is its centre.
pub(super) fn attitude(f: &mut Frame, x: f32, y: f32, [w, h]: [f32; 2], t: &Telemetry) {
    let (left, top) = (x - w * 0.5, y - h * 0.5);
    let face = [[left, top], [left + w, top], [left + w, top + h], [left, top + h]];
    let pitch = t.pitch.to_degrees() as f32 * LADDER;
    let (sin, cos) = (t.roll as f32).sin_cos();
    f.polygon(&face, GROUND);
    let sky = clip(&face, |p| sin * (p[0] - x) + cos * (p[1] - y) - pitch);
    if sky.len() >= 3 {
        f.polygon(&sky, SKY);
    }
    let at = |u: f32, v: f32| [x + cos * u + sin * v, y - sin * u + cos * v];
    let mark = f.mark();
    for step in -36..=36 {
        let degrees = step as f32 * 2.5;
        let v = pitch - degrees * LADDER;
        if v.abs() > h * 0.5 - 16. {
            continue;
        }
        let half = if step == 0 { w } else if step % 4 == 0 { 20. } else if step % 2 == 0 { 11. } else { 5. };
        f.line(at(-half, v), at(half, v), if step == 0 { 1.4 } else { 1. }, WHITE);
        if step != 0 && step % 4 == 0 {
            for side in [-29., 29.] {
                let [tx, ty] = at(side, v);
                Face::Display.centered(f, tx, ty - 5., 10., &format!("{:.0}", degrees.abs()), WHITE);
            }
        }
    }
    // The bank scale stays, and the pointer turns with the horizon.
    let r = h * 0.5 - 6.;
    for a in [-60_f32, -45., -30., -20., -10., 0., 10., 20., 30., 45., 60.] {
        radial(f, x, y, a, r - if a % 30. == 0. { 8. } else { 5. }, r, 1.2, WHITE);
    }
    let bank = -t.roll.to_degrees() as f32;
    f.polygon(&[polar(x, y, r - 8., bank), polar(x, y, r - 17., bank - 5.), polar(x, y, r - 17., bank + 5.)], GOLD);
    f.clip(mark, [left, top, w, h]);
    // The aircraft.
    for side in [-1., 1.] {
        f.rect(if side < 0. { x - 44. } else { x + 18. }, y - 2., 26., 4., [0., 0., 0., 1.]);
        f.line([x + side * 43., y], [x + side * 19., y], 2.4, GOLD);
    }
    f.rect(x - 2.5, y - 2.5, 5., 5., GOLD);
}

/// Text about a point, smaller where it is wider than its place.
pub(super) fn fitted(f: &mut Frame, x: f32, y: f32, w: f32, height: f32, text: &str, color: Color) {
    let height = height * (w / Face::Display.width(text, height)).min(1.);
    Face::Display.centered(f, x, y - height * 0.5, height, text, color);
}

/// A tape with marks each `step` and numbers each `label` marks, and the
/// value in a window at its middle. `side` is where the marks are.
#[allow(clippy::too_many_arguments)]
pub(super) fn tape(f: &mut Frame, [x, y, w, h]: [f32; 4], side: f32, value: f32, scale: f32, step: i32, label: i32, text: impl Fn(i32) -> String) {
    f.rect(x, y, w, h, TAPE);
    let mark = f.mark();
    let edge = if side > 0. { x + w } else { x };
    let middle = y + h * 0.5;
    let near = (value / step as f32).round() as i32;
    let reach = (h * 0.5 / scale / step as f32).ceil() as i32;
    for n in near - reach..=near + reach {
        let v = middle - ((n * step) as f32 - value) * scale;
        let long = n % label == 0;
        f.line([edge, v], [edge - side * if long { 7. } else { 4. }, v], 1., WHITE);
        if long && n * step >= 0 {
            fitted(f, x + w * 0.5 - side * 4., v, w - 9., 10., &text(n * step), WHITE);
        }
    }
    f.clip(mark, [x, y, w, h]);
}

/// The mark of a selected value on a tape's edge, at its end if the value is
/// off it. `side` as `tape` has it.
pub(super) fn bug(f: &mut Frame, [x, y, w, h]: [f32; 4], side: f32, value: f32, scale: f32, to: f32) {
    let edge = if side > 0. { x + w } else { x };
    let v = (y + h * 0.5 - (to - value) * scale).clamp(y, y + h);
    f.polygon(&[[edge - side * 6., v], [edge, v - 5.], [edge, v + 5.]], CYAN);
}

/// The same of a heading on a compass about (`x`, `y`), within `most`
/// degrees of its top.
pub(super) fn heading_bug(f: &mut Frame, x: f32, y: f32, r: f32, off: f32, most: f32) {
    let a = ((off + 540.).rem_euclid(360.) - 180.).clamp(-most, most);
    let wide = (5. / r).to_degrees();
    f.polygon(&[polar(x, y, r, a), polar(x, y, r + 7., a - wide), polar(x, y, r + 7., a + wide)], CYAN);
}

pub(super) fn window(f: &mut Frame, x: f32, y: f32, w: f32, text: &str, color: Color) {
    f.rect(x - 1., y - 10., w + 2., 20., WHITE);
    f.rect(x, y - 9., w, 18., GLASS);
    fitted(f, x + w * 0.5, y, w - 4., 14., text, color);
}

fn flight(f: &mut Frame, x: f32, y: f32, t: &Telemetry, a: &Automatics, marks: &Marks) {
    screen(f, x, y, SCREEN);
    let (top, height) = (y + 22., 146.);
    attitude(f, x + 101., top + height * 0.5, [104., height], t);
    a.draw(f, x + 101., y + 5., 27., 8.);

    let knots = t.ias * KNOTS;
    tape(f, [x + 2., top, 42., height], 1., knots as f32, 1.35, 10, 2, |n| n.to_string());
    if let Some(to) = a.speed {
        bug(f, [x + 2., top, 42., height], 1., knots as f32, 1.35, (to * KNOTS) as f32);
    }
    // The red band starts at the smaller of the two limits.
    let most = if t.mach > 0.1 { marks.airspeed.min(marks.mach / t.mach * knots) } else { marks.airspeed };
    let v = (top + height * 0.5 - (most - knots) as f32 * 1.35).min(top + height);
    if v > top {
        f.rect(x + 41., top, 4., v - top, RED);
    }
    window(f, x + 1., top + height * 0.5, 40., &format!("{knots:.0}"), if t.stalled || knots > most { RED } else { WHITE });
    Face::Display.centered(f, x + 23., y + 6., 11., &a.speed.map_or("KT".into(), |v| format!("{:.0}", v * KNOTS)), CYAN);
    Face::Display.centered(f, x + 23., top + height + 8., 12., &if t.mach >= 0.4 { format!("M{:.2}", t.mach).replace("0.", ".") } else { String::new() }, WHITE);

    let feet = (t.altitude * FEET) as f32;
    tape(f, [x + 157., top, 40., height], -1., feet, 0.135, 100, 2, |n| n.to_string());
    if let Some(to) = a.altitude {
        bug(f, [x + 157., top, 40., height], -1., feet, 0.135, (to * FEET) as f32);
    }
    window(f, x + 156., top + height * 0.5, 47., &format!("{:.0}", (feet / 10.).round() * 10. + 0.), WHITE);
    Face::Display.centered(f, x + 178., y + 6., 11., &a.altitude.map_or("FT".into(), |v| format!("{:.0}", v * FEET)), CYAN);
    let climb = (t.vertical_speed * FEET_PER_MINUTE) as f32;
    // Even marks to 1000 ft/min, and closer ones to 6000.
    let far = |v: f32| (if v.abs() < 1000. { v.abs() * 0.032 } else { 32. + (v.abs() - 1000.) * 0.007 }).min(70.).copysign(v);
    let middle = top + height * 0.5;
    for v in [-6000., -2000., -1000., -500., 500., 1000., 2000., 6000.] {
        f.line([x + 200., middle - far(v)], [x + 204., middle - far(v)], 1., DIM);
    }
    f.rect(x + 200., middle.min(middle - far(climb)), 5., far(climb).abs().max(1.), GREEN);
    Face::Display.centered(f, x + 176., top + height + 8., 12., &format!("{:+.0}", (climb / 50.).round() * 50. + 0.), GREEN);

    // The height above the ground, near it.
    let height_ft = t.height * FEET;
    if height_ft < 2500. {
        f.rect(x + 80., top + height - 20., 42., 16., GLASS);
        Face::Display.centered(f, x + 101., top + height - 18., 12., &format!("{:.0}", height_ft.max(0.)), WHITE);
    }
    Face::Display.centered(f, x + 101., top + height + 8., 15., &format!("{:03.0}", t.heading.to_degrees().round() % 360.), WHITE);
    // The slip: a bar below the top of the bank scale.
    let slip = (t.beta as f32 * 120.).clamp(-20., 20.);
    f.rect(x + 95. + slip, y + 12., 12., 4., WHITE);
}

/// An arc of the compass with the heading at its top.
fn navigation(f: &mut Frame, x: f32, y: f32, t: &Telemetry, a: &Automatics) {
    screen(f, x, y, SCREEN);
    let heading = t.heading.to_degrees() as f32;
    let (cx, cy, r) = (x + SCREEN[0] * 0.5, y + 178., 132.);
    let mark = f.mark();
    for n in 0..72 {
        let a = (n as f32 * 5. - heading + 540.).rem_euclid(360.) - 180.;
        if a.abs() > 62. {
            continue;
        }
        radial(f, cx, cy, a, r - if n % 2 == 0 { 9. } else { 5. }, r, 1., WHITE);
        if n % 6 == 0 {
            let [tx, ty] = polar(cx, cy, r - 19., a);
            Face::Display.centered(f, tx, ty - 6., 12., &format!("{}", n / 2), WHITE);
        }
    }
    for a in (-60..60).step_by(3) {
        f.line(polar(cx, cy, r, a as f32), polar(cx, cy, r, a as f32 + 3.), 1., WHITE);
        if a % 6 == 0 {
            f.line(polar(cx, cy, r * 0.5, a as f32), polar(cx, cy, r * 0.5, a as f32 + 3.), 0.8, DIM);
        }
    }
    if let Some(to) = a.heading {
        heading_bug(f, cx, cy, r, to.to_degrees() as f32 - heading, 45.);
    }
    f.clip(mark, [x, y, SCREEN[0], SCREEN[1]]);
    f.line([cx, cy - r], [cx, cy - 14.], 0.9, DIM);
    f.polygon(&[[cx - 6., y + 34.], [cx + 6., y + 34.], [cx, y + 45.]], GOLD);
    f.polygon(&[[cx, cy - 12.], [cx + 8., cy + 8.], [cx - 8., cy + 8.]], WHITE);
    f.rect(cx - 21., y + 13., 42., 20., TAPE);
    Face::Display.centered(f, cx, y + 16., 15., &format!("{:03.0}", heading.round() % 360.), WHITE);
    for (dx, label, speed) in [(6., "GS", t.ground_speed), (130., "TAS", t.tas)] {
        Face::Display.draw(f, x + dx, y + 194., 10., label, CYAN);
        Face::Display.draw(f, x + dx + Face::Display.width(label, 10.) + 6., y + 192., 12., &format!("{:.0}", speed * KNOTS), WHITE);
    }
}

/// An engine's fan speed on an arc from 0 to 110 %.
fn engine(f: &mut Frame, x: f32, y: f32, jet: &sim::jet::Jet, marks: &Marks) {
    let angle = |percent: f32| -120. + 210. * (percent / 110.).clamp(0., 1.);
    let percent = jet.speed as f32 * marks.fan;
    let (r, end) = (36., angle(percent));
    let mut a = angle(0.);
    // What has been reached is filled.
    while a < end {
        let next = (a + 7.).min(end);
        f.polygon(&[[x, y], polar(x, y, r - 2., a), polar(x, y, r - 2., next)], [0.17, 0.19, 0.20, 1.]);
        a = next;
    }
    for n in 0..35 {
        let a = n as f32 * 6. - 120.;
        f.line(polar(x, y, r, a), polar(x, y, r, a + 6.), 1.3, WHITE);
    }
    for n in 0..=10 {
        radial(f, x, y, angle(n as f32 * 10.), r - 5., r, 1., WHITE);
    }
    radial(f, x, y, angle(marks.fan_limit), r - 6., r + 5., 2., RED);
    radial(f, x, y, end, 0., r, 2., WHITE);
    f.rect(x + 2., y - 27., 46., 19., WHITE);
    f.rect(x + 3., y - 26., 44., 17., GLASS);
    Face::Display.centered(f, x + 25., y - 23., 11., &format!("{percent:.1}"), if percent > marks.fan_limit { RED } else { WHITE });
    if jet.reverse > 0.01 {
        Face::Display.centered(f, x, y - 52., 12., "REV", if jet.reverse > 0.99 { GREEN } else { GOLD });
    }
}

/// The engines, the fuel, the flaps and the gear.
fn systems(f: &mut Frame, x: f32, y: f32, t: &Telemetry, marks: &Marks) {
    screen(f, x, y, SCREEN);
    for (jet, dx) in t.jets.iter().flatten().zip([44., 144.]) {
        engine(f, x + dx, y + 60., jet, marks);
    }
    Face::Display.centered(f, x + 100., y + 72., 12., "N1", CYAN);
    f.line([x + 6., y + 100.], [x + 202., y + 100.], 0.8, DIM);

    let fuel: f64 = t.fuel.iter().sum();
    Face::Display.draw(f, x + 10., y + 109., 11., "FUEL T", CYAN);
    Face::Display.draw(f, x + 10., y + 124., 15., &format!("{:.1}", fuel / 1000.), if t.fuel_low { GOLD } else { WHITE });
    // The left tank, the centre one and the right one, as bars.
    for (n, kg) in [t.fuel[0], t.fuel[2], t.fuel[1]].iter().enumerate() {
        let (bx, most) = (x + 12. + n as f32 * 20., marks.tanks[n]);
        f.rect(bx, y + 148., 13., 54., TAPE);
        let level = 54. * (kg / most).clamp(0., 1.) as f32;
        f.rect(bx, y + 202. - level, 13., level, GREEN);
    }

    Face::Display.draw(f, x + 84., y + 109., 11., "FLAPS", CYAN);
    let flap = t.flap_angle.to_degrees() as f32;
    Face::Display.draw(f, x + 84., y + 124., 15., &if flap < 0.05 { "UP".into() } else { format!("{flap:.0}") }, if flap < 0.05 { WHITE } else { GREEN });
    f.line([x + 88., y + 156.], polar(x + 88., y + 156., 38., 90. + flap), 3.5, WHITE);
    if let Some(out) = t.airbrake.filter(|out| *out > 0.01) {
        Face::Display.draw(f, x + 84., y + 188., 11., "SPOILERS", GOLD);
        f.rect(x + 84., y + 202., 60. * out as f32, 3., GOLD);
    }

    Face::Display.centered(f, x + 174., y + 109., 11., "GEAR", CYAN);
    if let Some(gear) = t.gear {
        for (dx, dy) in [(0., 0.), (-17., 20.), (17., 20.)] {
            let (gx, gy) = (x + 174. + dx, y + 134. + dy);
            let color = if gear < 0.01 { GREEN } else if gear > 0.99 { TAPE } else { RED };
            f.rect(gx - 7., gy - 7., 14., 14., color);
        }
    }
}

pub(super) fn draw(f: &mut Frame, t: &Telemetry, a: &Automatics, marks: &Marks) {
    f.polygon(&[[-30., 6.], [1230., 6.], [1240., 330.], [-40., 330.]], PANEL);
    // Below the edge of the shield.
    f.rect(-30., 6., 1260., 10., [0.05, 0.055, 0.06, 1.]);
    for x in [36., 956.] {
        flight(f, x, 40., t, a, marks);
    }
    for x in [266., 726.] {
        navigation(f, x, 40., t, a);
    }
    systems(f, 496., 40., t, marks);
}
