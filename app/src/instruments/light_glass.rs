//! The two displays of a light aircraft with one piston engine, under one
//! hood. The layout, the colours and the scales are our own.
use super::transport::{BEZEL, CYAN, DIM, FEET, FEET_PER_MINUTE, GREEN, KNOTS, RED, TAPE, attitude, bug, fitted, heading_bug, screen, tape, window};
use super::{AirspeedMarks, Automatics, Color, Face, GOLD, WHITE, polar, radial};
use render::ui::Frame;
use sim::Telemetry;

const PANEL: Color = [0.150, 0.147, 0.140, 1.];
const HOOD: Color = [0.040, 0.041, 0.042, 1.];

/// The size of a display's glass.
const SCREEN: [f32; 2] = [248., 184.];

/// Panel pixels for each knot and each foot of the tapes.
const KNOT: f32 = 1.35;
const FOOT: f32 = 0.135;

/// What a US gallon of fuel weighs, kg: 6.0 lb (SR22 handbook, P/N 13772-001, section 5).
const GALLON: f64 = 6.0 * 0.45359237;

fn flight(f: &mut Frame, x: f32, y: f32, t: &Telemetry, a: &Automatics, marks: &AirspeedMarks) {
    screen(f, x, y, SCREEN);
    let (top, height) = (y + 17., 126.);
    let middle = top + height * 0.5;
    attitude(f, x + 124., middle, [148., height], t);
    a.draw(f, x + 124., y + 4., 37., 8.5);

    let knots = (t.ias * KNOTS) as f32;
    tape(f, [x + 2., top, 44., height], 1., knots, KNOT, 10, 2, |n| n.to_string());
    // The arcs beside the tape: a narrow white one within the green.
    let mark = f.mark();
    let at = |v: u32| middle - (v as f32 - knots) * KNOT;
    let AirspeedMarks { white, green, red } = *marks;
    for (from, to, dx, color) in [(green[0], green[1], 42., GREEN), (green[1], red, 42., GOLD), (white[0], white[1], 39., WHITE)] {
        f.rect(x + dx, at(to), 3.5, at(from) - at(to), color);
    }
    f.rect(x + 39., top.min(at(red)), 7., at(red) - top.min(at(red)), RED);
    f.clip(mark, [x + 2., top, 44., height]);
    if let Some(to) = a.speed {
        bug(f, [x + 2., top, 44., height], 1., knots, KNOT, (to * KNOTS) as f32);
    }
    let fast = knots > red as f32;
    window(f, x + 1., middle, 38., &format!("{knots:.0}"), if t.stalled || fast { RED } else { WHITE });
    Face::Display.centered(f, x + 22., y + 3., 11., &a.speed.map_or("KIAS".into(), |v| format!("{:.0}", v * KNOTS)), CYAN);

    let feet = (t.altitude * FEET) as f32;
    tape(f, [x + 202., top, 40., height], -1., feet, FOOT, 100, 2, |n| n.to_string());
    if let Some(to) = a.altitude {
        bug(f, [x + 202., top, 40., height], -1., feet, FOOT, (to * FEET) as f32);
    }
    window(f, x + 199., middle, 44., &format!("{:.0}", (feet / 10.).round() * 10. + 0.), WHITE);
    Face::Display.centered(f, x + 222., y + 3., 11., &a.altitude.map_or("FT".into(), |v| format!("{:.0}", v * FEET)), CYAN);
    // The vertical speed: a bar to 2000 ft/min, and its number.
    let climb = (t.vertical_speed * FEET_PER_MINUTE) as f32;
    let far = |v: f32| v.clamp(-2000., 2000.) * 0.03;
    for v in [-2000., -1000., -500., 500., 1000., 2000.] {
        f.line([x + 243., middle - far(v)], [x + 247., middle - far(v)], 1., DIM);
    }
    f.rect(x + 243., middle.min(middle - far(climb)), 4., far(climb).abs().max(1.), GREEN);
    fitted(f, x + 222., top + height + 12., 48., 12., &format!("{:+.0}", (climb / 50.).round() * 50. + 0.), GREEN);
    Face::Display.centered(f, x + 222., top + height + 24., 9., "FT/MIN", CYAN);

    // The slip: a bar below the top of the bank scale.
    let slip = (t.beta as f32 * 120.).clamp(-20., 20.);
    f.rect(x + 118. + slip, y + 11., 12., 4., WHITE);
    fitted(f, x + 24., top + height + 12., 44., 12., &format!("{:.0}", t.tas * KNOTS), WHITE);
    Face::Display.centered(f, x + 24., top + height + 24., 9., "TAS", CYAN);

    // The top of a compass card.
    let heading = t.heading.to_degrees() as f32;
    let (cx, cy, r) = (x + 124., top + height + 98., 84.);
    let mark = f.mark();
    for n in 0..36 {
        let a = (n as f32 * 10. - heading + 540.).rem_euclid(360.) - 180.;
        if a.abs() > 62. {
            continue;
        }
        radial(f, cx, cy, a, r - if n % 3 == 0 { 8. } else { 5. }, r, 1.2, WHITE);
        if n % 3 == 0 {
            let [tx, ty] = polar(cx, cy, r - 15., a);
            let label = match n {
                0 => "N".into(),
                9 => "E".into(),
                18 => "S".into(),
                27 => "W".into(),
                _ => n.to_string(),
            };
            Face::Display.centered(f, tx, ty - 5., 10., &label, WHITE);
        }
    }
    if let Some(to) = a.heading {
        heading_bug(f, cx, cy, r - 7., to.to_degrees() as f32 - heading, 45.);
    }
    f.clip(mark, [x + 50., top + height, 148., SCREEN[1] - height - 17.]);
    f.rect(cx - 18., top + height - 14., 36., 17., BEZEL);
    Face::Display.centered(f, cx, top + height - 12., 13., &format!("{:03.0}", heading.round() % 360.), WHITE);
}

/// The engine's speed, the fuel and the flaps, with the speed over the ground.
fn systems(f: &mut Frame, x: f32, y: f32, t: &Telemetry) {
    screen(f, x, y, SCREEN);
    // The tachometer: green from 500 to 2700 RPM, the red line there (SR22 handbook, 2-8).
    let angle = |rpm: f32| -120. + 240. * (rpm / 3500.).clamp(0., 1.);
    let (cx, cy, r) = (x + 70., y + 74., 50.);
    let mut arc = |from: f32, to: f32, r: f32, width: f32, color: Color| {
        let (a, b) = (angle(from), angle(to));
        let n = ((b - a) / 5.).ceil() as i32;
        for i in 0..n {
            let p = |i: i32| polar(cx, cy, r, a + (b - a) * i as f32 / n as f32);
            f.line(p(i), p(i + 1), width, color);
        }
    };
    arc(0., 3500., r, 1.2, WHITE);
    arc(500., 2700., r - 4., 4., GREEN);
    for n in 0..=7 {
        radial(f, cx, cy, angle(n as f32 * 500.), r - 9., r, 1.2, WHITE);
        // Hundreds of RPM: a number at each thousand, or they touch at the top.
        if n % 2 == 0 {
            let [tx, ty] = polar(cx, cy, r - 17., angle(n as f32 * 500.));
            Face::Display.centered(f, tx, ty - 5., 10., &(n * 5).to_string(), WHITE);
        }
    }
    radial(f, cx, cy, angle(2700.), r - 9., r + 4., 2.4, RED);
    radial(f, cx, cy, angle(t.rpm as f32), 0., r - 4., 2.4, WHITE);
    f.rect(cx - 24., cy + 22., 48., 18., TAPE);
    fitted(f, cx, cy + 31., 44., 14., &format!("{:.0}", (t.rpm / 10.).round() * 10.), if t.rpm > 2740. { RED } else { WHITE });
    Face::Display.centered(f, cx, cy + 44., 10., "RPM", CYAN);

    f.line([x + 136., y + 12.], [x + 136., y + 134.], 0.8, DIM);
    // A bar for each tank to 42 US gal, with what is in it.
    let title = if t.fuel_low { GOLD } else { CYAN };
    Face::Display.centered(f, x + 192., y + 12., 11., "FUEL GAL", title);
    for (n, side) in ["L", "R"].iter().enumerate() {
        let (bx, gallons) = (x + 160. + n as f32 * 48., t.fuel[n] / GALLON);
        f.rect(bx, y + 32., 16., 70., TAPE);
        let level = 70. * (gallons / 42.).clamp(0., 1.) as f32;
        f.rect(bx, y + 102. - level, 16., level, if t.fuel_low { GOLD } else { GREEN });
        for v in 0..=4 {
            let ty = y + 102. - 70. * v as f32 * 10. / 42.;
            f.line([bx - 4., ty], [bx, ty], 1., WHITE);
        }
        Face::Display.centered(f, bx + 8., y + 107., 13., &format!("{gallons:.0}"), WHITE);
        Face::Display.centered(f, bx + 8., y + 122., 10., side, CYAN);
    }

    f.line([x + 8., y + 140.], [x + 240., y + 140.], 0.8, DIM);
    let flaps = if t.flap < 0.005 { "UP".into() } else { format!("{:.0}%", t.flap * 100.) };
    for (dx, label, text) in [(44., "FLAPS", flaps), (124., "GS KT", format!("{:.0}", t.ground_speed * KNOTS)), (204., "HEIGHT FT", format!("{:.0}", (t.height * FEET / 10.).round() * 10. + 0.))] {
        Face::Display.centered(f, x + dx, y + 146., 10., label, CYAN);
        fitted(f, x + dx, y + 168., 70., 16., &text, WHITE);
    }
}

pub(super) fn draw(f: &mut Frame, t: &Telemetry, a: &Automatics, marks: &AirspeedMarks) {
    // The hood: an arch over both displays, and the panel below it.
    let (cx, half, rise) = (378., 524., 34.);
    let arch = |grow: f32| {
        let mut outline: Vec<[f32; 2]> = (0..=24)
            .map(|i| {
                let u = i as f32 / 12. - 1.;
                [cx + u * (half + grow), -46. - grow + rise * u.powi(4)]
            })
            .collect();
        outline.extend([[cx + half + grow, 230.], [cx - half - grow, 230.]]);
        outline
    };
    f.polygon(&arch(6.), HOOD);
    f.polygon(&arch(-6.), PANEL);
    flight(f, 14., 11., t, a, marks);
    systems(f, 298., 11., t);
}
