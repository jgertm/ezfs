//! Writes the pause menu's map tiles (`chart::tile`) for a box of tiles
//! at `chart::tile::LEVEL`, and their index, from:
//!
//! - the FAA's airport data (third_party/faa_nasr): each public
//!   airport's place, runways, surface and tower, NAD 83 likewise;
//! - the FAA's class airspace shapefile (third_party/faa_nasr): every
//!   class B, C and D volume and class E surface area, NAD 83, taken
//!   to WGS 84 (`geodesy::nad83_to_wgs84`);
//! - the FAA's fixes (FIX_BASE.csv): the VFR waypoints, NAD 83 likewise,
//!   and the names of the visual checkpoints read off the charts
//!   (`--names`);
//! - OpenStreetMap: the towns, `place=city`, `town` and `village`, with
//!   their `population`;
//! - the roads' tiles of the same level (//assets/roads): their
//!   motorways and trunk roads, thinned, and the light of their land,
//!   which marks where it is built up.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chart::tile::{Airspace, BUILT, ChartTile, Class, LEVEL, Road, Town, Waypoint};
use clap::Parser;
use geodesy::Geodetic;

#[derive(Parser)]
#[command(about = "Writes the pause menu's map tiles and their index")]
struct Args {
    /// The class airspace shapefile's .shp, .shx and .dbf, in any order.
    #[arg(long, num_args = 3)]
    airspace: Vec<PathBuf>,
    /// The FAA's airport tables: APT_BASE.csv, APT_RWY.csv and APT_RWY_END.csv, in any order.
    #[arg(long, num_args = 3)]
    airports: Vec<PathBuf>,
    /// The FAA's FIX_BASE.csv.
    #[arg(long)]
    fixes: PathBuf,
    /// Names of VFR checkpoints read off the charts (chart/checkpoints.json).
    #[arg(long)]
    names: Option<PathBuf>,
    /// An OpenStreetMap extract.
    #[arg(long)]
    osm: PathBuf,
    /// Directories of road tiles; the tiles of the chart's level in them are read.
    #[arg(long, num_args = 1..)]
    roads: Vec<PathBuf>,
    /// The box of tiles: west x, south y, east x, north y, inclusive.
    #[arg(long, value_delimiter = ',')]
    tiles: Vec<u32>,
    #[arg(long)]
    out: PathBuf,
}

fn size() -> f64 {
    180.0 / (1u64 << LEVEL) as f64
}

/// A tile's bounds: south, west, north, east, degrees.
fn bounds(x: u32, y: u32) -> [f64; 4] {
    let s = size();
    [y as f64 * s - 90.0, x as f64 * s - 180.0, (y + 1) as f64 * s - 90.0, (x + 1) as f64 * s - 180.0]
}

fn wgs84(lat: f64, lon: f64) -> [f64; 2] {
    let g = geodesy::nad83_to_wgs84(Geodetic::from_degrees(lat, lon, 0.0));
    [g.lat.to_degrees(), g.lon.to_degrees()]
}

/// Points thinned to `tolerance` metres (Douglas and Peucker), on a
/// plane of degrees scaled to metres at their latitude.
fn thin(points: &[[f64; 2]], tolerance: f64) -> Vec<[f64; 2]> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let k = points[0][0].to_radians().cos();
    let m = |p: [f64; 2]| [p[0] * 111_132.0, p[1] * 111_320.0 * k];
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0, points.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (pa, pb) = (m(points[a]), m(points[b]));
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let l2 = dx * dx + dy * dy;
        let mut far = (0.0, a);
        for (i, p) in points.iter().enumerate().take(b).skip(a + 1) {
            let q = m(*p);
            let s = if l2 > 0.0 { (((q[0] - pa[0]) * dx + (q[1] - pa[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let d = (q[0] - pa[0] - s * dx).hypot(q[1] - pa[1] - s * dy);
            if d > far.0 {
                far = (d, i);
            }
        }
        if far.0 > tolerance {
            keep[far.1] = true;
            stack.push((a, far.1));
            stack.push((far.1, b));
        }
    }
    points.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

fn extent(points: impl IntoIterator<Item = [f64; 2]>) -> [f64; 4] {
    points.into_iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |e, p| [e[0].min(p[0]), e[1].min(p[1]), e[2].max(p[0]), e[3].max(p[1])])
}

/// A DBF table: field names and each record's trimmed values.
fn dbf(path: &Path) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let count = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let header = u16::from_le_bytes(bytes[8..10].try_into().unwrap()) as usize;
    let length = u16::from_le_bytes(bytes[10..12].try_into().unwrap()) as usize;
    let mut fields = Vec::new();
    let mut at = 32;
    while bytes[at] != 0x0d {
        let name = String::from_utf8_lossy(&bytes[at..at + 11]).trim_end_matches('\0').to_string();
        fields.push((name, bytes[at + 16] as usize));
        at += 32;
    }
    let records = (0..count)
        .map(|n| {
            let record = &bytes[header + n * length..header + (n + 1) * length];
            let mut at = 1;
            fields.iter().map(|(_, width)| {
                let value = String::from_utf8_lossy(&record[at..at + width]).trim().to_string();
                at += width;
                value
            }).collect()
        })
        .collect();
    Ok((fields.into_iter().map(|(name, _)| name).collect(), records))
}

/// A polygon record's rings of [lat, lon] in the shapefile's datum, or
/// None for a record of another shape.
fn polygon(shp: &[u8], offset: usize) -> Option<Vec<Vec<[f64; 2]>>> {
    let at = offset + 8;
    let kind = i32::from_le_bytes(shp[at..at + 4].try_into().unwrap());
    // Polygon, polygon with Z, or with a measure.
    if ![5, 15, 25].contains(&kind) {
        return None;
    }
    let parts = i32::from_le_bytes(shp[at + 36..at + 40].try_into().unwrap()) as usize;
    let points = i32::from_le_bytes(shp[at + 40..at + 44].try_into().unwrap()) as usize;
    let starts: Vec<usize> = (0..parts).map(|i| i32::from_le_bytes(shp[at + 44 + 4 * i..at + 48 + 4 * i].try_into().unwrap()) as usize).chain([points]).collect();
    let xy = at + 44 + 4 * parts;
    let f = |i: usize| f64::from_le_bytes(shp[i..i + 8].try_into().unwrap());
    Some(starts.windows(2).map(|w| (w[0]..w[1]).map(|i| [f(xy + 16 * i + 8), f(xy + 16 * i)]).collect()).collect())
}

fn airspace(args: &Args, region: [f64; 4]) -> Result<Vec<Airspace>, String> {
    let file = |ext: &str| args.airspace.iter().find(|p| p.extension().is_some_and(|e| e == ext)).ok_or(format!("--airspace: no .{ext}"));
    let (dbf_path, shx_path, shp_path) = (file("dbf")?, file("shx")?, file("shp")?);
    let (fields, records) = dbf(dbf_path)?;
    let column = |name: &str| fields.iter().position(|f| f == name).ok_or(format!("{}: no {name}", dbf_path.display()));
    let (class, local, lower, lower_code, upper) = (column("CLASS")?, column("LOCAL_TYPE")?, column("LOWER_VAL")?, column("LOWER_CODE")?, column("UPPER_VAL")?);
    let shx = std::fs::read(shx_path).map_err(|e| format!("{}: {e}", shx_path.display()))?;
    let shp = std::fs::read(shp_path).map_err(|e| format!("{}: {e}", shp_path.display()))?;
    let mut out = Vec::new();
    for (n, record) in records.iter().enumerate() {
        let kind = match (record[class].as_str(), record[local].as_str()) {
            ("B", _) => Class::B,
            ("C", _) => Class::C,
            ("D", _) => Class::D,
            (_, "CLASS_E2") => Class::E,
            _ => continue,
        };
        let offset = 2 * u32::from_be_bytes(shx[100 + 8 * n..104 + 8 * n].try_into().unwrap()) as usize;
        let Some(rings) = polygon(&shp, offset) else { continue };
        // The shapefile's own box of the record, checked roughly before
        // the datum is converted.
        let e = extent(rings.iter().flatten().copied());
        if !overlaps(e, [region[0] - 0.1, region[1] - 0.1, region[2] + 0.1, region[3] + 0.1]) {
            continue;
        }
        let rings: Vec<Vec<[f64; 2]>> = rings.iter().map(|ring| thin(&ring.iter().map(|p| wgs84(p[0], p[1])).collect::<Vec<_>>(), 15.0)).filter(|r| r.len() >= 4).collect();
        let feet = |s: &str| s.parse::<f64>().ok().filter(|v| *v >= 0.0).map(|v| v.round() as u32);
        let floor = if record[lower_code] == "SFC" { None } else { feet(&record[lower]).filter(|&f| f > 0) };
        let Some(ceiling) = feet(&record[upper]) else { continue };
        out.push(Airspace { id: n as u32, class: kind, floor, ceiling, rings });
    }
    Ok(out)
}

/// The farthest, in metres, that a flag's foot read off the chart lies
/// from its waypoint. The chart moves a symbol clear of others.
const NEAR: f64 = 1000.0;

/// The straight distance in metres between two places in degrees.
fn chord(a: f64, b: f64, c: f64, d: f64) -> f64 {
    let at = |lat: f64, lon: f64| geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, 0.0));
    at(a, b).distance(at(c, d))
}

/// The named checkpoints read off the charts: chart/checkpoints.json.
#[derive(serde::Deserialize)]
struct Names {
    points: Vec<Named>,
}

#[derive(serde::Deserialize)]
struct Named {
    name: String,
    /// The VFR waypoint it is, if it is one.
    ident: Option<String>,
    lat: f64,
    lon: f64,
}

fn waypoints(args: &Args, region: [f64; 4]) -> Result<Vec<Waypoint>, String> {
    let text = std::fs::read_to_string(&args.fixes).map_err(|e| format!("{}: {e}", args.fixes.display()))?;
    let mut reader = csv::ReaderBuilder::new().from_reader(text.as_bytes());
    let headers = reader.headers().map_err(|e| e.to_string())?.clone();
    let column = |name: &str| headers.iter().position(|h| h == name).ok_or(format!("FIX_BASE.csv: no {name}"));
    let (id, lat, lon, use_code) = (column("FIX_ID")?, column("LAT_DECIMAL")?, column("LONG_DECIMAL")?, column("FIX_USE_CODE")?);
    let names: Vec<Named> = match &args.names {
        Some(path) => serde_json::from_str::<Names>(&std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?).map_err(|e| format!("{}: {e}", path.display()))?.points,
        None => Vec::new(),
    };
    // The VFR waypoints by ident, NAD 83 as published.
    let mut fixes = BTreeMap::new();
    for row in reader.records() {
        let row = row.map_err(|e| e.to_string())?;
        if row[use_code].trim() != "VFR" {
            continue;
        }
        let (Ok(a), Ok(b)) = (row[lat].parse::<f64>(), row[lon].parse::<f64>()) else { continue };
        fixes.insert(row[id].trim().to_string(), [a, b]);
    }
    // Only the named checkpoints. A checkpoint with a waypoint takes the
    // waypoint's place; its place read off the chart must be near it.
    let mut out = Vec::new();
    for n in &names {
        let [a, b] = match &n.ident {
            Some(ident) => {
                let &[a, b] = fixes.get(ident).ok_or(format!("checkpoints.json: {ident} ({}) is not a VFR waypoint", n.name))?;
                let off = chord(a, b, n.lat, n.lon);
                if off > NEAR {
                    return Err(format!("checkpoints.json: {} ({ident}) is {off:.0} m from its waypoint; at most {NEAR} m", n.name));
                }
                [a, b]
            }
            None => [n.lat, n.lon],
        };
        let [a, b] = wgs84(a, b);
        if overlaps([a, b, a, b], region) {
            out.push(Waypoint { ident: n.ident.clone().unwrap_or_default(), name: Some(n.name.clone()), lat: a, lon: b });
        }
    }
    out.sort_by(|a, b| a.ident.cmp(&b.ident).then(a.name.cmp(&b.name)));
    Ok(out)
}

fn towns(args: &Args, region: [f64; 4]) -> Result<Vec<Town>, String> {
    use osmpbf::Element;
    let take = |tags: &mut dyn Iterator<Item = (&str, &str)>, lat: f64, lon: f64, out: &mut Vec<Town>| {
        let (mut place, mut name, mut population) = (None, None, None);
        for (k, v) in tags {
            match k {
                "place" if matches!(v, "city" | "town" | "village") => place = Some(v.to_string()),
                "name" => name = Some(v.to_string()),
                "population" => population = v.replace([',', ' '], "").parse::<u32>().ok(),
                _ => {}
            }
        }
        if let (Some(_), Some(name)) = (place, name)
            && overlaps([lat, lon, lat, lon], region)
        {
            out.push(Town { name, lat, lon, population: population.unwrap_or(0) });
        }
    };
    let mut out = mapfile::gather(&args.osm, |e, out| match e {
        Element::Node(n) => take(&mut n.tags(), n.lat(), n.lon(), out),
        Element::DenseNode(n) => take(&mut n.tags(), n.lat(), n.lon(), out),
        _ => {}
    })?;
    out.sort_by(|a, b| b.population.cmp(&a.population).then(a.name.cmp(&b.name)));
    Ok(out)
}

/// The road tiles of the chart's level, by x and y.
fn road_tiles(args: &Args) -> Result<BTreeMap<(u32, u32), road::RoadTile>, String> {
    let mut files = Vec::new();
    for dir in &args.roads {
        let level = dir.join(LEVEL.to_string());
        let Ok(columns) = std::fs::read_dir(&level) else { continue };
        for column in columns.flatten() {
            for file in std::fs::read_dir(column.path()).map_err(|e| e.to_string())?.flatten() {
                if file.path().extension().is_some_and(|e| e == road::EXTENSION) {
                    files.push(file.path());
                }
            }
        }
    }
    let read: Vec<Result<road::RoadTile, String>> = laps::parallel::map(&files, |_, path| {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        road::RoadTile::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))
    });
    read.into_iter().map(|t| t.map(|t| ((t.id.x, t.id.y), t))).collect()
}

/// The roads' motorways and trunk roads of a tile, thinned to 20 m.
fn roads(tile: &road::RoadTile) -> Vec<Road> {
    let s = size();
    let [south, west, _, _] = bounds(tile.id.x, tile.id.y);
    let step = s / road::tile::UNITS as f64;
    tile.lines
        .iter()
        .filter(|l| matches!(l.class, road::Class::Motorway | road::Class::Trunk))
        .map(|l| Road {
            motorway: l.class == road::Class::Motorway,
            bridge: false,
            points: thin(&l.points.iter().map(|p| [south + p[1] as f64 * step, west + p[0] as f64 * step]).collect::<Vec<_>>(), 20.0),
        })
        .collect()
}

/// The bridges the map must draw whole: the name each has in
/// OpenStreetMap, in part. The build stops if one is missing or does
/// not meet the roads on the ground at both ends.
const BRIDGES: [&str; 8] = ["Dumbarton", "San Mateo", "Bay Bridge", "Golden Gate", "Richmond", "Carquinez", "Benicia", "Antioch"];

/// The farthest, m, that a bridge's end may be from a road on the
/// ground or another bridge.
const JOINED: f64 = 60.0;

/// The motorways and trunk roads on bridges, which the road tiles leave
/// to the bridges' own models: from OpenStreetMap, as lines.
fn bridges(args: &Args, region: [f64; 4], ground: &[Road]) -> Result<Vec<Road>, String> {
    use osmpbf::Element;
    use std::collections::{HashMap, HashSet};
    let ways = mapfile::gather(&args.osm, |e, out: &mut Vec<(bool, String, Vec<i64>)>| {
        if let Element::Way(w) = e {
            let (mut class, mut bridge, mut name, mut bridge_name) = (None, false, String::new(), None);
            for (k, v) in w.tags() {
                match k {
                    "highway" if matches!(v, "motorway" | "trunk") => class = Some(v == "motorway"),
                    "bridge" => bridge = v != "no",
                    "name" => name = v.to_string(),
                    "bridge:name" => bridge_name = Some(v.to_string()),
                    _ => {}
                }
            }
            // The bridge's own name where the way has one: a way's name
            // is often the road's.
            let name = bridge_name.unwrap_or(name);
            if let (Some(motorway), true) = (class, bridge) {
                out.push((motorway, name, w.refs().collect()));
            }
        }
    })?;
    let wanted: HashSet<i64> = ways.iter().flat_map(|w| w.2.iter().copied()).collect();
    let nodes: HashMap<i64, [f64; 2]> = mapfile::gather(&args.osm, |e, out: &mut Vec<(i64, [f64; 2])>| match e {
        Element::Node(n) if wanted.contains(&n.id()) => out.push((n.id(), [n.lat(), n.lon()])),
        Element::DenseNode(n) if wanted.contains(&n.id()) => out.push((n.id(), [n.lat(), n.lon()])),
        _ => {}
    })?
    .into_iter()
    .collect();
    let mut out = Vec::new();
    let mut named = Vec::new();
    for (motorway, name, refs) in &ways {
        let points: Option<Vec<[f64; 2]>> = refs.iter().map(|id| nodes.get(id).copied()).collect();
        let Some(points) = points.filter(|p| p.len() >= 2) else { continue };
        if !overlaps(extent(points.iter().copied()), region) {
            continue;
        }
        named.push((name.clone(), out.len()));
        out.push(Road { motorway: *motorway, bridge: true, points: thin(&points, 5.0) });
    }
    // Each listed bridge is there and meets the roads at both ends.
    let near = |q: [f64; 2], skip: usize| -> f64 {
        let k = q[0].to_radians().cos();
        let metres = |a: [f64; 2]| [(a[1] - q[1]) * k * 111_320.0, (a[0] - q[0]) * 111_320.0];
        let to_segment = |a: [f64; 2], b: [f64; 2]| {
            let (a, b) = (metres(a), metres(b));
            let d = [b[0] - a[0], b[1] - a[1]];
            let t = (-(a[0] * d[0] + a[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-9)).clamp(0.0, 1.0);
            (a[0] + t * d[0]).hypot(a[1] + t * d[1])
        };
        ground.iter().chain(out.iter().enumerate().filter(|(n, _)| *n != skip).map(|(_, r)| r))
            .flat_map(|r| r.points.windows(2).map(move |w| (w[0], w[1])))
            .map(|(a, b)| to_segment(a, b))
            .fold(f64::INFINITY, f64::min)
    };
    for want in BRIDGES {
        let mine: Vec<usize> = named.iter().filter(|(name, _)| name.contains(want)).map(|(_, n)| *n).collect();
        if mine.is_empty() {
            let mut long: Vec<&str> = named.iter().filter(|(_, n)| { let p = &out[*n].points; chord(p[0][0], p[0][1], p[p.len() - 1][0], p[p.len() - 1][1]) > 700.0 }).map(|(name, _)| name.as_str()).collect();
            long.sort();
            long.dedup();
            return Err(format!("no motorway or trunk bridge named {want}; the longer ones: {long:?}"));
        }
        for n in mine {
            let r = &out[n];
            for end in [r.points[0], r.points[r.points.len() - 1]] {
                let gap = near(end, n);
                if gap > JOINED {
                    return Err(format!("{want} (a way of {} points) ends {gap:.0} m from any road at {end:?}", r.points.len()));
                }
            }
        }
    }
    Ok(out)
}

/// How built up the land is over the box, from the light it sends up
/// at night, in `BUILT` cells a tile, generalised as a chart's outlines
/// of towns are: smoothed, cut at a threshold, and clusters smaller
/// than `LEAST` cells dropped. Each tile's cells, as bytes.
fn built(tiles: &BTreeMap<(u32, u32), road::RoadTile>, [x0, y0, x1, y1]: [u32; 4]) -> BTreeMap<(u32, u32), Vec<u8>> {
    // The light's exitance, lm/m², above which land is built up.
    const LIT: f32 = 0.03;
    // Clusters smaller than this many cells, 0.3 km² each, are dropped.
    const LEAST: usize = 12;
    let (nx, ny) = (((x1 - x0 + 1) as usize) * BUILT, ((y1 - y0 + 1) as usize) * BUILT);
    let mut field = vec![0.0f32; nx * ny];
    for (&(x, y), tile) in tiles {
        if x < x0 || x > x1 || y < y0 || y > y1 {
            continue;
        }
        let Some(glow) = &tile.glow else { continue };
        for j in 0..BUILT {
            for i in 0..BUILT {
                let lit = road::tile::glow_value(glow[j * BUILT + i][1], 1);
                field[((y - y0) as usize * BUILT + j) * nx + (x - x0) as usize * BUILT + i] = (lit / LIT).min(2.0);
            }
        }
    }
    // Smoothed twice over three cells each way.
    for _ in 0..2 {
        let before = field.clone();
        for j in 0..ny {
            for i in 0..nx {
                let mut sum = 0.0;
                let mut n = 0.0;
                for dj in -1i32..=1 {
                    for di in -1i32..=1 {
                        let (a, b) = (i as i32 + di, j as i32 + dj);
                        if a >= 0 && b >= 0 && (a as usize) < nx && (b as usize) < ny {
                            sum += before[b as usize * nx + a as usize];
                            n += 1.0;
                        }
                    }
                }
                field[j * nx + i] = sum / n;
            }
        }
    }
    // Clusters of built-up cells, four ways connected; small ones dropped.
    let mut seen = vec![false; nx * ny];
    for start in 0..nx * ny {
        if seen[start] || field[start] < 0.5 {
            continue;
        }
        let mut cluster = vec![start];
        seen[start] = true;
        let mut k = 0;
        while k < cluster.len() {
            let c = cluster[k];
            k += 1;
            let (i, j) = (c % nx, c / nx);
            for (a, b) in [(i.wrapping_sub(1), j), (i + 1, j), (i, j.wrapping_sub(1)), (i, j + 1)] {
                if a < nx && b < ny && !seen[b * nx + a] && field[b * nx + a] >= 0.5 {
                    seen[b * nx + a] = true;
                    cluster.push(b * nx + a);
                }
            }
        }
        if cluster.len() < LEAST {
            for c in cluster {
                field[c] = 0.0;
            }
        }
    }
    let mut out = BTreeMap::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            let cells: Vec<u8> = (0..BUILT * BUILT)
                .map(|n| {
                    let (i, j) = (n % BUILT, n / BUILT);
                    let v = field[((y - y0) as usize * BUILT + j) * nx + (x - x0) as usize * BUILT + i];
                    (v.clamp(0.0, 1.0) * 255.0).round() as u8
                })
                .collect();
            if cells.iter().any(|&c| c > 0) {
                out.insert((x, y), cells);
            }
        }
    }
    out
}

/// A CSV table: its rows by column name.
struct Table {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Table {
    fn read(path: &Path) -> Result<Table, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(text.as_bytes());
        let headers = reader.headers().map_err(|e| e.to_string())?.iter().map(String::from).collect();
        let rows = reader.records().map(|r| r.map(|r| r.iter().map(|v| v.trim().to_string()).collect())).collect::<Result<_, _>>().map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Table { headers, rows })
    }

    fn column(&self, name: &str) -> Result<usize, String> {
        self.headers.iter().position(|h| h == name).ok_or(format!("no column {name}"))
    }
}

/// Each public airport (not a heliport, seaplane base or private field)
/// in the region: a chart's airports.
fn airports(args: &Args, region: [f64; 4]) -> Result<Vec<chart::Airport>, String> {
    let file = |name: &str| args.airports.iter().find(|p| p.file_name().is_some_and(|f| f == name)).ok_or(format!("--airports: no {name}"));
    let (base, runways, ends) = (Table::read(file("APT_BASE.csv")?)?, Table::read(file("APT_RWY.csv")?)?, Table::read(file("APT_RWY_END.csv")?)?);
    let [site, kind, id, icao, name, lat, lon, usage, status, tower, fuel, beacon] =
        ["SITE_NO", "SITE_TYPE_CODE", "ARPT_ID", "ICAO_ID", "ARPT_NAME", "LAT_DECIMAL", "LONG_DECIMAL", "FACILITY_USE_CODE", "ARPT_STATUS", "TWR_TYPE_CODE", "FUEL_TYPES", "BCN_LGT_SKED"].map(|c| base.column(c));
    let [r_site, r_id, r_len, r_width, r_surface] = ["SITE_NO", "RWY_ID", "RWY_LEN", "RWY_WIDTH", "SURFACE_TYPE_CODE"].map(|c| runways.column(c));
    let [e_site, e_rwy, e_lat, e_lon] = ["SITE_NO", "RWY_ID", "LAT_DECIMAL", "LONG_DECIMAL"].map(|c| ends.column(c));
    let (site, kind, id, icao, name, lat, lon, usage, status, tower, fuel, beacon) = (site?, kind?, id?, icao?, name?, lat?, lon?, usage?, status?, tower?, fuel?, beacon?);
    let (r_site, r_id, r_len, r_width, r_surface, e_site, e_rwy, e_lat, e_lon) = (r_site?, r_id?, r_len?, r_width?, r_surface?, e_site?, e_rwy?, e_lat?, e_lon?);
    let mut out = Vec::new();
    for row in &base.rows {
        if row[status] != "O" {
            continue;
        }
        let public = row[usage] == "PU";
        // Land fields, public or private; public heliports; seaplane bases.
        let kind = match (row[kind].as_str(), public) {
            ("A", _) => chart::Site::Land,
            ("H", true) => chart::Site::Heliport,
            ("C", _) => chart::Site::Seaplane,
            _ => continue,
        };
        let (Ok(a), Ok(b)) = (row[lat].parse::<f64>(), row[lon].parse::<f64>()) else { continue };
        let [a, b] = wgs84(a, b);
        if !overlaps([a, b, a, b], region) {
            continue;
        }
        let mine: Vec<&Vec<String>> = runways.rows.iter().filter(|r| r[r_site] == row[site]).collect();
        let longest = mine.iter().max_by_key(|r| r[r_len].parse::<u32>().unwrap_or(0));
        // Asphalt, concrete, or either of them in part, as the FAA codes them.
        let hard = longest.map(|r| ["ASPH", "CONC", "PEM", "BITU"].iter().any(|h| r[r_surface].contains(h)));
        let runway_ends = mine.iter().filter_map(|r| {
            let both: Vec<[f64; 2]> = ends.rows.iter().filter(|e| e[e_site] == row[site] && e[e_rwy] == r[r_id]).filter_map(|e| Some(wgs84(e[e_lat].parse().ok()?, e[e_lon].parse().ok()?))).collect();
            let width = r[r_width].parse::<f64>().unwrap_or(0.0) * 0.3048;
            (both.len() == 2).then(|| chart::Runway { ends: [both[0], both[1]], width, ..Default::default() })
        }).collect();
        let towered = row[tower].starts_with("ATCT");
        out.push(chart::Airport {
            // The ICAO location indicator where there is one.
            ident: if row[icao].trim().is_empty() { row[id].clone() } else { row[icao].trim().to_string() },
            name: row[name].clone(),
            lat: a,
            lon: b,
            towered: Some(towered),
            hard,
            runways: runway_ends,
            site: kind,
            // A military or government field with a tower is charted as
            // other towered fields are.
            private: !public && !towered,
            fuel: !row[fuel].trim().is_empty(),
            beacon: row[beacon].trim() == "SS-SR",
        });
    }
    out.sort_by(|a, b| a.ident.cmp(&b.ident));
    Ok(out)
}

fn run(args: &Args) -> Result<(), String> {
    let [x0, y0, x1, y1]: [u32; 4] = args.tiles.clone().try_into().map_err(|_| "--tiles: four numbers")?;
    let (sw, ne) = (bounds(x0, y0), bounds(x1, y1));
    let region = [sw[0], sw[1], ne[2], ne[3]];
    let airports = airports(args, region)?;
    let airspace = airspace(args, region)?;
    laps::lap("airspace");
    let waypoints = waypoints(args, region)?;
    let towns = towns(args, region)?;
    laps::lap("towns");
    let roads_by_tile = road_tiles(args)?;
    let built = built(&roads_by_tile, [x0, y0, x1, y1]);
    let ground: BTreeMap<(u32, u32), Vec<Road>> = roads_by_tile.iter().map(|(&at, t)| (at, roads(t))).collect();
    let all_ground: Vec<Road> = ground.values().flatten().cloned().collect();
    laps::lap("roads");
    let bridges = bridges(args, region, &all_ground)?;
    laps::lap("bridges");
    std::fs::create_dir_all(&args.out).map_err(|e| format!("{}: {e}", args.out.display()))?;
    let mut index = BTreeMap::new();
    let mut total = 0;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let b = bounds(x, y);
            let inside = |lat: f64, lon: f64| lat >= b[0] && lat < b[2] && lon >= b[1] && lon < b[3];
            let tile = ChartTile {
                level: LEVEL,
                x,
                y,
                airspace: airspace.iter().filter(|a| overlaps(extent(a.rings.iter().flatten().copied()), b)).cloned().collect(),
                roads: ground.get(&(x, y)).cloned().unwrap_or_default().into_iter().chain(bridges.iter().filter(|r| overlaps(extent(r.points.iter().copied()), b)).cloned()).collect(),
                towns: towns.iter().filter(|t| inside(t.lat, t.lon)).cloned().collect(),
                waypoints: waypoints.iter().filter(|w| inside(w.lat, w.lon)).cloned().collect(),
                airports: airports.iter().filter(|a| inside(a.lat, a.lon)).cloned().collect(),
                built: built.get(&(x, y)).cloned().unwrap_or_default(),
            };
            let bytes = tile.encode();
            total += bytes.len();
            let name = format!("{x}_{y}.chart");
            std::fs::write(args.out.join(&name), &bytes).map_err(|e| format!("{name}: {e}"))?;
            index.insert(name, label(&bytes));
            eprintln!("{x}_{y}: {} airports, {} airspace, {} roads, {} towns, {} waypoints, {} bytes", tile.airports.len(), tile.airspace.len(), tile.roads.len(), tile.towns.len(), tile.waypoints.len(), bytes.len());
        }
    }
    let json = serde_json::json!({ "level": LEVEL, "tiles": index });
    std::fs::write(args.out.join("index.json"), serde_json::to_string(&json).unwrap()).map_err(|e| e.to_string())?;
    eprintln!("{} tiles, {total} bytes", index.len());
    Ok(())
}

/// A file's label: the first 8 bytes of its SHA-256, as hex.
fn label(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)[..8].iter().map(|b| format!("{b:02x}")).collect()
}

fn main() {
    let args = Args::parse();
    if let Err(e) = run(&args) {
        eprintln!("chart: {e}");
        std::process::exit(1);
    }
}
