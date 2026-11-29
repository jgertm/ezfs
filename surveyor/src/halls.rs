//! Measure the vertical section of a mapped building in a lidar cloud.
mod datum;
mod lidar;
mod local_cloud;
mod loft;
mod nadcon;
mod ruins;

use clap::Parser;
use geodesy::Geodetic;
use glam::DVec2;
use landmark::{airport::inside, osm::Extract, plan::Plan};
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    way: i64,
    /// Add the measured standing walls of a neighbouring roofless building.
    #[arg(long)]
    ruin: Option<i64>,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    attribution: String,
    #[arg(long)]
    nadcon: PathBuf,
    /// Measure a transverse shell and its width, base and crown at this station spacing in metres.
    #[arg(long)]
    station_spacing: Option<f64>,
    /// Published change in elevation per metre along a ridge directed eastward.
    #[arg(long, requires = "station_spacing", allow_hyphen_values = true)]
    eastward_grade: Option<f64>,
    /// The mapped hall has a lower exhibition hall against each side.
    #[arg(long)]
    side_halls: bool,
    #[arg(long, value_parser=["roofing","painted_metal","metal_sides"])]
    roof_surface: String,
    #[arg(long)]
    out: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(&args.map).map_err(|e| e.to_string())?)?;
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
    let extent = polygon
        .iter()
        .map(|&p| DVec2::from_array(p).abs())
        .fold(DVec2::ZERO, DVec2::max)
        + DVec2::splat(10.);
    let returns = local_cloud::measured(
        &args.lidar,
        &plan,
        [-extent.x, -extent.y, extent.x, extent.y],
        &args.geoid18,
        &args.nadcon,
    )?;
    if let Some(spacing) = args.station_spacing {
        if !spacing.is_finite() || spacing <= 0. {
            return Err("invalid hall station spacing".into());
        }
        let part = loft::survey(
            &polygon,
            &returns,
            spacing,
            &args.roof_surface,
            args.eastward_grade,
        )?;
        let data = serde_json::json!({"name":way.tags.get("name"),"osm_ways":[way.id],"osm_relations":[],"map_credit":map.attribution,"attribution":args.attribution,"plan":plan,"parts":[part]});
        laps::lap("measure longitudinal and transverse roof sections");
        return fs::write(args.out, data.to_string()).map_err(|e| e.to_string());
    }
    let mut ground = Vec::new();
    let mut building = Vec::new();
    for (class, p) in returns {
        if class == lidar::class::GROUND {
            ground.push(p.z);
        } else if !matches!(class, 7 | 9 | 18) && inside(&polygon, p.truncate()) {
            building.push(p);
        }
    }
    if ground.is_empty() || building.is_empty() {
        return Err("no ground or building elevations".into());
    }

    let base = quantile(&mut ground, 0.5);
    let mut heights: Vec<_> = building.iter().map(|p| p.z).collect();
    let crest = quantile(&mut heights, 0.99);
    let high: Vec<_> = building
        .iter()
        .filter(|p| p.z >= crest)
        .map(|p| p.truncate())
        .collect();
    let centre = high.iter().sum::<DVec2>() / high.len() as f64;
    let (mut xx, mut yy, mut xy) = (0., 0., 0.);
    for p in &high {
        let d = *p - centre;
        xx += d.x * d.x;
        yy += d.y * d.y;
        xy += d.x * d.y;
    }
    let angle = (2. * xy).atan2(xx - yy) / 2.;
    let axis = DVec2::new(angle.cos(), angle.sin());
    let across = DVec2::new(axis.y, -axis.x);
    // The median roof height in a two-metre strip through the middle
    // half of the ridge suppresses returns from the ends and walls.
    let mut along: Vec<_> = high.iter().map(|p| (*p - centre).dot(axis)).collect();
    let inner = [quantile(&mut along, 0.25), quantile(&mut along, 0.75)];
    let mut rows = std::collections::BTreeMap::<i32, (Vec<f64>, Vec<(f64, f64)>)>::new();
    for p in building {
        let d = p.truncate() - centre;
        let a = d.dot(axis);
        let b = d.dot(across);
        if p.z > base + 1. {
            let row = rows.entry((b / 2.).floor() as i32).or_default();
            row.1.push((a, p.z));
            if (inner[0]..=inner[1]).contains(&a) {
                row.0.push(p.z);
            }
        }
    }
    let mut section = Vec::new();
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    for (bin, (mut z, returns)) in rows {
        if z.len() < 5 {
            continue;
        }
        // At a vault end the parapet is higher than the interior roof,
        // and a low entrance can continue beyond it. Segment the roof
        // from those lower returns at half its local rise above ground.
        let rise = quantile(&mut z, 0.5) - base;
        let mut a: Vec<_> = returns
            .into_iter()
            .filter(|(_, h)| *h >= base + 0.5 * rise)
            .map(|(a, _)| a)
            .collect();
        section.push([(bin as f64 + 0.5) * 2., rise]);
        starts.push(quantile(&mut a, 0.01));
        ends.push(quantile(&mut a, 0.99));
    }
    if section.len() < 3 {
        return Err("too few measured roof strips".into());
    }
    let mut cuts = vec![0, section.len()];
    if args.side_halls {
        // The main roof springs above the two lower halls. Locate its
        // steepest step on each side of the measured crest.
        let middle = section
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a[1].total_cmp(&b[1]))
            .unwrap()
            .0;
        let step = |i: usize| section[i][1] - section[i - 1][1];
        let left = (2..middle)
            .max_by(|&i, &j| step(i).total_cmp(&step(j)))
            .ok_or("missing left hall")?;
        let right = (middle + 1..section.len() - 1)
            .min_by(|&i, &j| step(i).total_cmp(&step(j)))
            .ok_or("missing right hall")?;
        cuts = vec![0, left, right, section.len()];
    }
    let mut parts = Vec::new();
    for pair in cuts.windows(2) {
        let (i, j) = (pair[0], pair[1]);
        let end_positions = [
            quantile(&mut starts[i..j], 0.5),
            quantile(&mut ends[i..j], 0.5),
        ]
        .map(|a| (centre + axis * a).to_array());
        let mut profile = section[i..j].to_vec();
        // Each sample represents a two-metre strip. Extend its constant
        // edge height to its boundary so adjoining halls meet precisely.
        let last = *profile.last().unwrap();
        profile.push([last[0] + 1., last[1]]);
        profile.insert(0, [profile[0][0] - 1., profile[0][1]]);
        parts.push(serde_json::json!({"ends":end_positions,"base":base,"section":profile,"roof_surface":args.roof_surface}));
    }
    let mut ways = vec![way.id];
    if let Some(id) = args.ruin {
        parts.extend(ruins::walls(&args, &map, id, &plan)?);
        ways.push(id);
    }
    let data = serde_json::json!({"name":way.tags.get("name"),"osm_ways":ways,"osm_relations":[],"map_credit":map.attribution,"attribution":args.attribution,"plan":plan,"parts":parts});
    fs::write(
        args.out,
        serde_json::to_vec(&data).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn quantile(v: &mut [f64], fraction: f64) -> f64 {
    v.sort_unstable_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * fraction).round() as usize]
}
