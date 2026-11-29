//! Measure the open rotunda, its flanking colonnades and the curved hall.
//! Coordinates are in the site's east/north/up tangent frame.
mod datum;
mod lidar;
use clap::Parser;
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::{mesh::material, osm::Extract, plan::{Plan, inside}};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    drum: i64,
    #[arg(long)]
    dome: i64,
    #[arg(long)]
    rim: i64,
    #[arg(long)]
    hall: i64,
    #[arg(long, required = true)]
    colonnade: Vec<i64>,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    columns: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}
fn q(values: impl Iterator<Item = f64>, fraction: f64) -> Result<f64, String> {
    let mut v: Vec<_> = values.collect();
    if v.is_empty() {
        return Err("empty architectural section".into());
    }
    let i = ((v.len() - 1) as f64 * fraction).round() as usize;
    Ok(*v.select_nth_unstable_by(i, f64::total_cmp).1)
}
// Contiguous occupied square-metre cells in a horizontal slice of the cloud.
fn groups(points: impl Iterator<Item = DVec2>) -> Vec<Vec<DVec2>> {
    let mut cells = BTreeMap::<(i32, i32), Vec<DVec2>>::new();
    for p in points {
        cells
            .entry((p.x.floor() as i32, p.y.floor() as i32))
            .or_default()
            .push(p);
    }
    let mut groups = Vec::new();
    while let Some(&key) = cells.keys().next() {
        let mut todo = vec![key];
        let mut part = Vec::new();
        while let Some((x, y)) = todo.pop() {
            if let Some(mut ps) = cells.remove(&(x, y)) {
                part.append(&mut ps);
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        todo.push((x + dx, y + dy));
                    }
                }
            }
        }
        groups.push(part);
    }
    groups.sort_by_key(|p| std::cmp::Reverse(p.len()));
    groups
}
fn box_for(points: &[DVec2]) -> (DVec2, DVec2) {
    points.iter().fold(
        (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
        |(a, b), &p| (a.min(p), b.max(p)),
    )
}
fn course(ring: &[DVec2], bottom: f64, top: f64, mat: u8) -> Value {
    json!({"outline":ring,"bottom":bottom,"top":top,"material":mat})
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(a.map).map_err(|e| e.to_string())?)?;
    let outline = |id| {
        map.way(id)
            .and_then(|w| map.line(w))
            .ok_or(format!("incomplete way {id}"))
    };
    let mut shell = outline(a.dome)?;
    shell.pop();
    let mean = shell
        .iter()
        .fold(DVec2::ZERO, |s, &(x, y)| s + DVec2::new(x, y))
        / shell.len() as f64;
    let plan = Plan::at(Geodetic::from_degrees(mean.x, mean.y, 0.));
    let ring = |id| -> Result<Vec<DVec2>, String> {
        let mut r = outline(id)?;
        if r.pop() != r.first().copied() {
            return Err(format!("open way {id}"));
        }
        Ok(r.into_iter()
            .map(|(x, y)| {
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(x, y, 0.)))
                    .truncate()
            })
            .collect())
    };
    let mut owned = vec![a.drum, a.dome, a.rim, a.hall];
    owned.extend(&a.colonnade);
    let rings = owned
        .iter()
        .map(|&id| ring(id))
        .collect::<Result<Vec<_>, _>>()?;
    let (lo, hi) = box_for(&rings.iter().flatten().copied().collect::<Vec<_>>());
    let cloud = lidar::within(
        &a.lidar,
        &plan,
        [lo.x - 5., lo.y - 5., hi.x + 5., hi.y + 5.],
        &a.geoid18,
    )?;
    if cloud.adjustment != datum::Nad83::Adjustment2011 {
        return Err("expected NAD83(2011)".into());
    }
    let xyz = |r: &lidar::Return| {
        plan.of(geodesy::to_ecef(Geodetic {
            lat: r.lat,
            lon: r.lon,
            height: r.height,
        }))
    };
    let ground = q(
        cloud
            .returns
            .iter()
            .filter(|p| p.class == 2)
            .map(xyz)
            .filter(|p| p.truncate().length() < 40.)
            .map(|p| p.z),
        0.5,
    )?;
    let buildings: Vec<_> = cloud
        .returns
        .iter()
        .filter(|p| p.class == 6)
        .map(xyz)
        .collect();
    let select = |r: &[DVec2]| {
        let (lo, hi) = box_for(r);
        let poly: Vec<_> = r.iter().map(|p| p.to_array()).collect();
        buildings
            .iter()
            .copied()
            .filter(|p| {
                let v = p.truncate();
                v.cmpge(lo).all() && v.cmple(hi).all() && inside(&poly, v)
            })
            .collect::<Vec<_>>()
    };
    let drum = select(&rings[0]);
    let apex = q(drum.iter().map(|p| p.z), 0.999)?;
    let caps: Vec<_> = drum
        .iter()
        .filter(|p| p.z > apex - 0.15)
        .map(|p| p.truncate())
        .collect();
    let centre = caps.iter().sum::<DVec2>() / caps.len() as f64;
    let radius = q(rings[1].iter().map(|p| p.distance(centre)), 0.5)?;
    let rim = q(rings[2].iter().map(|p| p.distance(centre)), 0.5)?;
    let mut profile = vec![[0., apex - ground]];
    for i in 1..=radius.ceil() as usize {
        let r = (i as f64).min(radius);
        let z = q(
            drum.iter()
                .filter(|p| (p.truncate().distance(centre) - r).abs() < 0.5)
                .map(|p| p.z),
            0.5,
        )?;
        profile.push([r, z - ground]);
    }
    let stone = material::BUFF_STONE;
    let height = apex - ground;
    let band = |lo: f64, hi: f64| {
        drum.iter()
            .filter(move |p| (lo..hi).contains(&((p.z - ground) / height)))
            .map(|p| p.truncate())
    };
    let clusters = groups(band(0.14, 0.29));
    let mut piers = Vec::new();
    for part in clusters.iter().take(8) {
        let (l, h) = box_for(part);
        let p = (l + h) / 2.;
        piers.push((p, (h - l).max_element()));
    }
    if piers.len() != 8 {
        return Err("eight rotunda pier clusters required".into());
    }
    piers.sort_by(|a, b| {
        (a.0 - centre)
            .to_angle()
            .total_cmp(&(b.0 - centre).to_angle())
    });
    let pier_radius = q(piers.iter().map(|p| p.0.distance(centre)), 0.5)?;
    let pier_width = q(piers.iter().map(|p| p.1), 0.5)?;
    let level = |r: f64, f| {
        q(
            drum.iter()
                .filter(|p| {
                    (p.truncate().distance(centre) - r).abs() < 1. && p.z > ground + height * 0.5
                })
                .map(|p| p.z),
            f,
        )
    };
    let cornice = level(pier_radius * 0.88, 0.5)?;
    let crown = level(rim, 0.6)?;
    let mut courses = Vec::new();
    let mut columns = Vec::new();
    let mut arches = Vec::new();
    let corners: Vec<_> = piers
        .iter()
        .map(|p| centre + (p.0 - centre).normalize() * pier_radius)
        .collect();
    courses.push(course(&corners, cornice, crown, stone));
    let mut section = Vec::new();
    section.push(json!([
        [rim, crown - ground],
        [radius, profile.last().unwrap()[1]],
        stone
    ]));
    // City landmark nomination, photos 2–4: warm restored dome above the buff rotunda.
    const ROTUNDA_DOME: u8 = 63;
    for pair in profile.windows(2) {
        section.push(json!([pair[1], pair[0], ROTUNDA_DOME]));
    }
    let towers =
        vec![json!({"base":centre.extend(ground),"height":height,"surfaces":section,"struts":[]})];
    for (i, &p) in corners.iter().enumerate() {
        let dir = (p - centre).normalize();
        let tangent = dir.perp();
        let w = pier_width / 2.;
        let next = corners[(i + 1) % 8];
        let clear = (p.distance(next) - pier_width).max(0.);
        let spring = cornice - clear / 2.;
        let triangle = [
            p + dir * w + tangent * w,
            p + dir * w - tangent * w,
            p - dir * w,
        ];
        courses.push(course(&triangle, ground, cornice, stone));
        // Eight pairs outside and one interior shaft per pier (National Register section 7).
        for offset in [dir * w + tangent * w, dir * w - tangent * w, -dir * w] {
            let xy = p + offset;
            columns.push([xy.x, xy.y, ground, w * 0.45, spring - ground]);
        }
        arches.push(json!({"from":p,"to":next,"width":pier_width,"spring":spring,"crown":cornice+pier_width/4.,"clear":clear}));
    }
    let hall = select(&rings[3]);
    let lower = q(hall.iter().map(|p| p.z), 0.30)?;
    let upper = q(hall.iter().map(|p| p.z), 0.85)?;
    courses.push(course(&rings[3], ground, lower, material::ROOFING));
    // Trace the raised central roof strip in four-metre northing bands.
    let mut strips = BTreeMap::<i32, Vec<f64>>::new();
    for p in hall.iter().filter(|p| p.z > (lower + upper) / 2.) {
        strips
            .entry((p.y / 4.).floor() as i32)
            .or_default()
            .push(p.x);
    }
    let mut west = Vec::new();
    let mut east = Vec::new();
    for (row, x) in strips.iter().filter(|(_, x)| x.len() >= 30) {
        let y = (*row as f64 + 0.5) * 4.;
        west.push(DVec2::new(q(x.iter().copied(), 0.02)?, y));
        east.push(DVec2::new(q(x.iter().copied(), 0.98)?, y));
    }
    west.extend(east.into_iter().rev());
    courses.push(course(&west, lower, upper, material::ARENA_CLADDING));
    for r in &rings[4..] {
        let pts = select(r);
        let top = q(pts.iter().map(|p| p.z), 0.55)?;
        let sill = q(
            pts.iter()
                .filter(|p| p.z > ground + (top - ground) * 0.75)
                .map(|p| p.z),
            0.03,
        )?;
        courses.push(course(r, sill, top, stone));
        // Raised planter boxes locate the groups of supporting columns.
        let threshold = q(pts.iter().map(|p| p.z), 0.75)?;
        let mut sites = groups(
            pts.iter()
                .filter(|p| p.z >= threshold)
                .map(|p| p.truncate()),
        );
        if sites.is_empty() {
            return Err("colonnade has no planter returns".into());
        }
        let largest = sites[0].len();
        sites.retain(|s| s.len() >= largest / 12 && s.len() > 15);
        for site in sites {
            let (lo, hi) = box_for(&site);
            let centre = (lo + hi) / 2.;
            // Fit the axes of the box from the covariance of its returns.
            let mut xx = 0.;
            let mut yy = 0.;
            let mut xy = 0.;
            for p in &site {
                let d = *p - centre;
                xx += d.x * d.x;
                yy += d.y * d.y;
                xy += d.x * d.y;
            }
            let axis = DVec2::from_angle(0.5 * (2. * xy).atan2(xx - yy));
            let uv: Vec<_> = site
                .iter()
                .map(|p| DVec2::new((*p - centre).dot(axis), (*p - centre).dot(axis.perp())))
                .collect();
            let (lo, hi) = box_for(&uv);
            let half = (hi - lo) / 2.;
            let radius = half.min_element() / 3.;
            let mut outline = Vec::new();
            for (u, v) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                outline.push(centre + axis * u * half.x + axis.perp() * v * half.y);
                let p = centre + axis * u * (half.x - radius) + axis.perp() * v * (half.y - radius);
                columns.push([p.x, p.y, ground, radius, sill - ground]);
            }
            let crest = q(
                pts.iter()
                    .filter(|p| p.truncate().distance(centre) < half.length())
                    .map(|p| p.z),
                0.95,
            )?;
            if crest > top {
                courses.push(course(&outline, top, crest, stone));
            }
        }
    }
    let credit = "2025 San Francisco Bay-Delta Estuary lidar, SFEI and NOAA Digital Coast";
    let data = json!({"name":"Palace of Fine Arts","plan":plan,"osm_ways":owned,"osm_relations":[],"attribution":credit,"map_credit":map.attribution,"courses":courses,"arches":arches,"towers":towers,"shell_diameter":2.*radius,"pier_diameter":2.*pier_radius,"floor":ground,"apex":apex});
    let group = json!({"name":"Palace of Fine Arts columns","plan":plan,"columns":columns,"osm_ways":[],"osm_relations":[],"map_credit":map.attribution,"attribution":credit});
    fs::write(a.out, data.to_string())
        .and_then(|_| fs::write(a.columns, group.to_string()))
        .map_err(|e| e.to_string())?;
    eprintln!(
        "Apex {height:.2} m above floor, pier circle {:.2} m, shell {:.2} m, {} shafts",
        2. * pier_radius,
        2. * radius,
        columns.len()
    );
    laps::lap("measure rotunda, pier stations, lintels and hall roof");
    Ok(())
}
