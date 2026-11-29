//! Measure the vertical section of a mapped building in a lidar cloud.
mod campanile;
mod datum;
mod lidar;
mod pyramidal;

use clap::Parser;
use geodesy::Geodetic;
use glam::DVec2;
use landmark::{osm::Extract, plan::{Plan, inside}};
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    way: i64,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    attribution: String,
    /// Measure a stepped masonry tower with an octagonal belfry.
    #[arg(long, requires_all=["obstacle","positions"])]
    campanile: bool,
    /// Published height of the illuminated crown above the facade, metres.
    #[arg(long, default_value_t = 0.)]
    lit_crown: f64,
    /// The rectangular shaft through the upper floors of a square pyramid.
    #[arg(long, requires_all = ["obstacle", "positions"])]
    shaft: Option<i64>,
    #[arg(long, requires = "positions")]
    obstacle: Option<String>,
    #[arg(long, requires = "obstacle")]
    positions: Option<PathBuf>,
    #[arg(long)]
    out: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(args.map).map_err(|e| e.to_string())?)?;
    let way = map.way(args.way).ok_or("missing building")?;
    let mut boundary = map.line(way).ok_or("incomplete building")?;
    if boundary.first() != boundary.last() || boundary.len() < 4 {
        return Err("open building footprint".into());
    }
    boundary.pop();
    let mean = boundary
        .iter()
        .map(|&(x, y)| DVec2::new(x, y))
        .sum::<DVec2>()
        / boundary.len() as f64;
    let plan = Plan::at(Geodetic::from_degrees(mean.x, mean.y, 0.));
    let project = |g| plan.of(geodesy::to_ecef(g));
    let polygon: Vec<_> = boundary
        .iter()
        .map(|&(x, y)| {
            project(Geodetic::from_degrees(x, y, 0.))
                .truncate()
                .to_array()
        })
        .collect();
    // The building outline also owns the mapped facets of its crown.
    let mut owned = vec![way.id];
    for part in map.ways.iter().filter(|w| {
        w.tags.contains_key("building:part")
            && w.nodes.len() > 3
            && w.nodes.first() == w.nodes.last()
    }) {
        let points = map.line(part).ok_or("incomplete building part")?;
        let vertices = &points[..points.len() - 1];
        let middle = vertices
            .iter()
            .map(|&(lat, lon)| project(Geodetic::from_degrees(lat, lon, 0.)).truncate())
            .sum::<DVec2>()
            / vertices.len() as f64;
        if inside(&polygon, middle) {
            owned.push(part.id);
        }
    }
    let extent = polygon
        .iter()
        .map(|&p| DVec2::from_array(p).abs())
        .fold(DVec2::ZERO, DVec2::max)
        + DVec2::splat(10.);
    let survey = lidar::within(
        &args.lidar,
        &plan,
        [-extent.x, -extent.y, extent.x, extent.y],
        &args.geoid18,
    )?;
    if survey.adjustment != datum::Nad83::Adjustment2011 {
        return Err("building requires NAD83(2011)".into());
    }
    let mut ground = Vec::new();
    let mut building = Vec::new();
    for r in &survey.returns {
        let p = project(Geodetic {
            lat: r.lat,
            lon: r.lon,
            height: r.height,
        });
        if r.class == lidar::class::GROUND {
            ground.push(p.z);
        } else if !matches!(r.class, 7 | 9 | 18) && inside(&polygon, p.truncate()) {
            building.push(p);
        }
    }
    if ground.is_empty() || building.is_empty() {
        return Err("no ground or building elevations".into());
    }
    ground.sort_unstable_by(f64::total_cmp);
    building.sort_unstable_by(|a, b| a.z.total_cmp(&b.z));
    let base = ground[ground.len() / 2];
    if args.campanile {
        let (mut data, apex) = campanile::survey(&map, &owned, plan, &building, base)?;
        data["name"] = serde_json::json!(way.tags.get("name"));
        data["osm_ways"] = serde_json::json!(owned);
        data["osm_relations"] = serde_json::json!([]);
        data["map_credit"] = serde_json::json!(map.attribution);
        data["attribution"] = serde_json::json!(args.attribution);
        fs::write(args.out, data.to_string()).map_err(|e| e.to_string())?;
        let positions =
            std::collections::BTreeMap::from([(args.obstacle.unwrap(), apex.to_array())]);
        return fs::write(
            args.positions.unwrap(),
            serde_json::to_vec(&positions).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string());
    }
    if let Some(shaft_id) = args.shaft {
        if !owned.contains(&shaft_id) {
            return Err("shaft outside the building outline".into());
        }
        let shaft = map
            .line(map.way(shaft_id).ok_or("missing shaft")?)
            .ok_or("incomplete shaft")?;
        let wing: Vec<_> = shaft[..shaft.len() - 1]
            .iter()
            .map(|&(lat, lon)| project(Geodetic::from_degrees(lat, lon, 0.)).truncate())
            .collect();
        let (solids, apex) = pyramidal::survey(plan, &building, base, &wing, args.lit_crown)?;
        let data = serde_json::json!({"name":way.tags.get("name"),"osm_ways":owned,"osm_relations":[],"plan":plan,"solids":solids,"ground":base,"top":plan.of(apex).z,"lit_spire_m":args.lit_crown,"map_credit":map.attribution,"attribution":args.attribution});
        fs::write(
            args.out,
            serde_json::to_vec(&data).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let positions =
            std::collections::BTreeMap::from([(args.obstacle.unwrap(), apex.to_array())]);
        fs::write(
            args.positions.unwrap(),
            serde_json::to_vec(&positions).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        laps::lap("square facade sections, shaft roofs and spire cap");
        return Ok(());
    }
    let top = building[building.len() * 999 / 1000].z;
    // Take the 90th percentile of returns in each 8 m storey band and
    // each of 32 azimuth bins. Fill a missing direction from the nearest
    // observed height on that same bearing, retaining each facade's taper.
    let bands = ((top - base) / 8.).ceil() as usize;
    let mut samples = vec![vec![Vec::<f64>::new(); 32]; bands];
    for p in building {
        if p.z < base || p.z > top {
            continue;
        }
        let bearing = (p.y.atan2(p.x) / std::f64::consts::TAU * 32.).round() as i64;
        let level = (((p.z - base) / 8.) as usize).min(bands - 1);
        samples[level][bearing.rem_euclid(32) as usize].push(p.truncate().length());
    }
    let radii: Vec<Vec<Option<f64>>> = samples
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|mut v| {
                    v.sort_unstable_by(f64::total_cmp);
                    (v.len() >= 4).then(|| v[(v.len() - 1) * 9 / 10])
                })
                .collect()
        })
        .collect();
    let mut sections = Vec::new();
    for i in 0..bands {
        let mut ring = Vec::new();
        for j in 0..32 {
            let radius = (0..bands)
                .filter_map(|k| radii[k][j].map(|r| (k.abs_diff(i), r)))
                .min_by_key(|v| v.0)
                .ok_or("no facade returns on a bearing")?
                .1;
            ring.push(radius);
        }
        let height = (base + (i as f64 + 0.5) * 8.).min(top);
        if i == 0 {
            sections.push((base, ring.clone()));
        }
        sections.push((height, ring.clone()));
        if i == bands - 1 && height < top {
            sections.push((top, ring));
        }
    }
    if !args.lit_crown.is_finite() || !(0.0..top - base).contains(&args.lit_crown) {
        return Err("lit crown must fit inside the surveyed building".into());
    }
    let crown_base = top - args.lit_crown;
    if args.lit_crown > 0. {
        let i = sections.partition_point(|(z, _)| *z < crown_base);
        if sections[i].0 != crown_base {
            let (z0, r0) = &sections[i - 1];
            let (z1, r1) = &sections[i];
            let t = (crown_base - z0) / (z1 - z0);
            let shape = r0.iter().zip(r1).map(|(a, b)| a + (b - a) * t).collect();
            sections.insert(i, (crown_base, shape));
        }
    }
    // Salesforce Tower, structural engineers' typical storey of 14 ft 9 in
    // (CGS SMIP18 proceedings). Column bays are 45 ft wide. The lower
    // curtain's surveyed perimeter sets their number around the building.
    // https://www.conservation.ca.gov/cgs/documents/program-smi/SMIP18-Proceedings.pdf
    let radii = &sections[0].1;
    let corner = |j: usize| DVec2::from_angle(std::f64::consts::TAU * j as f64 / radii.len() as f64) * radii[j];
    let perimeter: f64 = (0..radii.len()).map(|j| corner(j).distance(corner((j + 1) % radii.len()))).sum();
    let bays = (perimeter / (45. * 0.3048)).round() as usize;
    let data = serde_json::json!({"name":way.tags.get("name"),"osm_ways":owned,"osm_relations":[],"plan":plan,"storey":14.75*0.3048,"bays":bays,"ground":base,"top":top,"crown_base":crown_base,"sections":sections,"map_credit":map.attribution,"attribution":args.attribution});
    fs::write(
        args.out,
        serde_json::to_vec(&data).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
