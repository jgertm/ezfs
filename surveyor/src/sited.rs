//! Place the local frame of a landmark that has a measured design.
//!
//! The design gives its dimensions in metres from an origin in the grid of
//! the lidar survey. Convert the origin and a point on the axis with the
//! same datum steps as the survey returns. Measure the ground there. Keep
//! some of the returns, so that a test can compare the model with them.
mod datum;
mod lidar;

use clap::Parser;
use geodesy::{GRS80, Geodetic, TransverseMercator};
use glam::{DVec2, DVec3};
use landmark::{
    osm::Extract,
    plan::{Plan, inside},
};
use serde_json::json;
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Place a landmark design in the frame of a lidar survey")]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    name: String,
    /// Mapped buildings that the model replaces.
    #[arg(long, value_delimiter = ',', required = true)]
    way: Vec<i64>,
    /// Mapped multipolygons that the model replaces.
    #[arg(long, value_delimiter = ',')]
    relation: Vec<i64>,
    /// Mapped buildings inside the site that another model makes. The
    /// survey keeps no returns from them.
    #[arg(long, value_delimiter = ',')]
    without: Vec<i64>,
    /// UTM zone of the origin and the axis point, NAD 83(2011).
    #[arg(long)]
    zone: u8,
    /// Easting and northing of the origin, m.
    #[arg(long, num_args = 2, required = true)]
    origin: Vec<f64>,
    /// Easting and northing of a point on the axis, m.
    #[arg(long, num_args = 2, required = true)]
    axis: Vec<f64>,
    /// An obstacle of the FAA at the top of the design, and its height above
    /// the measured ground, m. The survey writes its position for the
    /// obstacle lights.
    #[arg(long, requires_all = ["tip", "positions"])]
    obstacle: Option<String>,
    #[arg(long)]
    tip: Option<f64>,
    #[arg(long)]
    positions: Option<PathBuf>,
    /// Size of the cells that each keep their highest return, m. A small
    /// building needs small cells.
    #[arg(long, default_value_t = 2.)]
    cell: f64,
    #[arg(long)]
    attribution: String,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let map = Extract::read(&args.map)?;
    let grid = TransverseMercator {
        ellipsoid: GRS80,
        central_meridian: (f64::from(args.zone) * 6. - 183.).to_radians(),
        scale: 0.9996,
        false_easting: 500_000.,
        false_northing: 0.,
    };
    let place = |p: &[f64]| {
        let (lat, lon) = grid.inverse(p[0], p[1]);
        geodesy::nad83_to_wgs84(Geodetic { lat, lon, height: 0. })
    };
    let origin = place(&args.origin);
    let plan = Plan::at(Geodetic { height: 0., ..origin });
    let north = plan.of_geodetic(place(&args.axis)).truncate().normalize();
    let outline = |&id: &i64| -> Result<Vec<[f64; 2]>, String> {
        let line = map.way(id).and_then(|w| map.line(w)).ok_or_else(|| format!("missing way {id}"))?;
        Ok(line
            .iter()
            .map(|&(lat, lon)| plan.flat(lat, lon).truncate().to_array())
            .collect())
    };
    let outlines = args.way.iter().map(outline).collect::<Result<Vec<_>, _>>()?;
    let others = args.without.iter().map(outline).collect::<Result<Vec<_>, _>>()?;
    let within = |shapes: &[Vec<[f64; 2]>], p: DVec3| shapes.iter().any(|o| inside(o, p.truncate()));
    let corners = || outlines.iter().flatten().map(|&p| DVec2::from_array(p));
    let lo = corners().reduce(DVec2::min).ok_or("no footprint")? - 10.;
    let hi = corners().reduce(DVec2::max).ok_or("no footprint")? + 10.;
    let survey = lidar::within(&args.lidar, &plan, [lo.x, lo.y, hi.x, hi.y], &args.geoid18)?;
    if survey.adjustment != datum::Nad83::Adjustment2011 {
        return Err(format!("unsupported survey datum {}", survey.crs));
    }
    let mut ground = Vec::new();
    let mut cells = BTreeMap::<(i32, i32), DVec3>::new();
    for r in &survey.returns {
        let p = plan.of_geodetic(r.geodetic());
        match r.class {
            2 => ground.push(p.z),
            // The classes split a steel exterior among building, other,
            // conductor and tower.
            1 | 6 | 14 | 15 if within(&outlines, p) && !within(&others, p) => {
                let key = ((p.x / args.cell).floor() as i32, (p.y / args.cell).floor() as i32);
                let top = cells.entry(key).or_insert(p);
                if p.z > top.z {
                    *top = p;
                }
            }
            _ => {}
        }
    }
    if ground.is_empty() || cells.is_empty() {
        return Err("no ground or building returns".into());
    }
    let middle = ground.len() / 2;
    let base = *ground.select_nth_unstable_by(middle, f64::total_cmp).1;
    if let (Some(number), Some(tip), Some(out)) = (args.obstacle, args.tip, args.positions) {
        let position = plan.position(DVec3::Z * (base + tip)).to_array();
        fs::write(out, json!({ number: position }).to_string()).map_err(|e| e.to_string())?;
    }
    laps::lap("place the frame and measure the ground");
    // Centimetres from the ground at the origin, east, north and up.
    let returns: Vec<_> = cells.values().map(|p| [p.x, p.y, p.z - base].map(|v| (v * 100.).round() as i32)).collect();
    let data = json!({
        "name": args.name, "attribution": [map.attribution, args.attribution], "plan": plan,
        "origin": [0., 0., base], "north": north.to_array(),
        "osm_ways": args.way, "osm_relations": args.relation, "returns": returns,
    });
    fs::write(args.out, data.to_string()).map_err(|e| e.to_string())
}
