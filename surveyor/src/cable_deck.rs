//! A single longitudinal lidar profile for the two carriageways of a bridge.
//! Sample a five-metre-wide strip on the mapped roadway in five-metre bins.
//! Its median rejects vehicles and overhead cables. A bin with fewer than
//! five returns supplies no measurement.
mod axis;
mod datum;
mod lidar;
mod nadcon;

use axis::Axis;
use clap::Parser;
use geodesy::Geodetic;
use landmark::osm::Extract;
use serde_json::json;
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    /// Contiguous OSM ways along one carriageway, in travel order.
    #[arg(long, value_delimiter = ',')]
    axis: Vec<i64>,
    /// Ways sharing this deck surface, including the opposite carriageway.
    #[arg(long, value_delimiter = ',')]
    ways: Vec<i64>,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    nadcon: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(args.map).map_err(|e| e.to_string())?)?;
    let mut line = Vec::new();
    for way in args.axis {
        let mut points = map
            .line(map.way(way).ok_or("missing roadway")?)
            .ok_or("incomplete roadway")?;
        if let Some(last) = line.last() {
            if points.last() == Some(last) {
                points.reverse();
            }
            if points.first() != Some(last) {
                return Err("disconnected roadway".into());
            }
            points.remove(0);
        }
        line.extend(points);
    }
    let centreline: Vec<_> = line
        .iter()
        .map(|&(lat, lon)| Geodetic::from_degrees(lat, lon, 0.))
        .collect();
    let axis = Axis::new(&centreline, 0.);
    let steps = (axis.last() / 5.).ceil() as usize;
    let step = axis.last() / steps as f64;
    // The COPC reader bounds its strip by the input points. Densify
    // long map segments to select the chunks throughout the crossing.
    let probes: Vec<_> = (0..=steps)
        .map(|i| axis.position(i as f64 * step, 0.))
        .collect();
    let cloud = lidar::near(&args.lidar, &probes, 5., &args.geoid18)?;
    let mut bins = vec![Vec::new(); steps];
    for r in cloud.returns {
        if matches!(r.class, 7 | 9 | 18) {
            continue;
        }
        let (s, y) = axis.locate(r.lat, r.lon);
        if (0.0..axis.last()).contains(&s) && y.abs() <= 2.5 {
            bins[(s / step) as usize].push(r);
        }
    }
    let mut adjustment = nadcon::Adjustment::open(&args.nadcon)?;
    let geoid = source::load(
        &args.geoid18,
        source::Bounds {
            west: map.bounds.west,
            south: map.bounds.south,
            east: map.bounds.east,
            north: map.bounds.north,
        }
        .grown(0.01),
    )?
    .ok_or("profile outside GEOID18")?;
    let mut profile = Vec::new();
    for bin in &mut bins {
        if bin.len() < 5 {
            continue;
        }
        let middle = bin.len() / 2;
        let (_, r, _) = bin.select_nth_unstable_by(middle, |a, b| a.height.total_cmp(&b.height));
        let mut g = Geodetic {
            lat: r.lat,
            lon: r.lon,
            height: r.height,
        };
        if cloud.adjustment == datum::Nad83::Nsrs2007 {
            let raw = geodesy::wgs84_to_nad83(g);
            let (lat, lon) = (raw.lat.to_degrees(), raw.lon.to_degrees());
            let navd = raw.height - geoid.at(lat, lon).ok_or("outside GEOID18")?;
            let (lat, lon) = adjustment.horizontal(lat, lon)?;
            g = geodesy::nad83_to_wgs84(Geodetic::from_degrees(
                lat,
                lon,
                navd + geoid.at(lat, lon).ok_or("outside GEOID18")?,
            ));
        }
        profile.push([g.lat.to_degrees(), g.lon.to_degrees(), g.height]);
    }
    // At a tower most returns in a road bin can be from its crossbeam.
    // A road of 6% grade can rise at most 1.5 m in 25 m. Reject bins
    // inconsistent with the local median by more than this envelope;
    // the deck builder interpolates through the resulting short gap.
    let trusted:Vec<_>=profile.iter().enumerate().filter_map(|(i,p)| {
        let mut nearby:Vec<_>=profile[i.saturating_sub(5)..(i+6).min(profile.len())].iter().map(|p|p[2]).collect();
        nearby.sort_by(f64::total_cmp);
        ((p[2]-nearby[nearby.len()/2]).abs()<=0.06*5.*step).then_some(*p)
    }).collect();
    let profile=trusted;
    if profile.len() < 2 {
        return Err("no measured deck profile".into());
    }
    eprintln!("{} of {steps} roadway bins measured", profile.len());
    fs::write(
        args.out,
        json!({"ways":args.ways,"profile":profile}).to_string(),
    )
    .map_err(|e| e.to_string())
}
