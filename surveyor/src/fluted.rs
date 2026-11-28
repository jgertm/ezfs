//! Fit the exterior of a fluted observation tower and its tiers of open arches.
mod datum;
mod lidar;
use clap::Parser;
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::mesh::material::FLOODLIT_CONCRETE;
use landmark::{airport::inside, osm::Extract, plan::Plan};
use serde_json::json;
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    tower: i64,
    #[arg(long)]
    shaft: i64,
    #[arg(long, value_delimiter = ',', required = true)]
    base: Vec<i64>,
    #[arg(long)]
    flutes: usize,
    #[arg(long)]
    arches: usize,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long, required = true)]
    lidar: Vec<PathBuf>,
    #[arg(long)]
    leaf_level: u8,
    #[arg(required = true)]
    terrain: Vec<PathBuf>,
}
fn q(samples: impl Iterator<Item = f64>, f: f64) -> Result<f64, String> {
    let mut v: Vec<_> = samples.collect();
    if v.is_empty() {
        return Err("empty tower section".into());
    }
    let i = ((v.len() - 1) as f64 * f).round() as usize;
    Ok(*v.select_nth_unstable_by(i, f64::total_cmp).1)
}
fn angle(p: DVec3) -> f64 {
    p.y.atan2(p.x)
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(a.map).map_err(|e| e.to_string())?)?;
    let way = |id| {
        map.way(id)
            .and_then(|w| map.line(w))
            .ok_or_else(|| format!("missing tower way {id}"))
    };
    let shaft = way(a.shaft)?;
    let plan = Plan::at(Geodetic::from_degrees(shaft[0].0, shaft[0].1, 0.));
    let ring = |id| -> Result<Vec<[f64; 2]>, String> {
        let mut pts = way(id)?;
        if pts.pop() != pts.first().copied() {
            return Err("open tower footprint".into());
        }
        Ok(pts
            .into_iter()
            .map(|(lat, lon)| {
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                    .truncate()
                    .to_array()
            })
            .collect())
    };
    let outer = ring(a.tower)?;
    let outline = ring(a.shaft)?;
    let mapped = outline
        .iter()
        .copied()
        .map(DVec2::from_array)
        .sum::<DVec2>()
        / outline.len() as f64;
    let radius = q(
        outline
            .iter()
            .map(|p| DVec2::from_array(*p).distance(mapped)),
        0.5,
    )?;
    let extent = outer
        .iter()
        .map(|p| DVec2::from_array(*p).distance(mapped))
        .fold(0., f64::max)
        + 4.;
    let cloud = lidar::within(
        &a.lidar,
        &plan,
        [
            mapped.x - extent,
            mapped.y - extent,
            mapped.x + extent,
            mapped.y + extent,
        ],
        &a.geoid18,
    )?;
    if cloud.adjustment != datum::Nad83::Adjustment2011 {
        return Err("expected NAD83(2011) tower lidar".into());
    }
    let xyz = |r: &lidar::Return| {
        plan.of(geodesy::to_ecef(Geodetic {
            lat: r.lat,
            lon: r.lon,
            height: r.height,
        }))
    };
    let ground: Vec<_> = cloud
        .returns
        .iter()
        .filter(|r| r.class == 2)
        .map(xyz)
        .collect();
    let object: Vec<_> = cloud
        .returns
        .iter()
        .filter(|r| matches!(r.class, 6 | 15))
        .map(xyz)
        .collect();
    // Grade follows the outside wall. Ground elsewhere in Pioneer Park drops
    // sharply down Telegraph Hill and is not a base for the tower.
    let perimeter: Vec<_> = ground
        .iter()
        .filter(|p| {
            outer
                .iter()
                .zip(outer.iter().cycle().skip(1))
                .any(|(&a, &b)| {
                    let a = DVec2::from_array(a);
                    let d = DVec2::from_array(b) - a;
                    let t = ((p.truncate() - a).dot(d) / d.length_squared()).clamp(0., 1.);
                    p.truncate().distance(a + t * d) < 2.
                })
        })
        .collect();
    let low_grade = q(perimeter.iter().map(|p| p.z), 0.02)?;
    let foot = q(
        perimeter
            .iter()
            .filter(|p| p.truncate().distance(mapped) < extent)
            .map(|p| p.z),
        0.5,
    )?;
    let cap = q(
        object
            .iter()
            .filter(|p| inside(&outline, p.truncate()))
            .map(|p| p.z),
        0.999,
    )?;
    let cap_points: Vec<_> = object
        .iter()
        .filter(|p| p.z > cap - 0.5 && p.truncate().distance(mapped) < radius * 1.5)
        .collect();
    let mid = |i: usize| -> Result<f64, String> {
        Ok(
            (q(cap_points.iter().map(|p| p[i]), 0.01)? + q(cap_points.iter().map(|p| p[i]), 0.99)?)
                / 2.,
        )
    };
    let centre = DVec2::new(mid(0)?, mid(1)?);
    // The survey classifies most lower-shaft echoes as unclassified and
    // the crown as tower. Both sample the same isolated cylindrical wall.
    let rel: Vec<_> = cloud
        .returns
        .iter()
        .filter(|r| matches!(r.class, 1 | 6 | 15))
        .map(xyz)
        .filter(|p| p.truncate().distance(centre) < radius * 1.3)
        .map(|p| p - centre.extend(foot))
        .collect();
    let height = cap - foot;
    let slice = |lo: f64, hi: f64| rel.iter().copied().filter(move |p| lo <= p.z && p.z < hi);
    let midshaft = q(
        slice(height * 0.35, height * 0.65).map(|p| p.truncate().length()),
        0.5,
    )?;
    let terrain = landmark::ground::Ground::new(&a.terrain, a.leaf_level)?;
    let mut courses = Vec::new();
    for &id in &a.base {
        let poly = ring(id)?;
        let pts = object
            .iter()
            .filter(|p| inside(&poly, p.truncate()) && !inside(&outline, p.truncate()));
        let roof = q(pts.map(|p| p.z), 0.5)?;
        // The simulator's coarser bare-earth surface can lie below the
        // surveyed terrace. Continue the foundation to the terrain on every side.
        let mut bottom = low_grade;
        for &xy in &poly {
            let g = geodesy::from_ecef(plan.position(DVec2::from_array(xy).extend(0.)));
            let height = terrain
                .height(g.lat.to_degrees(), g.lon.to_degrees())
                .ok_or("tower outside terrain")?;
            bottom = bottom.min(plan.of(geodesy::to_ecef(Geodetic { height, ..g })).z);
        }
        courses.push(json!({"outline":poly,"top":roof,"bottom":bottom,"material":17}));
    }
    // The eighth angular harmonic distinguishes eight piers from a continuous
    // wall. Follow consecutive half-metre slices with clear openings.
    let mut rows: Vec<(i32, i32)> = Vec::new();
    for k in (height * 1.35) as i32..(height * 2.) as i32 {
        let pts: Vec<_> = slice(k as f64 / 2., (k + 1) as f64 / 2.)
            .filter(|p| p.truncate().length() > midshaft * 0.70)
            .collect();
        let phase = pts
            .iter()
            .map(|p| DVec2::from_angle(angle(*p) * a.arches as f64))
            .sum::<DVec2>();
        if pts.len() >= 12 && phase.length() > 0.40 * pts.len() as f64 {
            match rows.last_mut() {
                Some((_, end)) if *end == k => *end = k + 1,
                _ => rows.push((k, k + 1)),
            }
        }
    }
    rows.retain(|&(lo, hi)| hi - lo >= 3);
    if rows.len() != 2 {
        return Err(format!("expected two open galleries, measured {rows:?}"));
    }
    let shaft_top = rows[0].0 as f64 / 2.;
    let shaft_bottom = q(
        object
            .iter()
            .filter(|p| {
                inside(&outer, p.truncate()) && p.truncate().distance(centre) > radius * 1.25
            })
            .map(|p| p.z - foot),
        0.5,
    )?;
    // Fit the taper to metre-high sections of the free shaft. Weight each
    // section equally so that extra returns from a cornice cannot widen it.
    let radii: Vec<_> = ((height * 0.28).ceil() as i32..(height * 0.66) as i32)
        .map(|k| {
            q(
                slice(k as f64, k as f64 + 1.).map(|p| p.truncate().length()),
                0.5,
            )
            .map(|r| (k as f64 + 0.5, r))
        })
        .collect::<Result<_, _>>()?;
    let slope = q(
        radii
            .iter()
            .enumerate()
            .flat_map(|(i, &(z, r))| radii[i + 1..].iter().map(move |&(h, s)| (s - r) / (h - z))),
        0.5,
    )?;
    let intercept = q(radii.iter().map(|&(h, r)| r - h * slope), 0.5)?;
    let r0 = intercept + slope * shaft_bottom;
    let r1 = intercept + slope * shaft_top;
    let harmonic: Vec<_> = slice(height * 0.30, height * 0.64)
        .filter(|p| (p.truncate().length() - midshaft).abs() < 0.7)
        .collect();
    let coeff = harmonic
        .iter()
        .map(|p| {
            DVec2::from_angle(a.flutes as f64 * angle(*p)) * (p.truncate().length() - midshaft)
        })
        .sum::<DVec2>()
        * 2.
        / harmonic.len() as f64;
    let mut arches = Vec::new();
    let mut openings = Vec::new();
    let mut surfaces = Vec::<([f64; 2], [f64; 2], u8)>::new();
    for (j, &(lo, hi)) in rows.iter().enumerate() {
        let bottom = lo as f64 / 2.;
        let ceiling = hi as f64 / 2.;
        let pts: Vec<_> = slice(bottom, ceiling)
            .filter(|p| p.truncate().length() > 0.70 * midshaft)
            .collect();
        let phase = pts
            .iter()
            .map(|p| DVec2::from_angle(a.arches as f64 * angle(*p)))
            .sum::<DVec2>()
            .to_angle()
            / a.arches as f64;
        let r = q(pts.iter().map(|p| p.truncate().length()), 0.9)?;
        let half = std::f64::consts::PI / a.arches as f64;
        let delta = q(
            pts.iter()
                .map(|p| ((angle(*p) - phase + half).rem_euclid(2. * half) - half).abs()),
            0.85,
        )?;
        let chord = 2. * r * half.sin();
        let clear = 2. * r * (half - delta).sin();
        openings.push((r, bottom, ceiling, clear, FLOODLIT_CONCRETE));
        let wall = r - q(pts.iter().map(|p| p.truncate().length()), 0.1)?;
        let end = if j + 1 < rows.len() {
            rows[j + 1].0 as f64 / 2.
        } else {
            height
        };
        let pier = |i| centre + DVec2::from_angle(phase + 2. * half * i as f64) * r;
        for i in 0..a.arches {
            let from = pier(i);
            let to = pier(i + 1);
            let side = (to - from).normalize();
            let cross = side.perp();
            let w = (chord - clear) / 2.;
            let spring = foot + ceiling - clear / 2.;
            // Each arch has half a pier at both ends below its spring.
            for (origin, direction) in [(from, side), (to, -side)] {
                let poly = [
                    origin + cross * wall / 2.,
                    origin + direction * w + cross * wall / 2.,
                    origin + direction * w - cross * wall / 2.,
                    origin - cross * wall / 2.,
                ];
                courses
                    .push(json!({"outline":poly,"bottom":foot+bottom,"top":spring,"opening":clear,"material":FLOODLIT_CONCRETE}));
            }
            arches.push(json!({"from":from,"to":to,"width":wall,"clear":clear,"spring":spring,"crown":foot+ceiling+0.12,"material":FLOODLIT_CONCRETE}));
        }
        surfaces.extend([
            ([r, ceiling], [r, end], FLOODLIT_CONCRETE),
            ([r, end], [r - wall, end], FLOODLIT_CONCRETE),
            ([r - wall, end], [r - wall, ceiling], FLOODLIT_CONCRETE),
        ]);
        if j == 0 {
            surfaces.push(([0., bottom], [r, bottom], 17));
        }
    }
    let name = &map.way(a.tower).unwrap().tags["name"];
    let mut owned = vec![a.tower, a.shaft];
    owned.extend(&a.base);
    let data = json!({"name":name,"plan":plan,"map_credit":map.attribution,"attribution":"2025 San Francisco Bay-Delta Estuary lidar, SFEI and NOAA Digital Coast",
    "osm_ways":owned,"osm_relations":[],"ground":foot,"low_grade":low_grade,"height":height,"mapped_offset":centre.distance(mapped),"courses":courses,"arches":arches,
    "shafts":[{"centre":centre,"bottom":foot+shaft_bottom,"top":foot+shaft_top,"radii":[r0,r1],"flutes":a.flutes,"phase":coeff.to_angle()/a.flutes as f64,"amplitude":coeff.length(),"material":FLOODLIT_CONCRETE}],
    "towers":[{"base":centre.extend(foot),"height":height,"surfaces":surfaces,"openings":openings,"struts":[]}]});
    eprintln!(
        "{name}: height {height:.2} m over local ground, shaft radii {r0:.2}/{r1:.2}, flute amplitude {:.3} m, gallery levels {rows:?} in half metres",
        coeff.length()
    );
    fs::write(a.out, data.to_string()).map_err(|e| e.to_string())?;
    laps::lap("measure fluted shaft and open galleries");
    Ok(())
}
