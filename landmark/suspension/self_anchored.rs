//! One continuous main cable. It leaves an east deck anchorage, crosses
//! the tower, turns around the west bent, and returns to the other east
//! anchorage. Caltrans' as-built elevation and plan are cited in the design.
use super::*;
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct Design {
    name: String,
    tower: i64,
    crown: f64,
    saddle: f64,
    base_width: f64,
    crown_width: f64,
    shaft_gap: f64,
    pedestal_width: f64,
    pedestal_height: f64,
    link_elevations: Vec<f64>,
    main_span: f64,
    back_span: f64,
    midspan_sag: [f64; 2],
    cable_diameter: f64,
    hanger_diameter: f64,
    pitch: f64,
    half_deck_width: f64,
    loop_radius: f64,
    crossbeam_interval: f64,
    crossbeam_width: f64,
    crossbeam_depth: f64,
    deck_gap: f64,
    cable_fixtures: usize,
    fixture: lights::Fixture,
    tower_beacon: String,
    cable_beacon: Beacon,
    retired: Vec<String>,
    sources: Vec<String>,
}
#[derive(Deserialize)]
struct Beacon {
    id: String,
    lat: f64,
    lon: f64,
}
#[derive(Deserialize)]
struct Elevation {
    profile: Vec<[f64; 3]>,
    direction: [f64; 2],
    tower_sea: [f64; 3],
}

/// Each of the four shaft boxes has a clipped exterior corner. Rotate
/// the same section into its quadrant; interior faces bound the 3 m gaps.
fn shaft_template(side: f32, front: f32) -> Template {
    let mut outline = [[-1., -1.], [1., -1.], [1., 0.], [0., 1.], [-1., 1.]];
    for p in &mut outline {
        p[0] *= side;
        p[1] *= -front;
    }
    if -front * side < 0. {
        outline.reverse();
    }
    let mut template = Template::default();
    for i in 0..outline.len() {
        let [a, b] = [outline[i], outline[(i + 1) % outline.len()]];
        let nx = b[1] - a[1];
        let ny = a[0] - b[0];
        let len = nx.hypot(ny);
        let n = template.vertices.len() as u16;
        for [u, v] in [a, b] {
            template.vertices.push(TemplateVertex {
                u,
                v,
                normal: [nx / len, ny / len, 0.],
                material: material::AVIATION_WHITE,
                light: 1.,
                across: u,
            });
        }
        template.edges.push([n + 1, n]);
    }
    template
}

struct Span<'a> {
    b: &'a Bridge,
    d: &'a Design,
    sea: f64,
}
impl Span<'_> {
    /// A parabola with the end, saddle and dimensioned midspan ordinate
    /// fixed. The splay follows the plane between saddle and outer girder.
    fn cable(&self, s: f64, side: f64) -> DVec3 {
        let d = self.d;
        let (len, sag) = if s < 0. {
            (d.back_span, d.midspan_sag[0])
        } else {
            (d.main_span, d.midspan_sag[1])
        };
        let f = s.abs() / len;
        let top = self.sea + d.saddle;
        let end = self.b.road(if s < 0. { -len } else { len });
        let z = top + (end - top) * f - 4. * sag * f * (1. - f);
        let half_saddle = d.crown_width / 2. - d.cable_diameter / 2.;
        let x = d.half_deck_width + (half_saddle - d.half_deck_width) * (z - end) / (top - end);
        self.b.point(s, side * x, z)
    }
    fn path(&self, t: f64) -> Vec<DVec3> {
        let d = self.d;
        let mut points = Vec::new();
        let segment = |points: &mut Vec<DVec3>, a: f64, b: f64, side: f64, sag: f64| {
            let n = (sag / t).sqrt().ceil().max(1.) as usize;
            for i in 1..=n {
                points.push(self.cable(a + (b - a) * i as f64 / n as f64, side));
            }
        };
        points.push(self.cable(d.main_span, 1.));
        segment(&mut points, d.main_span, 0., 1., d.midspan_sag[1]);
        segment(&mut points, 0., -d.back_span, 1., d.midspan_sag[0]);
        // Two 90-degree deviation saddles joined by the transverse run.
        let r = d.loop_radius;
        let turn = (std::f64::consts::FRAC_PI_2 / (2. * (1. - (t / r).min(1.)).acos()))
            .ceil()
            .max(1.) as usize;
        for side in [1., -1.] {
            for i in usize::from(side > 0.)..=turn {
                let f = i as f64 / turn as f64;
                let theta = std::f64::consts::FRAC_PI_2 * if side > 0. { f } else { 1. - f };
                let station = -d.back_span - r * theta.sin();
                let x = side * (d.half_deck_width - r + r * theta.cos());
                points.push(self.b.point(station, x, self.b.road(-d.back_span)));
            }
        }
        segment(&mut points, -d.back_span, 0., -1., d.midspan_sag[0]);
        segment(&mut points, 0., d.main_span, -1., d.midspan_sag[1]);
        points
    }
    fn model(&self, t: f64) -> Model {
        let b = self.b;
        let d = self.d;
        let mut m = empty(b, material::AVIATION_WHITE, t);
        let transverse = b.plan.east() * b.right.x + b.plan.north() * b.right.y;
        let along = b.plan.east() * b.along.x + b.plan.north() * b.along.y;
        let top = self.sea + d.crown;
        let base = self.sea + d.pedestal_height;
        member(
            &mut m,
            transverse,
            b.point(0., 0., self.sea),
            b.point(0., 0., base),
            d.pedestal_width,
            d.pedestal_width,
            true,
            true,
        );
        let shaft = |width: f64| (width - d.shaft_gap) / 2.;
        let offset = |width: f64| (width + d.shaft_gap) / 4.;
        for front in [-1., 1.] {
            for side in [-1., 1.] {
                let at = |width, z| b.point(front * offset(width), side * offset(width), z);
                member(
                    &mut m,
                    transverse,
                    at(d.base_width, base),
                    at(d.crown_width, top),
                    shaft(d.base_width),
                    shaft(d.base_width),
                    false,
                    true,
                );
                let sweep = m.sweeps.last_mut().unwrap();
                sweep.template = m.templates.len() as u16;
                m.templates.push(shaft_template(side as f32, front as f32));
                let rings = &mut sweep.rings;
                rings[2].half = [(shaft(d.crown_width) / 2.) as f32; 2];
            }
        }
        member(
            &mut m,
            transverse,
            b.point(0., 0., self.sea + d.saddle),
            b.point(0., 0., self.sea + d.saddle + d.cable_diameter),
            d.crown_width,
            d.crown_width,
            false,
            true,
        );
        if t < d.base_width {
            for &h in &d.link_elevations {
                let w = d.base_width
                    + (d.crown_width - d.base_width) * (h - d.pedestal_height)
                        / (d.crown - d.pedestal_height);
                for sign in [-1., 1.] {
                    let o = sign * offset(w);
                    member(
                        &mut m,
                        along,
                        b.point(o, -o, self.sea + h),
                        b.point(o, o, self.sea + h),
                        shaft(w),
                        shaft(w) / 2.,
                        false,
                        false,
                    );
                    member(
                        &mut m,
                        transverse,
                        b.point(-o, o, self.sea + h),
                        b.point(o, o, self.sea + h),
                        shaft(w),
                        shaft(w) / 2.,
                        false,
                        false,
                    );
                }
            }
        }
        let path = self.path(t);
        let mut distance = 0.;
        let mut rings = Vec::new();
        for (i, &p) in path.iter().enumerate() {
            let tangent =
                (path[(i + 1).min(path.len() - 1)] - path[i.saturating_sub(1)]).normalize();
            let right = tangent.cross(b.plan.up()).normalize();
            if i > 0 {
                distance += p.distance(path[i - 1]);
            }
            rings.push(Ring {
                anchor: (p - m.origin).as_vec3(),
                right: right.as_vec3(),
                up: right.cross(tangent).as_vec3(),
                half: [(d.cable_diameter / 2.) as f32; 2],
                along: distance as f32,
                light: 1.,
                shape: vec![],
                sky: vec![],
            });
        }
        m.sweeps.push(Sweep {
            template: 0,
            reach: (distance / 2.) as f32,
            rings,
        });
        if t * 2. < d.pitch {
            let mut s = -d.back_span + d.pitch;
            while s < d.main_span {
                if s.abs() > d.pitch / 2. {
                    for side in [-1., 1.] {
                        let foot = b.point(s, side * d.half_deck_width, b.road(s));
                        let cable = self.cable(s, side);
                        if cable.distance(foot) > d.cable_diameter && b.plan.of(cable).z > b.road(s)
                        {
                            member(
                                &mut m,
                                along,
                                foot,
                                cable,
                                d.hanger_diameter,
                                d.hanger_diameter,
                                false,
                                false,
                            );
                        }
                    }
                }
                s += d.pitch;
            }
        }
        if t < d.crossbeam_width {
            let mut s = -d.back_span;
            while s <= d.main_span {
                let z = b.road(s) - d.crossbeam_depth / 2.;
                member(
                    &mut m,
                    along,
                    b.point(s, -d.deck_gap / 2., z),
                    b.point(s, d.deck_gap / 2., z),
                    d.crossbeam_width,
                    d.crossbeam_depth,
                    false,
                    true,
                );
                s += d.crossbeam_interval;
            }
        }
        m
    }
}

pub(super) fn build(args: Args, map: Extract, d: Design) -> Result<(), String> {
    let e: Elevation = serde_json::from_str(&read(&args.profile)?).map_err(|e| e.to_string())?;
    let [lat, lon, h] = e.tower_sea;
    let plan = Plan::at(Geodetic::from_degrees(lat, lon, 0.));
    let along = DVec2::from_array(e.direction);
    let deck = e
        .profile
        .iter()
        .map(|&[a, b, h]| {
            let p = plan.of(earth(a, b, h));
            [p.truncate().dot(along), p.z]
        })
        .collect();
    let b = Bridge {
        plan,
        along,
        right: DVec2::new(along.y, -along.x),
        towers: vec![0.],
        tops: vec![h + d.crown],
        deck,
        parts: vec![],
        osm_ways: [d.tower].into(),
    };
    b.write_ownership(&args.ownership)?;
    let span = Span {
        b: &b,
        d: &d,
        sea: h,
    };
    let mut positions = BTreeMap::new();
    positions.insert(
        &d.tower_beacon,
        json!(b.point(0., 0., h + d.crown).to_array()),
    );
    let record = plan
        .of(earth(d.cable_beacon.lat, d.cable_beacon.lon, 0.))
        .truncate();
    let s = record.dot(along);
    if !(0.0..d.main_span).contains(&s) {
        return Err("FAA cable beacon is outside the main span".into());
    }
    let cable = span.cable(s, record.dot(b.right).signum());
    positions.insert(&d.cable_beacon.id, json!({"on_cable":cable.to_array()}));
    for id in &d.retired {
        positions.insert(id,json!({"retired":"Original eastern cantilever alignment, superstructure removed by 2017 (MTC)."}));
    }
    write(&args.positions, json!(positions).to_string())?;
    if let Some(path) = &args.summary {
        write(path,json!({"towers":[{"way":d.tower,"crown_source":"TBPOC as-built elevation, figure 1.1-2","crown_ellipsoid_m":h+d.crown}],"cable":"Single west return, anchored twice in east deck", "sources":d.sources}).to_string())?;
    }
    let mut lamps = vec![];
    for i in 0..d.cable_fixtures {
        let half = d.cable_fixtures / 2;
        let s =
            -d.back_span + (d.main_span + d.back_span) * ((i % half) as f64 + 0.5) / half as f64;
        lamps.push(lights::Light {
            what: "roadway".into(),
            at: span.cable(s, if i < half { 1. } else { -1. }).to_array(),
            ground: false,
            mount: 0.,
            facing: 0.,
            phase: 0.,
            fixture: d.fixture,
        });
    }
    let set = lights::Set {
        format: lights::FORMAT,
        name: d.name.clone(),
        attribution: vec![
            map.attribution,
            "California Department of Transportation and Bay Area Toll Authority".into(),
        ],
        lights: lamps,
        sources: d.sources.clone(),
    };
    finish(args, plan, set, |t| span.model(t))
}
