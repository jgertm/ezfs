//! Model the National Full-Scale Aerodynamics Complex at NASA Ames.
//!
//! A closed circuit of gabled buildings contains the 40- by 80-foot tunnel.
//! The leg of the 80- by 120-foot tunnel goes from the circuit to the inlet
//! in the northwest. Steel frames stand outside the tunnel skin.
//!
//! The 2025 San Francisco Bay-Delta lidar gives the plan, the ridges and the
//! frames. NASA gives the inlet: a clear opening of 360 by 130 ft
//! (https://ntrs.nasa.gov/citations/20190000815, p. 9), 102 vanes and a
//! semicircular cowling (https://ntrs.nasa.gov/citations/20210000290), and
//! a vane chord of 16 ft (https://rotorcraft.arc.nasa.gov/Ken_Mort_Final_4.12.21.pdf,
//! p. 67). Photographs give the finishes:
//! https://commons.wikimedia.org/wiki/File:Aerial_of_the_National_Full-Scale_Aerodynamics_Complex_(ACD84-0712-15).jpg
//! https://commons.wikimedia.org/wiki/File:Side_view_of_the_80_by_120_foot_wind_tunnel_At_NASA_Ames.JPG
use clap::Parser;
use glam::{DVec2, DVec3, dvec2, dvec3};
use landmark_format::mesh::{EMBED, material};
use solid::{Row, Solid};
use std::f64::consts::{FRAC_1_SQRT_2, PI};

const SIDING: u8 = 83; // Ribbed grey sheet.
const FELT: u8 = 110; // Dark brown regional roof.
const STEEL: u8 = 53; // Silver-grey coating.
const LEG_STEEL: u8 = material::PAINTED_STEEL;
const COWLING: u8 = 67; // Pale composite shell.
const YELLOW: u8 = material::MARKING_YELLOW;
const GLASS: u8 = material::UNLIT_GLAZING;

/// Every roof falls one in three from its ridge.
const PITCH: f64 = 1. / 3.;

/// Spacing and depth of the frames outside the walls, m.
const FRAME: f64 = 7.3;
const DEPTH: f64 = 4.2;

/// A building with a ridge from south to north.
struct Gable {
    x: [f64; 2],
    y: [f64; 2],
    ridge: DVec2,
}
const fn gable(x0: f64, x1: f64, y0: f64, y1: f64, ridge: f64, height: f64) -> Gable {
    Gable { x: [x0, x1], y: [y0, y1], ridge: dvec2(ridge, height) }
}
const GABLES: [Gable; 11] = [
    gable(-20.2, 18.5, 37.5, 73., 0., 41.29),
    gable(-20.2, 19.4, -13., 37.5, 0., 41.29),
    gable(-20.9, 21.1, -46.2, -13., 0., 43.21),
    gable(-22.6, 22.6, -70.1, -46.2, 0., 45.26),
    gable(-24.7, 24.6, -105.7, -70.1, 0., 49.85),
    gable(-27.1, 27.4, -138.3, -105.7, 0., 53.45),
    gable(-27.1, 34.5, -193., -138.3, 0., 53.45),
    gable(18.5, 50.6, 37.5, 73., 34.6, 40.48),
    gable(50.6, 86.6, 37.5, 73., 69.14, 41.32),
    gable(34.5, 96.4, -193., -138.3, 69., 53.46),
    gable(42., 96.4, -138.3, -123.4, 69., 53.46),
];
/// The test section building of the 40- by 80-foot tunnel, N-222.
const TEST_BUILDING: Gable = gable(47., 103.1, -78.9, -40., 75.04, 48.71);

impl Gable {
    fn height(&self, x: f64) -> f64 {
        self.ridge.y - (x - self.ridge.x).abs() * PITCH
    }

    fn draw(&self, out: &mut Solid) {
        let [x0, x1] = self.x;
        let [y0, y1] = self.y;
        let rx = self.ridge.x;
        let [e0, top, e1] = [x0, rx, x1].map(|x| self.height(x));
        let p = |x, y| dvec2(x, y);
        out.wall(p(x1, y0), p(x1, y1), -EMBED, [e1; 2], SIDING);
        out.wall(p(x0, y1), p(x0, y0), -EMBED, [e0; 2], SIDING);
        out.wall(p(x0, y0), p(rx, y0), -EMBED, [e0, top], SIDING);
        out.wall(p(rx, y0), p(x1, y0), -EMBED, [top, e1], SIDING);
        out.wall(p(x1, y1), p(rx, y1), -EMBED, [e1, top], SIDING);
        out.wall(p(rx, y1), p(x0, y1), -EMBED, [top, e0], SIDING);
        let q = |x, y, z| dvec3(x, y, z);
        out.face([q(x1, y0, e1), q(x1, y1, e1), q(rx, y0, top), q(rx, y1, top)], FELT);
        out.face([q(x0, y1, e0), q(x0, y0, e0), q(rx, y1, top), q(rx, y0, top)], FELT);
    }
}

/// Stand steel frames outside a wall that has the building on its left.
/// `top` gives the height of the frames at a distance along the wall.
fn frames(out: &mut Solid, a: DVec2, b: DVec2, depth: f64, steel: u8, foot: f64, top: impl Fn(f64) -> f64) {
    if out.tolerance > 4. {
        return;
    }
    let fine = out.tolerance < 1.;
    let length = a.distance(b);
    let along = (b - a) / length;
    let outward = dvec2(along.y, -along.x);
    let bays = (length / FRAME).round().max(1.);
    let mut before: Option<(DVec2, f64)> = None;
    for i in 0..bays as usize {
        let s = (i as f64 + 0.5) * length / bays;
        let inner = a + along * s;
        let outer = inner + outward * depth;
        let height = top(s);
        out.strut(outer.extend(-1.), outer.extend(height - depth), 0.6, steel);
        out.strut(outer.extend(height - depth), inner.extend(height), 0.45, steel);
        if fine {
            let panels = (height / 6.).round().max(1.) as usize;
            let level = |k: usize| (height - depth) * k as f64 / panels as f64;
            for k in 1..=panels {
                out.strut(inner.extend(level(k)), outer.extend(level(k)), 0.3, steel);
                let (p, q) = if k % 2 == 0 { (inner, outer) } else { (outer, inner) };
                out.strut(p.extend(level(k - 1).max(foot)), q.extend(level(k)), 0.25, steel);
            }
        }
        // Tie each frame to the one before it at three levels.
        if let Some((last, last_height)) = before.filter(|_| fine) {
            for t in [0.33, 0.66, 1.] {
                out.strut(last.extend((last_height - depth) * t), outer.extend((height - depth) * t), 0.3, steel);
            }
        }
        before = Some((outer, height));
    }
}

/// Plan coordinates along (`u`) and across (`v`) the 80- by 120-foot leg.
/// The leg stands at 45 degrees to the circuit. `u` increases towards it.
fn leg(u: f64, v: f64) -> DVec2 {
    dvec2(u + v, v - u) * FRAC_1_SQRT_2
}
/// The centre line of the leg.
const AXIS: f64 = 12.45;

/// Station, half width of the tunnel skin and height of its roof, m.
const CONTRACTION: [[f64; 3]; 14] = [
    [-200., 54.86, 40.3], [-196., 54.8, 39.8], [-192., 52.4, 39.2], [-188., 46., 38.6], [-184., 39.6, 38.0],
    [-180., 34.2, 37.2], [-176., 30.2, 36.6], [-172., 26.8, 36.0], [-168., 24.1, 35.3], [-164., 22., 34.6],
    [-160., 20.4, 34.1], [-156., 19.2, 33.7], [-149.8, 18.3, 33.4],
    [-141.5, 18.3, 33.2],
];
/// Station and height of the top chord of the roof trusses, m.
const TOP_CHORD: [[f64; 2]; 9] = [
    [-198., 45.4], [-187., 45.2], [-181., 44.1], [-175., 42.2], [-169., 40.8], [-163., 39.5], [-157., 38.8], [-150., 38.1], [-142., 37.8],
];

fn interpolate<const N: usize>(table: &[[f64; N]], at: f64, column: usize) -> f64 {
    let k = table.partition_point(|r| r[0] < at).clamp(1, table.len() - 1);
    let (a, b) = (&table[k - 1], &table[k]);
    a[column] + (b[column] - a[column]) * ((at - a[0]) / (b[0] - a[0])).clamp(0., 1.)
}

/// The tunnel floor rises from grade at the inlet to its height on legs.
fn floor(u: f64) -> f64 {
    ((u + 192.) / 40.).clamp(0., 1.) * 4.5
}

fn inlet_leg(out: &mut Solid) {
    let fine = out.tolerance < 1.;
    let skin = material::PALE_MASONRY;
    let stations: Vec<_> = if out.tolerance < 4. {
        CONTRACTION.to_vec()
    } else {
        CONTRACTION.iter().copied().step_by(3).collect()
    };
    // Both side walls and the roof of the contraction.
    for pair in stations.windows(2) {
        let [[u0, w0, z0], [u1, w1, z1]] = [pair[0], pair[1]];
        let foot = |u: f64| if u < -190. { -EMBED } else { floor(u) };
        for side in [-1., 1.] {
            let p = [leg(u0, AXIS + side * w0), leg(u1, AXIS + side * w1)];
            let (f, z) = ([foot(u0), foot(u1)], [z0, z1]);
            let (i, j) = if side < 0. { (0, 1) } else { (1, 0) };
            out.face([p[i].extend(f[i]), p[j].extend(f[j]), p[i].extend(z[i]), p[j].extend(z[j])], skin);
        }
        let q = |u, w, z| leg(u, AXIS + w).extend(z);
        out.face([q(u0, -w0, z0), q(u1, -w1, z1), q(u0, w0, z0), q(u1, w1, z1)], material::CONCRETE);
        out.face([q(u0, w0, floor(u0)), q(u1, w1, floor(u1)), q(u0, -w0, floor(u0)), q(u1, -w1, floor(u1))], material::ROOFING);
    }
    // The test section and the diffuser under one cover, which is narrower
    // past the crane. The end follows the circuit wall.
    let end = |v: f64| -19. / FRAC_1_SQRT_2 - v;
    let (start, narrow, w) = (-141.5, -81., 18.3);
    let box_foot = 4.5;
    let [a, b] = [leg(start, AXIS - w), leg(end(AXIS - w), AXIS - w)];
    let [d, c] = [leg(start, AXIS + w), leg(end(AXIS + w), AXIS + w)];
    out.wall(a, b, box_foot, [34.5; 2], skin);
    out.wall(c, d, box_foot, [34.5; 2], skin);
    out.face([d.extend(box_foot), c.extend(box_foot), a.extend(box_foot), b.extend(box_foot)], material::ROOFING);
    let (ridge, fascia) = (39.4, 34.4);
    let roof = |v: f64| ridge - (v - AXIS).abs() * 2. / 23.7;
    for (from, to, cover, sheet) in [(start, Some(narrow), 23.7, FELT), (narrow, None, 21., material::ROOFING)] {
        let eave = roof(AXIS + cover);
        let at = |v: f64| [leg(from, v), leg(to.unwrap_or(end(v)), v)];
        let [a, b] = at(AXIS - cover);
        let [d, c] = at(AXIS + cover);
        let [r0, r1] = at(AXIS);
        out.wall(a, b, fascia, [eave; 2], LEG_STEEL);
        out.wall(c, d, fascia, [eave; 2], LEG_STEEL);
        out.wall(d, r0, fascia, [eave, ridge], LEG_STEEL);
        out.wall(r0, a, fascia, [ridge, eave], LEG_STEEL);
        out.wall(b, r1, fascia, [eave, ridge], LEG_STEEL);
        out.wall(r1, c, fascia, [ridge, eave], LEG_STEEL);
        out.face([a.extend(eave), b.extend(eave), r0.extend(ridge), r1.extend(ridge)], sheet);
        out.face([c.extend(eave), d.extend(eave), r1.extend(ridge), r0.extend(ridge)], sheet);
        out.face([d.extend(fascia), c.extend(fascia), a.extend(fascia), b.extend(fascia)], LEG_STEEL);
    }
    // The tall doors where the crane puts a model in the test section.
    if out.tolerance < 4. {
        let v = AXIS + w + 0.3;
        for k in 0..2 {
            let u = -127. + 21.5 * k as f64;
            out.wall(leg(u + 21., v), leg(u, v), 5., [34.; 2], material::GALVANIZED_STEEL);
        }
    }
    // Frames outside the skin.
    let depth = 5.1;
    for side in [-1., 1.] {
        let mut line: Vec<(f64, f64)> = CONTRACTION.iter().skip(1).map(|r| (r[0], AXIS + side * r[1])).collect();
        let far = end(AXIS + side * (w + depth)) - 2.;
        line.push((-128., AXIS + side * w));
        line.push((-83., AXIS + side * w));
        line.push((far, AXIS + side * w));
        // Merge the short steps of the contraction to one frame spacing.
        let mut sparse = vec![line[0]];
        for &p in &line[1..] {
            let q = *sparse.last().unwrap();
            if (p.0 - q.0).hypot(p.1 - q.1) > FRAME * 0.8 || p.0 >= -128. {
                sparse.push(p);
            }
        }
        for pair in sparse.windows(2) {
            let (p, q) = if side < 0. { (pair[0], pair[1]) } else { (pair[1], pair[0]) };
            let (a, b) = (leg(p.0, p.1), leg(q.0, q.1));
            let length = a.distance(b);
            let open = pair[0].0 >= -128. && pair[1].0 <= -83.;
            frames(out, a, b, depth, LEG_STEEL, 0., |s| {
                let u = p.0 + (q.0 - p.0) * s / length;
                if open {
                    22.
                } else if u < start {
                    interpolate(&TOP_CHORD, u, 1)
                } else {
                    fascia
                }
            });
        }
    }
    // Trusses along the roof of the contraction.
    if out.tolerance < 4. {
        for k in -7..=7_i32 {
            let offset = f64::from(k) * FRAME;
            let inside = |u: f64| offset.abs() < interpolate(&CONTRACTION, u, 1) + 3.;
            for pair in TOP_CHORD.windows(2) {
                let [[u0, z0], [u1, z1]] = [pair[0], pair[1]];
                if !inside(u1) {
                    break;
                }
                let p = |u, z| leg(u, AXIS + offset).extend(z);
                out.strut(p(u0, z0), p(u1, z1), 0.6, LEG_STEEL);
                if fine {
                    let roof = interpolate(&CONTRACTION, u1, 2);
                    out.strut(p(u1, z1), p(u1, roof), 0.35, LEG_STEEL);
                    out.strut(p(u0, z0), p(u1, roof), 0.3, LEG_STEEL);
                }
            }
        }
    }
    mouth(out);
}

fn mouth(out: &mut Solid) {
    let half = 360. * 0.3048 / 2.;
    let height = 130. * 0.3048;
    let sill = 1.;
    let lintel = sill + height;
    let radius = 5.;
    let centre = -202.8;
    // The cowling is half a pipe with straight sides back to the skin.
    let steps = if out.tolerance < 1. { 12 } else if out.tolerance < 4. { 6 } else { 2 };
    let mut section = vec![(radius, 3.8, DVec2::X)];
    section.extend((0..=steps).map(|i| {
        let a = PI * i as f64 / steps as f64;
        (radius * a.cos(), -radius * a.sin(), dvec2(a.cos(), -a.sin()))
    }));
    section.push((-radius, 3.8, DVec2::NEG_X));
    let (jamb, beam) = (half + radius, lintel + radius);
    for (outward, along) in [(dvec2(-1., 0.), [-EMBED, beam]), (dvec2(0., 1.), [-jamb, jamb]), (dvec2(1., 0.), [beam, -EMBED])] {
        // The three lengths meet in mitred corners.
        let rows: Vec<_> = section
            .iter()
            .rev()
            .map(|&(offset, u, n)| {
                let end = |t: f64| {
                    let (v, z) = if outward.y > 0. {
                        (t + t.signum() * offset, beam + offset)
                    } else {
                        (outward.x * (jamb + offset), if t > 0. { t + offset } else { t })
                    };
                    leg(centre + u, AXIS + v).extend(z)
                };
                let d = leg(n.y, outward.x * n.x).extend(outward.y * n.x);
                Row { ends: along.map(end), normal: Some(d), along: u - offset }
            })
            .collect();
        // Turn the rows so that each patch faces out of the pipe.
        let lift = rows[1].ends[0] - rows[0].ends[0];
        let side = rows[0].ends[1] - rows[0].ends[0];
        let outside = side.cross(lift).dot(rows[0].normal.unwrap()) > 0.;
        let rows: Vec<_> = if outside {
            rows
        } else {
            rows.into_iter().map(|r| Row { ends: [r.ends[1], r.ends[0]], ..r }).collect()
        };
        out.patch(&rows, COWLING, [0., 90.]);
    }
    // The back of the cowling above the roof skin.
    let back = |v: f64, z: f64| leg(centre + 3.8, AXIS + v).extend(z);
    let outer = jamb + radius;
    out.face([back(-outer, lintel), back(outer, lintel), back(-outer, beam + radius), back(outer, beam + radius)], COWLING);
    for side in [-1., 1.] {
        let [near, far] = if side < 0. { [-outer, -half] } else { [half, outer] };
        out.face([back(near, -EMBED), back(far, -EMBED), back(near, lintel), back(far, lintel)], COWLING);
    }
    let front = -205.;
    let chord = 16. * 0.3048;
    let at = |u: f64, v: f64| leg(u, AXIS + v);
    out.wall(at(front, half), at(front, -half), -EMBED, [sill; 2], material::CONCRETE);
    let vanes = 102;
    let pitch = 2. * half / f64::from(vanes);
    let fine = out.tolerance < 1.;
    let near = out.tolerance < 4.;
    // The gaps are dark. The most distant level shows their mean with the edges.
    let depth = if fine { chord } else { 0.5 };
    let gap = if near { material::ROOFING } else { LEG_STEEL };
    out.wall(at(front + depth, half), at(front + depth, -half), sill, [lintel; 2], gap);
    out.face([at(front, half).extend(sill), at(front, -half).extend(sill), at(front + depth, half).extend(sill), at(front + depth, -half).extend(sill)], material::CONCRETE);
    if near {
        for i in 0..vanes {
            let v = -half + (f64::from(i) + 0.5) * pitch;
            let t = 0.1524; // The vanes are 12 in thick.
            let top = [lintel; 2];
            out.wall(at(front, v + t), at(front, v - t), sill, top, material::GALVANIZED_STEEL);
            if fine {
                // Daylight does not reach far between the vanes.
                out.wall(at(front, v - t), at(front + chord, v - t), sill, top, LEG_STEEL);
                out.wall(at(front + chord, v + t), at(front, v + t), sill, top, LEG_STEEL);
            }
        }
    }
    if out.tolerance < 4. {
        for v in [7.5, 20.2] {
            out.strut(at(front - 0.3, v).extend(sill), at(front - 0.3, v).extend(lintel), 0.9, STEEL);
        }
    }
}

/// Low flat-topped ducts join the test building to the circuit. Each row has
/// the station, the west wall, the east wall and the roof height, m.
const NORTH_DUCT: [[f64; 4]; 2] = [[-40., 53.2, 82.6, 26.8], [37.5, 52.2, 86.3, 30.4]];
const SOUTH_DUCT: [[f64; 4]; 7] = [
    [-123.4, 42.5, 96.2, 40.2], [-117., 45.6, 92.9, 37.1], [-112., 48., 90.2, 33.6], [-107., 50.4, 87.4, 30.2],
    [-102., 53., 84.8, 28.3], [-92., 55., 83.2, 26.5], [-78.9, 57.2, 81.2, 26.],
];

fn duct(out: &mut Solid, rows: &[[f64; 4]]) {
    for pair in rows.windows(2) {
        let [[y0, a0, b0, z0], [y1, a1, b1, z1]] = [pair[0], pair[1]];
        out.wall(dvec2(b0, y0), dvec2(b1, y1), -EMBED, [z0, z1], SIDING);
        out.wall(dvec2(a1, y1), dvec2(a0, y0), -EMBED, [z1, z0], SIDING);
        out.face([dvec3(b0, y0, z0), dvec3(b1, y1, z1), dvec3(a0, y0, z0), dvec3(a1, y1, z1)], material::CONCRETE);
    }
    if out.tolerance > 4. {
        return;
    }
    // A portal of steel goes over the duct at each frame.
    let (lo, hi) = (rows[0][0], rows[rows.len() - 1][0]);
    let count = ((hi - lo) / FRAME).round() as usize;
    let rise = 1.9;
    let spine = |y: f64| [1, 2, 3].map(|c| interpolate(rows, y, c));
    let station = |i: usize| lo + (i as f64 + 0.5) * (hi - lo) / count as f64;
    for i in 0..count {
        let y = station(i);
        let [a, b, z] = spine(y);
        let (a, b, z) = (a - 1.4, b + 1.4, z + rise);
        out.strut(dvec3(a, y, -1.), dvec3(a, y, z), 0.6, STEEL);
        out.strut(dvec3(b, y, -1.), dvec3(b, y, z), 0.6, STEEL);
        out.strut(dvec3(a, y, z), dvec3(b, y, z), 0.6, STEEL);
        if out.tolerance < 1. && i + 1 < count {
            let next = station(i + 1);
            let [c, d, top] = spine(next);
            let (c, d, top) = (c - 1.4, d + 1.4, top + rise);
            for t in [0., 0.5, 1.] {
                out.strut(dvec3(a + (b - a) * t, y, z), dvec3(c + (d - c) * t, next, top), 0.4, STEEL);
            }
            for t in [0.35, 0.7] {
                out.strut(dvec3(a, y, z * t), dvec3(c, next, top * t), 0.3, STEEL);
                out.strut(dvec3(b, y, z * t), dvec3(d, next, top * t), 0.3, STEEL);
            }
        }
    }
}

fn water_tower(out: &mut Solid) {
    let centre = dvec2(36.3, 17.6);
    let sides = if out.tolerance < 1. { 16 } else { 8 };
    let at = |r: f64, a: f64, z: f64| (centre + DVec2::from_angle(a) * r).extend(z);
    let section = [[1., 30.6], [6., 31.6], [6., 43.6], [6.4, 45.8], [0.4, 48.5]];
    for i in 0..sides {
        let [a, b] = [i, i + 1].map(|k| 2. * PI * k as f64 / sides as f64);
        for pair in section.windows(2) {
            let [[r0, z0], [r1, z1]] = [pair[0], pair[1]];
            out.face([at(r0, a, z0), at(r0, b, z0), at(r1, a, z1), at(r1, b, z1)], COWLING);
        }
    }
    if out.tolerance < 4. {
        for i in 0..6 {
            let a = PI * f64::from(i) / 3.;
            let foot = |a: f64| at(11.8, a, -1.);
            let head = |a: f64| at(7., a, 31.6);
            out.strut(foot(a), head(a), 0.6, STEEL);
            for t in [0.33, 0.66, 1.] {
                let b = a + PI / 3.;
                out.strut(foot(a).lerp(head(a), t), foot(b).lerp(head(b), t), 0.3, STEEL);
            }
        }
    }
}

/// The crane that puts models into the test section, where the survey saw it.
fn crane(out: &mut Solid) {
    if out.tolerance > 4. {
        return;
    }
    let (u, v) = ([-124., -95.], [62.5, 70.9]);
    let p = |u: f64, v: f64, z: f64| leg(u, v).extend(z);
    for u in u {
        for (v, foot) in [(v[0], v[0] - 2.), (v[1], v[1] + 2.)] {
            out.strut(p(u, foot, 1.), p(u, v, 28.), 1.7, YELLOW);
        }
        for z in [1.2, 15., 28.9] {
            let spread = 2. * (1. - z / 28_f64).max(0.);
            out.strut(p(u, v[0] - spread, z), p(u, v[1] + spread, z), 1.5, YELLOW);
        }
    }
    for v in v {
        out.strut(p(u[0] - 1., v, 29.2), p(u[1] + 1., v, 29.2), 2.6, YELLOW);
    }
}

fn complex(out: &mut Solid) {
    for g in GABLES.iter().chain([&TEST_BUILDING]) {
        g.draw(out);
    }
    duct(out, &NORTH_DUCT);
    duct(out, &SOUTH_DUCT);
    out.block(dvec3(-28.4, -47., -EMBED), dvec3(-20., -37.5, 43.4), SIDING);
    inlet_leg(out);
    water_tower(out);
    crane(out);
    // Frames on the outside of the circuit. Each run keeps the walls on its left.
    let run = |out: &mut Solid, a: [f64; 2], b: [f64; 2], depth: f64, top: f64| {
        frames(out, DVec2::from_array(a), DVec2::from_array(b), depth, STEEL, 0., |_| top);
    };
    run(out, [-27.1, -193.], [96.4, -193.], DEPTH, 41.);
    run(out, [96.4, -193.], [96.4, -123.4], DEPTH, 43.);
    run(out, [86.6, 37.5], [86.6, 73.], 2.4, 34.);
    run(out, [86.6, 73.], [-20.2, 73.], 1.8, 34.);
    run(out, [-20.2, -13.], [-20.2, -4.], 2.4, 33.);
    run(out, [-22.6, -47.], [-22.6, -70.1], DEPTH, 37.);
    run(out, [-24.7, -70.1], [-24.7, -105.7], DEPTH, 41.);
    run(out, [-27.1, -105.7], [-27.1, -193.], DEPTH, 43.);
    run(out, [27.4, -138.3], [27.4, -105.7], DEPTH, 43.);
    run(out, [24.6, -105.7], [24.6, -70.1], DEPTH, 41.);
    run(out, [22.6, -70.1], [22.6, -46.2], DEPTH, 37.);
    run(out, [19.4, -13.], [19.4, 37.5], 2.4, 34.);
    if out.tolerance < 4. {
        // Windows of the test building, the drive offices and the north wall.
        let north = |x0: f64, x1: f64, y: f64, z: [f64; 2]| {
            [dvec3(x1, y, z[0]), dvec3(x0, y, z[0]), dvec3(x1, y, z[1]), dvec3(x0, y, z[1])]
        };
        out.face(north(58., 92., -39.9, [31., 34.]), GLASS);
        out.panes(north(-19., 85., 73.1, [1.2, 4.2]), material::OFFICE_STRIP, [40., 1.]);
        for x in [0., 34.6, 69.1] {
            out.face(north(x - 5., x + 5., 73.1, [22., 25.]), GLASS);
        }
        // Vane set seven, the louvers of the exhaust in the south wall.
        let slats = if out.tolerance < 1. { 22 } else { 1 };
        let rise = 33. / f64::from(slats);
        for k in 0..slats {
            let z = 3. + f64::from(k) * rise;
            let shade = if slats == 1 { material::CONCRETE } else { material::ROOFING };
            let open = if slats == 1 { rise } else { rise * 0.55 };
            let y = -193.1;
            let louver = |x: f64, z: f64| -> DVec3 { dvec3(x, y, z) };
            out.face([louver(-25., z), louver(94., z), louver(-25., z + open), louver(94., z + open)], shade);
        }
    }
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), complex)
}
