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
    /// Separate, stacked carriageway. Its surface is this far below the measured upper slab.
    #[arg(long, requires = "deck_separation")]
    lower_way: Option<i64>,
    #[arg(long)]
    deck_separation: Option<f64>,
    /// Outermost surveyed tower outlines, ordered along the cable axis.
    #[arg(long, value_delimiter = ',', requires = "cable_offset")]
    towers: Vec<i64>,
    /// Mapped upper carriageway through a tunnel, with an exposed road at each portal.
    #[arg(long)]
    tunnel: Option<i64>,
    /// Distance from that axis to each cable plane, metres.
    #[arg(long)]
    cable_offset: Option<f64>,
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
    let mut probes: Vec<_> = (0..=steps)
        .map(|i| axis.position(i as f64 * step, 0.))
        .collect();
    let tunnel = args
        .tunnel
        .map(|id| -> Result<Axis, String> {
            let way = map
                .line(map.way(id).ok_or("missing tunnel")?)
                .ok_or("incomplete tunnel")?;
            let ends = [way.first().ok_or("empty tunnel")?, way.last().unwrap()];
            let line = Axis::new(&ends.map(|&(a, b)| Geodetic::from_degrees(a, b, 0.)), 0.);
            for s in [-12., 0., line.last(), line.last() + 12.] {
                probes.push(line.position(s, 0.));
            }
            Ok(line)
        })
        .transpose()?;
    let mut portals = [Vec::new(), Vec::new()];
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
    let cloud = lidar::near(
        &args.lidar,
        &probes,
        args.cable_offset.map_or(5., |offset| offset + 15.),
        &args.geoid18,
    )?;
    laps::lap("read roadway and structure returns");
    let mut corrected = |r: &lidar::Return| -> Result<[f64; 3], String> {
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
        Ok([g.lat.to_degrees(), g.lon.to_degrees(), g.height])
    };
    let towers: Vec<_> = args
        .towers
        .iter()
        .map(|&id| {
            let outline = map
                .line(map.way(id).ok_or("missing tower")?)
                .ok_or("incomplete tower")?;
            let corners = outline
                .strip_suffix(&outline[..1])
                .ok_or("open tower outline")?;
            Ok(Geodetic::from_degrees(
                corners.iter().map(|p| p.0).sum::<f64>() / corners.len() as f64,
                corners.iter().map(|p| p.1).sum::<f64>() / corners.len() as f64,
                0.,
            ))
        })
        .collect::<Result<_, String>>()?;
    let structure = match towers.as_slice() {
        [] => None,
        [a, b] => Some(Axis::new(&[*a, *b], 0.)),
        _ => return Err("expected two outermost tower outlines".into()),
    };
    // Pool the two parallel cable planes in five-metre station bins. Keep
    // the upper envelope and the pier returns separately from the slab.
    let mut edges = std::collections::BTreeMap::<i32, Vec<lidar::Return>>::new();
    let mut pier = [vec![], vec![]];
    let mut heads = std::collections::BTreeMap::<(i32, bool), Vec<lidar::Return>>::new();
    let mut bins = vec![Vec::new(); steps];
    for r in cloud.returns {
        if matches!(r.class, 7 | 9 | 18) {
            continue;
        }
        if let Some(line) = &tunnel {
            let (s, y) = line.locate(r.lat, r.lon);
            if y.abs() < 3. {
                // Outside each mouth: the scanner sees pavement, not the hill above it.
                if (-12. ..-4.).contains(&s) {
                    portals[0].push(r);
                }
                if (4. ..12.).contains(&(s - line.last())) {
                    portals[1].push(r);
                }
            }
        }
        if let Some(line) = &structure {
            let (s, y) = line.locate(r.lat, r.lon);
            let offset = args.cable_offset.unwrap();
            if (y.abs() - offset).abs() < 2.5 {
                edges.entry((s / 5.).floor() as i32).or_default().push(r);
            }
            // Arms project inboard of the cables. Their heads are found
            // by local peaks here, compared to the roadway in the modeller.
            if (offset - 6.0..offset - 1.5).contains(&y.abs()) {
                heads
                    .entry(((s / 2.).floor() as i32, y > 0.))
                    .or_default()
                    .push(r);
            }
            for (i, station) in [0., line.last()].into_iter().enumerate() {
                if (s - station).abs() < 4.5 && y.abs() < 16. {
                    pier[i].push(r);
                }
            }
        }
        let (s, y) = axis.locate(r.lat, r.lon);
        if (0.0..axis.last()).contains(&s) && y.abs() <= 2.5 {
            bins[(s / step) as usize].push(r);
        }
    }
    laps::lap("group returns by station");
    let mut profile = Vec::new();
    for bin in &mut bins {
        if bin.len() < 5 {
            continue;
        }
        let middle = bin.len() / 2;
        let (_, r, _) = bin.select_nth_unstable_by(middle, |a, b| a.height.total_cmp(&b.height));
        profile.push(corrected(r)?);
    }
    // At a tower most returns in a road bin can be from its crossbeam.
    // A road of 6% grade can rise at most 1.5 m in 25 m. Reject bins
    // inconsistent with the local median by more than this envelope;
    // the deck builder interpolates through the resulting short gap.
    let trusted: Vec<_> = profile
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let mut nearby: Vec<_> = profile[i.saturating_sub(5)..(i + 6).min(profile.len())]
                .iter()
                .map(|p| p[2])
                .collect();
            nearby.sort_by(f64::total_cmp);
            ((p[2] - nearby[nearby.len() / 2]).abs() <= 0.06 * 5. * step).then_some(*p)
        })
        .collect();
    let profile = trusted;
    if profile.len() < 2 {
        return Err("no measured deck profile".into());
    }
    eprintln!("{} of {steps} roadway bins measured", profile.len());
    let mut output = json!({"ways":args.ways,"profile":profile});
    if let Some(line) = tunnel {
        let mut mouths = Vec::new();
        for (i, bin) in portals.iter_mut().enumerate() {
            if bin.len() < 5 {
                return Err(format!("no exposed road at portal {i}"));
            }
            let k = bin.len() / 2;
            let (_, p, _) = bin.select_nth_unstable_by(k, |a, b| a.height.total_cmp(&b.height));
            let footprint = line.position(if i == 0 { 0. } else { line.last() }, 0.);
            mouths.push([
                footprint.lat.to_degrees(),
                footprint.lon.to_degrees(),
                corrected(p)?[2],
            ]);
        }
        output["portals"] = json!(mouths);
    }
    if let Some(lower) = args.lower_way {
        output["lower_way"] = json!(lower);
        output["deck_separation"] = json!(args.deck_separation.ok_or("missing separation")?);
    }
    if structure.is_some() {
        let mut edge = Vec::new();
        for bin in edges.values_mut().filter(|b| b.len() >= 5) {
            let k = (bin.len() - 1) * 98 / 100;
            let (_, r, _) = bin.select_nth_unstable_by(k, |a, b| a.height.total_cmp(&b.height));
            edge.push(corrected(r)?);
        }
        let mut head = Vec::new();
        for bin in heads.values() {
            if let Some(p) = bin.iter().max_by(|a, b| a.height.total_cmp(&b.height)) {
                head.push(corrected(p)?);
            }
        }
        let mut tower = Vec::new();
        for cloud in &mut pier {
            if cloud.is_empty() {
                return Err("no tower returns".into());
            }
            cloud.sort_by(|a, b| a.height.total_cmp(&b.height));
            // Pier cap: the densest horizontal 0.5 m layer in the lowest
            // quarter of the tower height. Crown: 99th percentile.
            let limit = cloud[0].height + 0.25 * (cloud.last().unwrap().height - cloud[0].height);
            let mut layers = std::collections::BTreeMap::<i32, Vec<_>>::new();
            for p in cloud.iter().take_while(|p| p.height < limit) {
                layers
                    .entry((p.height * 2.).floor() as i32)
                    .or_default()
                    .push(p);
            }
            let cap = layers
                .values()
                .max_by_key(|pts| pts.len())
                .ok_or("no pier cap")?;
            tower.push([
                corrected(cap[cap.len() / 2])?,
                corrected(&cloud[(cloud.len() - 1) * 99 / 100])?,
            ]);
        }
        output["edges"] = json!(edge);
        output["heads"] = json!(head);
        output["pier"] = json!(tower);
    }
    laps::lap("measure and transform the roadway, towers and cable sections");
    fs::write(args.out, output.to_string()).map_err(|e| e.to_string())
}
