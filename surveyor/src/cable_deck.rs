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
    /// A second mapped roadway for measuring the two surfaces on divided approaches.
    #[arg(long, value_delimiter = ',', requires = "section_half_width")]
    parallel_axis: Vec<i64>,
    /// Ways sharing this deck surface, including the opposite carriageway.
    #[arg(long, value_delimiter = ',')]
    ways: Vec<i64>,
    /// Separate, stacked carriageway. Its surface is this far below the measured upper slab.
    #[arg(long, requires = "deck_separation")]
    lower_way: Option<i64>,
    #[arg(long)]
    deck_separation: Option<f64>,
    /// Width on each side of the axis for a through-truss exterior section.
    #[arg(long)]
    section_half_width: Option<f64>,
    /// Lidar class of lighting standards when the survey distinguishes them.
    #[arg(long, requires = "section_half_width")]
    pole_class: Option<u8>,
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

fn road_axis(map: &Extract, ways: &[i64]) -> Result<Axis, String> {
    let mut line = Vec::new();
    for &way in ways {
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
    Ok(Axis::new(&centreline, 0.))
}

/// On a divided trestle the bare deck makes isolated standards measurable
/// even in an unclassified flight. Test each carriageway independently.
/// Reject broad features, then require a repeated height and longitudinal
/// pitch: sparse single returns are common on these narrow metal heads.
fn approach_heads(
    axis: &Axis,
    parallel: &Axis,
    sections: &std::collections::BTreeMap<usize, Vec<lidar::Return>>,
    roads: [&[Vec<lidar::Return>]; 2],
    step: f64,
) -> Vec<lidar::Return> {
    let mut measured = Vec::new();
    for (j, bins) in roads.into_iter().enumerate() {
        let mut high = Vec::new();
        for (&i, points) in sections {
            let bin = &bins[i];
            if bin.len() < 5 {
                continue;
            }
            let centre = axis.position((i as f64 + 0.5) * step, 0.);
            if parallel.locate(centre.lat, centre.lon).1.abs() < 10. {
                continue;
            }
            let road = bin[bin.len() / 2].height;
            for p in points {
                let (s, y) = axis.locate(p.lat, p.lon);
                let other = parallel.locate(p.lat, p.lon).1.abs();
                let offsets = [y.abs(), other];
                if offsets[j] < 8.
                    && offsets[j] < offsets[1 - j]
                    && (4.0..15.).contains(&(p.height - road))
                {
                    high.push((s, p.height - road, *p));
                }
            }
        }
        high.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut peaks: Vec<_> = high
            .chunk_by(|a, b| b.0 - a.0 < 2.)
            .filter(|g| g.last().unwrap().0 - g[0].0 < 5.)
            .map(|g| *g.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap())
            .collect();
        if peaks.len() < 4 {
            continue;
        }
        let mut heights: Vec<_> = peaks.iter().map(|p| p.1).collect();
        heights.sort_by(f64::total_cmp);
        let mount = heights[heights.len() / 2];
        peaks.retain(|p| (p.1 - mount).abs() < 0.1 * mount);
        let mut gaps: Vec<_> = peaks.windows(2).map(|w| w[1].0 - w[0].0).collect();
        if gaps.len() < 3 {
            continue;
        }
        gaps.sort_by(f64::total_cmp);
        let pitch = gaps[gaps.len() / 2];
        let mut count = 0;
        for (i, p) in peaks.iter().enumerate() {
            if peaks[i.saturating_sub(1)..(i + 2).min(peaks.len())]
                .iter()
                .any(|q| ((p.0 - q.0).abs() - pitch).abs() < pitch * 0.1)
            {
                measured.push(p.2);
                count += 1;
            }
        }
        eprintln!(
            "approach {}: {count} light heads at {mount:.1} m with {pitch:.1} m pitch",
            j + 1
        );
    }
    measured
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(args.map).map_err(|e| e.to_string())?)?;
    let axis = road_axis(&map, &args.axis)?;
    let parallel = if args.parallel_axis.is_empty() {
        None
    } else {
        Some(road_axis(&map, &args.parallel_axis)?)
    };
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
        args.section_half_width
            .unwrap_or_else(|| args.cable_offset.map_or(5., |offset| offset + 15.)),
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
    let mut sections = std::collections::BTreeMap::<usize, Vec<lidar::Return>>::new();
    let mut second_bins = vec![Vec::new(); steps];
    let mut poles = Vec::new();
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
        if Some(r.class) == args.pole_class && (0.0..axis.last()).contains(&s) {
            poles.push((s, y, r));
        }
        if (0.0..axis.last()).contains(&s)
            && args
                .section_half_width
                .is_some_and(|width| y.abs() <= width)
        {
            if parallel
                .as_ref()
                .is_some_and(|line| line.locate(r.lat, r.lon).1.abs() <= 2.5)
            {
                second_bins[(s / step) as usize].push(r);
            }
            sections.entry((s / step) as usize).or_default().push(r);
        }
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
    if parallel.is_some() {
        let mut parallels = Vec::new();
        for (i, bin) in second_bins
            .iter_mut()
            .enumerate()
            .filter(|(_, b)| b.len() >= 5)
        {
            let k = bin.len() / 2;
            let (_, r, _) = bin.select_nth_unstable_by(k, |a, b| a.height.total_cmp(&b.height));
            parallels.push([step * (i as f64 + 0.5), corrected(r)?[2]]);
        }
        output["parallel_profile"] = json!(parallels);
    }
    if let Some(line) = parallel.as_ref().filter(|_| args.pole_class.is_none()) {
        let measured = approach_heads(&axis, line, &sections, [&bins, &second_bins], step);
        output["pole_heads"] = json!(
            measured
                .iter()
                .map(&mut corrected)
                .collect::<Result<Vec<_>, _>>()?
        );
    }
    if args.pole_class.is_some() {
        poles.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut candidates = Vec::new();
        // A standard and its arm form a compact cluster at one station.
        // Require a tall mount over actual class-17 pavement, and keep the
        // repeated mounting height to separate roadway heads from other poles.
        for group in poles.chunk_by(|a, b| b.0 - a.0 <= 2.) {
            if group.len() < 5 {
                continue;
            }
            let &(s, y, top) = group
                .iter()
                .max_by(|a, b| a.2.height.total_cmp(&b.2.height))
                .unwrap();
            let i = (s / step) as usize;
            let mut pavement: Vec<_> = sections
                .get(&i)
                .into_iter()
                .flatten()
                .filter(|p| p.class == 17 && (axis.locate(p.lat, p.lon).1 - y).abs() < 4.)
                .map(|p| p.height)
                .collect();
            let n = pavement.len();
            if n < 5 {
                continue;
            }
            let h = top.height
                - *pavement
                    .select_nth_unstable_by(n * 9 / 10, f64::total_cmp)
                    .1;
            if (4.0..15.).contains(&h) {
                candidates.push((h, corrected(&top)?));
            }
        }
        if candidates.len() < 3 {
            return Err("too few classified standards over surveyed pavement".into());
        }
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        let typical = candidates[candidates.len() / 2].0;
        let heads: Vec<_> = candidates
            .iter()
            .filter(|(h, _)| (h - typical).abs() < typical * 0.1)
            .map(|&(_, p)| p)
            .collect();
        output["pole_heads"] = json!(heads);
        eprintln!(
            "{} roadway heads at the repeated {typical:.1} m mount",
            heads.len()
        );
    }
    if args.section_half_width.is_some() {
        let mut envelope = Vec::new();
        for (i, mut samples) in sections {
            if samples.len() < 15 || bins[i].len() < 5 {
                continue;
            }
            samples.sort_unstable_by(|a, b| a.height.total_cmp(&b.height));
            let road = bins[i][bins[i].len() / 2].height;
            // The two road surfaces form separate modes. At channel centres,
            // where traffic runs one above the other, retain the lower returns
            // clearly separated from the upper road and above the water.
            let lower: Vec<_> = samples
                .iter()
                .filter(|p| p.height < road - 4. && p.height > road - 14.)
                .collect();
            let top = corrected(&samples[(samples.len() - 1) * 99 / 100])?[2];
            let separation = lower.get(lower.len() / 2).map(|p| road - p.height);
            let mut offsets: Vec<_> = samples
                .iter()
                .filter(|p| p.height > road + 3.)
                .map(|p| axis.locate(p.lat, p.lon).1)
                .collect();
            offsets.sort_by(f64::total_cmp);
            let sides = (offsets.len() >= 10).then(|| {
                [
                    offsets[offsets.len() / 50],
                    offsets[(offsets.len() - 1) * 49 / 50],
                ]
            });
            envelope.push(json!([step * (i as f64 + 0.5), top, separation, sides]));
        }
        output["sections"] = json!(envelope);
    }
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
