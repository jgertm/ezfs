//! Presentation based on the Curtiss-Wright PC-21 cockpit photograph.
//! Retains ideal IAS, MSL altitude, true heading and vertical speed.
use super::{Automatics, Color, FACE, Face, GOLD, Map, Page, WHITE, disc, polar, radial};
use render::ui::Frame;
use sim::Telemetry;

const CYAN: Color = [0.24, 0.68, 0.62, 1.];
const INK: Color = [0.82, 0.85, 0.78, 1.];
/// The attitude display's ground.
pub(super) const GROUND: Color = [0.32, 0.23, 0.11, 1.];

fn scale(f: &mut Frame, x: f32, y: f32, value: f32, maximum: f32, label: &str) {
    let major = 10;
    let divisor = if label == "FT" { 100. } else { 1. };
    for n in 0..=20 {
        let a = -140. + n as f32 * 14.;
        radial(
            f,
            x,
            y,
            a,
            if n % major == 0 { 19. } else { 22. },
            24.,
            0.9,
            WHITE,
        );
        if n % major == 0 {
            let [tx, ty] = polar(x, y, 19., a);
            Face::Display.centered(
                f,
                tx,
                ty - 4.,
                8.,
                &format!("{:.0}", maximum * n as f32 / (20. * divisor)),
                INK,
            );
        }
    }
    radial(
        f,
        x,
        y,
        -140. + 280. * value.clamp(0., maximum) / maximum,
        6.,
        21.,
        1.2,
        WHITE,
    );
    f.rect(x - 20., y - 7., 40., 16., FACE);
    for sign in [-1., 1.] {
        f.line([x + sign * 18., y - 6.], [x + sign * 18., y + 7.], 0.7, INK);
    }
    Face::Display.centered(f, x, y - 5., 10., &format!("{value:.0}"), WHITE);
    Face::Display.centered(f, x, y + 30., 8., label, CYAN);
}

/// The pitch ladder's scale: degrees of pitch across the attitude
/// display's radius.
const LADDER_SPAN: f32 = 35.;

/// What the pitch ladder shows at `d` degrees above where the nose
/// points' heading meets the horizon, measured along the great circle
/// through the zenith: the elevation there. Past 90 the ladder goes on
/// over the zenith and down the far side, where 100 is 80 seen from
/// behind; drawn for `d` over -180 to 180 the picture at Euler angles
/// (pitch, roll) and at (180 - pitch, roll + 180), which are one
/// attitude, is the same, and a loop over the top has no step in it.
fn elevation(d: f32) -> f32 {
    if d > 90. {
        180. - d
    } else if d < -90. {
        -180. - d
    } else {
        d
    }
}

/// The round attitude display: the sky and the ground, and the pitch
/// ladder from the nadir to the zenith as on the aircraft's PFD, rungs
/// every 2.5 degrees within 20 of the horizon and every 5 beyond,
/// labelled each 10 to 80, the zenith a ring and the nadir a crossed
/// ring.
fn attitude(f: &mut Frame, x: f32, y: f32, r: f32, t: &Telemetry) {
    let k = r / LADDER_SPAN;
    let pitch = t.pitch.to_degrees() as f32 * k;
    disc(
        f,
        x,
        y,
        r,
        pitch,
        t.roll as f32,
        [super::SKY, GROUND],
    );
    let (s, c) = (t.roll as f32).sin_cos();
    // A point `u` to the right of the display's centre and `v` below it,
    // in the ladder's axes, which turn with the roll.
    let at = |u: f32, v: f32| [x + c * u + s * v, y - s * u + c * v];
    for step in -72..=72 {
        let d = step as f32 * 2.5;
        let e = elevation(d);
        let h = pitch - d * k;
        if h.abs() > r * 0.91 {
            continue;
        }
        if e.abs() == 90. {
            let ring = r * 0.07;
            for n in 0..16 {
                let (a, b) = (n as f32 / 16. * std::f32::consts::TAU, (n + 1) as f32 / 16. * std::f32::consts::TAU);
                f.line(at(ring * a.cos(), h + ring * a.sin()), at(ring * b.cos(), h + ring * b.sin()), 1., INK);
            }
            if e < 0. {
                f.line(at(-ring, h), at(ring, h), 1., INK);
                f.line(at(0., h - ring), at(0., h + ring), 1., INK);
            }
            continue;
        }
        let w = if e == 0. {
            (r * r - h * h).sqrt()
        } else if e % 10. == 0. {
            r * 0.23
        } else if e % 5. == 0. {
            r * 0.12
        } else if e.abs() < 20. {
            r * 0.06
        } else {
            continue;
        };
        f.line(at(-w, h), at(w, h), 1., INK);
        // Labelled each ten, both sides, where the label is within the
        // display.
        let u = r * 0.56;
        if e != 0. && e % 10. == 0. && (u + 5.).hypot(h.abs() + 4.) < r {
            for sign in [-1., 1.] {
                let [tx, ty] = at(sign * u, h);
                Face::Display.centered(f, tx, ty - 3., 8., &format!("{:.0}", e.abs()), WHITE);
            }
        }
    }
    for angle in [-60., -30., -20., -10., 0., 10., 20., 30., 60.] {
        radial(
            f,
            x,
            y,
            angle - t.roll.to_degrees() as f32,
            r - 5.,
            r,
            0.8,
            INK,
        );
    }
    radial(f, x, y, 0., r - 10., r - 6., 1.6, GOLD);
    for sign in [-1., 1.] {
        f.line(
            [x + sign * r * 0.48, y],
            [x + sign * r * 0.10, y],
            1.6,
            GOLD,
        );
    }
    f.rect(x - 2., y - 2., 3., 3., GOLD);
}

/// The left display's screen: x, y, width and height, panel pixels.
pub(super) const MAP: [f32; 4] = [-235., 12., 206., 275.];

/// What `beside_map` puts over the map: the heading, the range and its keys,
/// `MAP`, `NAV`, the left block; and with a route `RTE` and the right block.
pub(super) const BOXES: [[f32; 4]; 7] = [
    [85., 32., 36., 15.],
    [179., 39., 27., 50.],
    [10., 2., 28., 12.],
    [88., 261., 28., 12.],
    [2., 232., 58., 26.],
    [179., 152., 27., 12.],
    [146., 232., 58., 26.],
];

/// Lettering on a black plate, its middle at `x` and its top at `y`; boxed
/// where what it names is on.
fn plate(f: &mut Frame, x: f32, y: f32, size: f32, text: &str, color: Color, boxed: bool) {
    let half = Face::Display.width(text, size) * 0.5 + 2.5;
    f.rect(x - half, y - 2., 2. * half, size + 4., FACE);
    if boxed {
        for (a, b) in [([-1., 0.], [1., 0.]), ([-1., 1.], [1., 1.]), ([-1., 0.], [-1., 1.]), ([1., 0.], [1., 1.])] {
            let at = |p: [f32; 2]| [x + p[0] * half, y - 2. + p[1] * (size + 4.)];
            f.line(at(a), at(b), 0.9, color);
        }
    }
    Face::Display.centered(f, x, y, size, text, color);
}

/// What the left display has beside its map: the heading over the rose, the
/// range with its keys at the right edge, and blocks of figures in the lower
/// corners. The soft keys' words are few, since no key is worked.
fn beside_map(f: &mut Frame, t: &Telemetry, page: &Page) {
    let [x, y, w, h] = MAP;
    let degrees = |a: f64| format!("{:03}", a.to_degrees().round() as i32 % 360);
    plate(f, x + w * 0.5, y + 34., 11., &degrees(t.heading), WHITE, true);
    plate(f, x + 24., y + 4., 8., "MAP", CYAN, true);
    plate(f, x + 102., y + h - 12., 8., "NAV", CYAN, true);
    let at = x + w - 13.;
    if page.next.is_some() {
        plate(f, at, y + 154., 8., "RTE", CYAN, true);
    }
    plate(f, at, y + 58., 10., &format!("{:.0}", page.range), WHITE, false);
    for (there, tip, base) in [(page.longer, 41., 50.), (page.shorter, 86., 77.)] {
        if there {
            f.rect(at - 7., y + f32::min(tip, base) - 2., 14., 13., FACE);
            f.polygon(&[[at, y + tip], [at + 5., y + base], [at - 5., y + base]], CYAN);
        }
    }
    let mut block = |left: f32, rows: [(&str, String); 2]| {
        f.rect(left, y + h - 43., 58., 26., FACE);
        for (i, (name, value)) in rows.iter().enumerate() {
            let top = y + h - 40. + 12. * i as f32;
            Face::Display.draw(f, left + 3., top, 8., name, CYAN);
            Face::Display.draw(f, left + 55. - Face::Display.width(value, 8.), top, 8., value, WHITE);
        }
    };
    block(x + 2., [("GS", format!("{:.0}", t.ground_speed * 1.943844)), ("TRK", page.track.map_or("---".into(), degrees))]);
    if let Some((distance, time)) = page.next {
        let miles = distance / 1852.;
        let far = if miles < 100. { format!("{miles:.1}") } else { format!("{miles:.0}") };
        let s = time.max(0.).round() as i64;
        let long = if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}H{:02}", s / 3600, s / 60 % 60) };
        block(x + w - 60., [("NM", far), ("TTG", long)]);
    }
}

pub(super) fn draw(f: &mut Frame, t: &Telemetry, a: &Automatics, map: &mut Map) {
    // Portrait 6 x 8 inch screens, recessed glass, bevelled surrounds,
    // top/bottom softkeys and tall side keys visible in the supplier photo.
    for x in [-245., 0., 245.] {
        f.rect(x - 7., -8., 240., 316., [0.025, 0.029, 0.032, 1.]);
        f.rect(x - 5., -6., 236., 312., [0.19, 0.20, 0.21, 1.]);
        f.rect(x - 3., -4., 232., 308., [0.075, 0.080, 0.085, 1.]);
        f.rect(x + 10., 12., 206., 275., [0.007, 0.011, 0.010, 1.]);
        for i in 0..6 {
            for edge in [x - 1., x + 220.] {
                let y = 38. + 40. * i as f32;
                f.rect(edge, y, 7., 16., [0.025, 0.029, 0.032, 1.]);
                f.line(
                    [edge + 1., y + 2.],
                    [edge + 5., y + 2.],
                    0.8,
                    [0.32, 0.34, 0.35, 1.],
                );
                f.line([edge + 2., y + 8.], [edge + 5., y + 8.], 1., WHITE);
            }
        }
        for i in 0..5 {
            for y in [0., 293.] {
                let bx = x + 29. + i as f32 * 39.;
                f.rect(bx, y, 10., 8., [0.025, 0.029, 0.032, 1.]);
                f.line([bx + 5., y + 2.], [bx + 5., y + 6.], 0.8, WHITE);
            }
        }
        for sx in [x + 1., x + 225.] {
            for sy in [0., 298.] {
                disc(f, sx, sy, 2.5, 0., 0., [[0.38, 0.40, 0.41, 1.]; 2]);
                f.line([sx - 1.5, sy], [sx + 1.5, sy], 0.7, FACE);
            }
        }
        let page = if x + 10. == MAP[0] { map(f, MAP) } else { None };
        if let Some(page) = page {
            beside_map(f, t, &page);
        } else if x != 0. {
            Face::Display.centered(f, x + 113., 130., 8., "MFD", [0.48, 0.53, 0.52, 1.]);
            Face::Display.centered(f, x + 113., 146., 10., "INOP", GOLD);
        }
    }
    // Knurled lower bezel controls remain decorative, like the softkeys.
    for x in [-245., 0., 245.] {
        for (kx, ky, radius) in [(x + 16., 295., 5.), (x + 41., 300., 7.)] {
            disc(f, kx, ky, radius + 1., 0., 0., [[0.24, 0.25, 0.25, 1.]; 2]);
            disc(f, kx, ky, radius, 0., 0., [[0.055, 0.061, 0.064, 1.]; 2]);
            for a in (0..360).step_by(30) {
                radial(f, kx, ky, a as f32, radius - 1.4, radius, 0.65, INK);
            }
            radial(f, kx, ky, -20., 1., radius - 1., 0.9, INK);
        }
    }
    // Round electronic attitude and round flight scales, as photographed.
    attitude(f, 113., 80., 52., t);
    scale(f, 37., 85., (t.ias * 1.943844) as f32, 400., "KIAS");
    // Altimeter pointer repeats each thousand feet; the window remains MSL feet.
    let feet = (t.altitude * 3.28084) as f32;
    scale(f, 189., 76., feet.rem_euclid(1000.), 1000., "FT");
    f.rect(168., 69., 42., 16., FACE);
    Face::Display.centered(f, 189., 71., 10., &format!("{:.0}", feet.round() + 0.), WHITE);
    let climb = (t.vertical_speed * 196.8504) as f32;
    Face::Display.centered(f, 184., 139., 8., "VS FPM", CYAN);
    Face::Display.centered(f, 184., 152., 10., &format!("{:+.0}", climb.round() + 0.), WHITE);
    f.line(
        [213., 80.],
        [213., 80. - (climb * 0.026).clamp(-55., 55.)],
        2.,
        [0.95, 0.25, 0.82, 1.],
    );
    a.draw(f, 113., 20., 40., 9.);
    let knots = |v: f64| format!("{:.0}", v * 1.943844);
    for (x, y, text) in [(37., 126., a.speed.map(knots)), (189., 119., a.altitude.map(|m| format!("{:.0}", m * 3.28084)))] {
        if let Some(text) = text {
            Face::Display.centered(f, x, y, 10., &text, CYAN);
        }
    }
    let heading = t.heading.to_degrees() as f32;
    Face::Display.centered(f, 113., 145., 8., "HDG T", CYAN);
    f.rect(94., 156., 38., 16., [0.12, 0.14, 0.14, 1.]);
    Face::Display.centered(
        f,
        113.,
        158.,
        11.,
        &format!("{:03}", heading.round() as i32 % 360),
        WHITE,
    );
    for deg in (0..360).step_by(5) {
        let a = deg as f32 - heading;
        radial(
            f,
            113.,
            226.,
            a,
            if deg % 10 == 0 { 49. } else { 53. },
            56.,
            0.75,
            WHITE,
        );
        if deg % 30 == 0 {
            let [x, y] = polar(113., 226., 42., a);
            let label = match deg {
                0 => "N".into(),
                90 => "E".into(),
                180 => "S".into(),
                270 => "W".into(),
                _ => format!("{}", deg / 10),
            };
            Face::Display.centered(f, x, y - 4.5, 9., &label, WHITE);
        }
    }
    if let Some(to) = a.heading {
        super::transport::heading_bug(f, 113., 226., 49., to.to_degrees() as f32 - heading, 180.);
    }
    radial(f, 113., 226., 0., 57., 62., 1.5, GOLD);
    f.line([113., 212.], [113., 243.], 1.5, INK);
    f.line([99., 228.], [127., 228.], 1.5, INK);
    f.line([108., 239.], [118., 239.], 1.5, INK);
    for a in (0..360).step_by(10) {
        radial(f, 113., 226., a as f32, 29., 29.7, 0.65, INK);
    }
}
