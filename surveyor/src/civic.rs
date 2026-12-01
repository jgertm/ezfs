//! Survey architectural sections in one local WGS 84 frame. Each footprint
//! reads just its own lidar window even when two landmarks share an entry.
mod civic_halls;
mod curtain_campus;
mod datum;
mod dish;
mod lidar;
use clap::{Parser, ValueEnum};
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::{
    mesh::material,
    osm::Extract,
    plan::{Plan, inside},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

#[derive(Clone, Copy, ValueEnum)]
enum Form {
    Reflector,
    Office,
    CivicWings,
    ClockHall,
    CurtainCampus,
}
#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    name: String,
    #[arg(long)]
    attribution: String,
    #[arg(long, value_enum)]
    form: Form,
    #[arg(long)]
    sections: Option<PathBuf>,
    /// Facade bays on each side of a tower, zero for continuous balconies.
    #[arg(long, value_delimiter = ',')]
    bays: Vec<usize>,
    #[arg(long, value_delimiter = ',', required = true)]
    way: Vec<i64>,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}
fn ll(map: &Extract, id: i64) -> Result<Vec<(f64, f64)>, String> {
    let mut v = map
        .way(id)
        .and_then(|w| map.line(w))
        .ok_or(format!("missing way {id}"))?;
    if v.len() < 4 || v.pop() != v.first().copied() {
        return Err(format!("open footprint {id}"));
    }
    Ok(v)
}
fn q(values: impl Iterator<Item = f64>, fraction: f64) -> Result<f64, String> {
    let mut v: Vec<_> = values.collect();
    let last = v
        .len()
        .checked_sub(1)
        .ok_or("no samples in survey section")?;
    Ok(*v
        .select_nth_unstable_by((last as f64 * fraction).round() as usize, f64::total_cmp)
        .1)
}
fn centre(points: &[DVec2]) -> DVec2 {
    points.iter().copied().sum::<DVec2>() / points.len() as f64
}
struct Site<'a> {
    map: &'a Extract,
    plan: Plan,
    args: &'a Args,
}
impl Site<'_> {
    fn ring(&self, id: i64) -> Result<Vec<DVec2>, String> {
        Ok(ll(self.map, id)?
            .into_iter()
            .map(|(lat, lon)| {
                self.plan
                    .of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                    .truncate()
            })
            .collect())
    }
    fn points(&self, ring: &[DVec2], margin: f64) -> Result<Vec<(u8, DVec3)>, String> {
        let lo = ring.iter().copied().reduce(DVec2::min).unwrap() - margin;
        let hi = ring.iter().copied().reduce(DVec2::max).unwrap() + margin;
        let cloud = lidar::within(
            &self.args.lidar,
            &self.plan,
            [lo.x, lo.y, hi.x, hi.y],
            &self.args.geoid18,
        )?;
        if cloud.adjustment != datum::Nad83::Adjustment2011 {
            return Err(cloud.crs);
        }
        Ok(cloud
            .returns
            .into_iter()
            .map(|r| {
                (
                    r.class,
                    self.plan.of(geodesy::to_ecef(Geodetic {
                        lat: r.lat,
                        lon: r.lon,
                        height: r.height,
                    })),
                )
            })
            .collect())
    }
}
fn glazed(r: &[DVec2], lo: f64, hi: f64, mat: u8, grid: [f64; 3]) -> Value {
    let mut wall = course(r, lo, hi, mat);
    wall["window_grid"] = json!(grid);
    wall
}
fn course(r: &[DVec2], lo: f64, hi: f64, mat: u8) -> Value {
    json!({"outline":r,"bottom":lo,"top":hi,"material":mat})
}
fn tower(base: DVec3, height: f64, surfaces: Vec<Value>) -> Value {
    json!({"base":base,"height":height,"surfaces":surfaces,"struts":[]})
}
fn edge(a: [f64; 2], b: [f64; 2], mat: u8) -> Value {
    json!([a, b, mat])
}
fn local(points: &[(u8, DVec3)], ring: &[DVec2], classes: &[u8]) -> Vec<DVec3> {
    let poly: Vec<_> = ring.iter().map(|p| p.to_array()).collect();
    points
        .iter()
        .filter(|(k, p)| classes.contains(k) && inside(&poly, p.truncate()))
        .map(|(_, p)| *p)
        .collect()
}
fn grade(points: &[(u8, DVec3)]) -> Result<f64, String> {
    q(
        points.iter().filter(|(k, _)| *k == 2).map(|(_, p)| p.z),
        0.5,
    )
}
fn offices(s: &Site, out: &mut Value) -> Result<(), String> {
    for (index, &id) in s.args.way.iter().enumerate() {
        let ring = s.ring(id)?;
        let points = s.points(&ring, 8.)?;
        let base = grade(&points)?;
        let roof = local(&points, &ring, &[6]);
        let z = |f| q(roof.iter().map(|p| p.z), f);
        let top = z(0.999)?;
        out["thickness"] = json!(out["thickness"].as_f64().unwrap_or(0.).max(top - base));
        let eave = z(0.50)?;
        let levels = s
            .map
            .way(id)
            .unwrap()
            .tags
            .get("building:levels")
            .ok_or("missing floor count")?
            .parse::<usize>()
            .map_err(|e| e.to_string())?;
        // The balcony/slab to glass ratio is illustrative. The floor count is mapped.
        if levels == 0 || eave <= base {
            return Err(format!("unresolved storeys for way {id}"));
        }
        let floor = (eave - base) / levels as f64;
        // 525 University has a recessed three-storey base, eleven repeated
        // bays across each facade of the shaft, and a setback penthouse.
        // City historic resource evaluation (2020), pp. 7–15.
        // https://www.paloalto.gov/files/assets/public/v/1/planning-amp-development-services/historic-preservation/historic-inventory/universityavenue_525.pdf
        let bays = s.args.bays[index];
        let ct = centre(&ring);
        let mut details = vec![];
        let cutoff = floor * 0.65;
        for i in 0..levels {
            let lo = base + floor * i as f64;
            let mid = lo + floor * 0.68;
            let inset = if bays > 0 && (i < 3 || i + 1 == levels) {
                0.86
            } else {
                1.
            };
            let perimeter = ring
                .iter()
                .map(|p| ct + (*p - ct) * inset)
                .collect::<Vec<_>>();
            details.push(json!([
                0.,
                cutoff,
                glazed(&perimeter, lo, mid, material::OFFICE_STRIP, [1., floor, bays as f64])
            ]));
            // Use the ordinary buildings' lit-window fraction and noise stream.
            // Subdivide the long slab facades into storey-sized bays where
            // the map has no window spacing. Only occupied panes emit light.
            for (side, (&a, &b)) in perimeter
                .iter()
                .zip(perimeter.iter().cycle().skip(1))
                .enumerate()
            {
                let segment = b - a;
                let count = if bays > 0 {
                    bays
                } else {
                    (segment.length() / floor).round() as usize
                };
                for j in 0..count {
                    let hash = noise::xxh32(
                        noise::BUILDING_WINDOWS.key().0,
                        &[id as u32, side as u32, i as u32, j as u32],
                    );
                    if hash as f64 / (u32::MAX as f64 + 1.) >= building::rules::LIT as f64 {
                        continue;
                    }
                    let u = a + segment * ((j as f64 + 0.15) / count as f64);
                    let v = a + segment * ((j as f64 + 0.85) / count as f64);
                    let normal = segment.normalize().perp() * 0.06;
                    let mut pane = course(
                        &[u - normal, v - normal, v + normal, u + normal],
                        lo + 0.3,
                        mid - 0.2,
                        material::OFFICE_PANE,
                    );
                    pane["opening"] = json!(u.distance(v));
                    details.push(json!([0., cutoff, pane]));
                }
            }
            details.push(json!([
                0.,
                cutoff,
                course(&ring, mid, lo + floor, material::PALE_MASONRY)
            ]));
        }
        if bays > 0 {
            for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                let edge = b - a;
                if edge.length() < 10. {
                    continue;
                }
                for j in 0..=bays {
                    let pos = a.lerp(b, j as f64 / bays as f64);
                    let tangent = edge.normalize();
                    let normal = tangent.perp();
                    let width = edge.length() / bays as f64 * 0.11;
                    let pier = [
                        pos - tangent * width - normal * 0.2,
                        pos + tangent * width - normal * 0.2,
                        pos + tangent * width + normal * 0.2,
                        pos - tangent * width + normal * 0.2,
                    ];
                    details.push(json!([
                        0.,
                        cutoff,
                        course(
                            &pier,
                            base + 3. * floor,
                            eave - floor,
                            material::PALE_MASONRY
                        )
                    ]));
                }
            }
        }
        details.push(json!([
            cutoff,
            1e10,
            glazed(&ring, base, eave, material::OFFICE_STRIP, [levels as f64, floor, bays as f64])
        ]));
        out["course_levels"].as_array_mut().unwrap().extend(details);
        let courses = out["courses"].as_array_mut().unwrap();
        // Convex hull of the returns above the main roof, eroding isolated
        // facade echoes with a one-metre raster minimum of three returns.
        let mut cells = std::collections::BTreeMap::<(i32, i32), usize>::new();
        for p in &roof {
            if p.z > (eave + top) / 2. {
                *cells
                    .entry((p.x.floor() as i32, p.y.floor() as i32))
                    .or_default() += 1
            }
        }
        let mut corners = cells
            .into_iter()
            .filter(|(_, n)| *n >= 3)
            .map(|((x, y), _)| DVec2::new(x as f64 + 0.5, y as f64 + 0.5))
            .collect::<Vec<_>>();
        let mut hull = vec![];
        fn half(pts: &[DVec2], h: &mut Vec<DVec2>) {
            let start = h.len();
            for &p in pts {
                while h.len() >= start + 2 {
                    let n = h.len();
                    if (h[n - 1] - h[n - 2]).perp_dot(p - h[n - 1]) > 0. {
                        break;
                    }
                    h.pop();
                }
                h.push(p)
            }
            h.pop();
        }
        half(&corners, &mut hull);
        corners.reverse();
        half(&corners, &mut hull);
        if hull.len() < 3 {
            return Err(format!("no penthouse section for way {id}"));
        }
        courses.push(course(&hull, eave, top, material::PALE_MASONRY));
        out["measurements"].as_array_mut().unwrap().push(
            json!({"way":id,"height":top-base,"roof":eave-base,"levels":levels,"outline":ring}),
        );
    }
    Ok(())
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    match a.form {
        Form::Office if a.bays.len() != a.way.len() => {
            return Err("one facade bay count per office footprint is required".into());
        }
        Form::Reflector if a.way.len() != 1 => {
            return Err("a reflector needs its mount outline".into());
        }
        Form::CivicWings if a.way.len() < 2 => {
            return Err("civic wings need a hall and spire outline".into());
        }
        Form::ClockHall if a.way.len() < 3 => {
            return Err("a clock hall needs a building, hall and tower tiers".into());
        }
        _ => (),
    }
    let m = Extract::from_json(&fs::read_to_string(&a.map).map_err(|e| e.to_string())?)?;
    let first = ll(&m, a.way[0])?;
    let c = first.iter().map(|(y, x)| DVec2::new(*y, *x)).sum::<DVec2>() / first.len() as f64;
    let s = Site {
        map: &m,
        args: &a,
        plan: Plan::at(Geodetic::from_degrees(c.x, c.y, 0.)),
    };
    let mut out = json!({"name":a.name,"attribution":a.attribution,"map_credit":m.attribution,"plan":s.plan,"osm_ways":a.way,"osm_relations":[],"towers":[],"courses":[],"arches":[],"measurements":[],"course_levels":[]});
    match a.form {
        Form::CurtainCampus => curtain_campus::survey(&s, &mut out)?,
        Form::Office => offices(&s, &mut out)?,
        Form::Reflector => dish::survey(&s, &mut out)?,
        Form::ClockHall => civic_halls::ferry(&s, &mut out)?,
        Form::CivicWings => civic_halls::marin(&s, &mut out)?,
    }
    laps::lap("fit exterior sections to the survey");
    fs::write(&a.out, out.to_string()).map_err(|e| e.to_string())
}
