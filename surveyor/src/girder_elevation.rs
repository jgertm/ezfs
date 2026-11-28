//! Register a published girder elevation to the mapped carriageways, holding
//! the profile to lidar on shore and to the charted clearance over the water.
mod axis;

use axis::Axis;
use clap::Parser;
use geodesy::Geodetic;
use landmark::{
    osm::Extract,
    span::{GirderRun, GirderSection},
};
use lights::{Fixture, Light, Set};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const FOOT: f64 = 0.3048;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    drawing: PathBuf,
    #[arg(long)]
    shores: PathBuf,
    #[arg(long)]
    geoid18: PathBuf,
    /// Output for each carriageway, in the drawing's order.
    #[arg(long, required = true)]
    profile: Vec<PathBuf>,
    #[arg(long)]
    lights: PathBuf,
}

#[derive(Deserialize)]
struct Bay {
    pitch_ft: f64,
    section: String,
    #[serde(default)]
    bays: u32,
}

#[derive(Deserialize)]
struct Row {
    foot: f64,
    pitch: f64,
    phase: f64,
    offset: f64,
    mount: f64,
}

#[derive(Deserialize)]
struct Lighting {
    high_rise: Row,
    trestle: Row,
    fixture: Fixture,
}

#[derive(Deserialize)]
struct Drawing {
    name: String,
    carriageways: Vec<i64>,
    channel: [f64; 2],
    channel_run: usize,
    benchmark_navd88_m: f64,
    benchmark_above_mhw_m: f64,
    channel_clearance_ft: f64,
    channel_width_ft: f64,
    high_rise: Vec<Bay>,
    trestles: Vec<Bay>,
    sections: BTreeMap<String, GirderSection>,
    pedestals_above_mhw: BTreeMap<String, [f64; 2]>,
    lighting: Lighting,
    sources: Vec<String>,
}

#[derive(Deserialize)]
struct Shores {
    profile: Vec<[f64; 3]>,
}

fn load<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn height(points: &[[f64; 2]], s: f64) -> f64 {
    let i = points
        .partition_point(|p| p[0] < s)
        .clamp(1, points.len() - 1);
    let [a, b] = [points[i - 1], points[i]];
    a[1] + (b[1] - a[1]) * ((s - a[0]) / (b[0] - a[0])).clamp(0., 1.)
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    laps::lap("start");
    let map: Extract = load(&args.map)?;
    let d: Drawing = load(&args.drawing)?;
    let shores: Shores = load(&args.shores)?;
    if d.carriageways.len() != args.profile.len() || d.trestles.len() != args.profile.len() {
        return Err("each carriageway needs its trestle section and output".into());
    }
    if d.channel_run >= d.high_rise.len() || d.high_rise.iter().any(|bay| bay.bays == 0) {
        return Err("the drawing needs a channel run and a bay count for each high-rise run".into());
    }
    for bay in d.high_rise.iter().chain(&d.trestles) {
        if bay.pitch_ft <= 0. || !d.sections.contains_key(&bay.section) {
            return Err(format!("invalid pitch or missing section for {}", bay.section));
        }
    }
    if d.lighting.high_rise.pitch <= 0. || d.lighting.trestle.pitch <= 0. {
        return Err("lamp spacing must be positive".into());
    }
    let geoid = source::load(
        &args.geoid18,
        source::Bounds {
            west: map.bounds.west,
            east: map.bounds.east,
            north: map.bounds.north,
            south: map.bounds.south,
        }
        .grown(0.01),
    )?
    .ok_or("drawing outside GEOID18")?;
    laps::lap("read the map, elevation drawing, shore lidar and geoid");
    let mhw = d.benchmark_navd88_m - d.benchmark_above_mhw_m;
    let as_ellipsoid = |g: Geodetic, navd: f64| -> Result<f64, String> {
        let nad = geodesy::wgs84_to_nad83(g);
        let separation = geoid
            .at(nad.lat.to_degrees(), nad.lon.to_degrees())
            .ok_or("outside GEOID18")?;
        Ok(geodesy::nad83_to_wgs84(Geodetic {
            height: navd + separation,
            ..nad
        })
        .height)
    };
    let mut lamps = Vec::new();
    let mut reference: Option<Axis> = None;
    for (n, &way) in d.carriageways.iter().enumerate() {
        let line = map
            .line(map.way(way).ok_or("missing carriageway")?)
            .ok_or("incomplete carriageway")?;
        let mut points: Vec<_> = line
            .into_iter()
            .map(|(a, b)| Geodetic::from_degrees(a, b, 0.))
            .collect();
        let shore = shores.profile.first().ok_or("empty shore survey")?;
        let shore = geodesy::to_ecef(Geodetic::from_degrees(shore[0], shore[1], 0.));
        let reversed = shore.distance(geodesy::to_ecef(points[0]))
            > shore.distance(geodesy::to_ecef(*points.last().unwrap()));
        if reversed {
            points.reverse();
        }
        let axis = Axis::new(&points, 0.);
        let length = axis.last();
        let mut runs = Vec::new();
        let primary = reference.get_or_insert_with(|| axis.clone());
        let mut drawing_station = 0.;
        let mut s = 0.;
        for bay in &d.high_rise {
            drawing_station += f64::from(bay.bays) * bay.pitch_ft * FOOT;
            let point = primary.position(drawing_station, 0.);
            let end = axis.locate(point.lat, point.lon).0;
            let mut section = d.sections[&bay.section];
            if let Some(&[width, rise]) = d.pedestals_above_mhw.get(&bay.section) {
                section.pedestal = Some([width, as_ellipsoid(point, mhw + rise)?]);
            }
            runs.push(GirderRun {
                stations: [s, end],
                bays: bay.bays,
                section,
            });
            s = end;
        }
        let trestle = &d.trestles[n];
        let bays = ((length - s) / (trestle.pitch_ft * FOOT)).round() as u32;
        if bays == 0 {
            return Err("trestle outside the mapped deck".into());
        }
        runs.push(GirderRun {
            stations: [s, length],
            bays,
            section: d.sections[&trestle.section],
        });
        let channel = &runs[d.channel_run];
        let mid = (channel.stations[0] + channel.stations[1]) * 0.5;
        let (racon, _) = axis.locate(d.channel[0].to_radians(), d.channel[1].to_radians());
        if (mid - racon).abs() > d.channel_width_ft * FOOT / 2. {
            return Err(format!(
                "channel at {mid} m misses charted RACON at {racon} m"
            ));
        }
        let mut survey: Vec<_> = shores
            .profile
            .iter()
            .map(|&[lat, lon, h]| [axis.locate(lat.to_radians(), lon.to_radians()).0, h])
            .collect();
        survey.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let gap = survey
            .windows(2)
            .enumerate()
            .max_by(|(_, a), (_, b)| (a[1][0] - a[0][0]).total_cmp(&(b[1][0] - b[0][0])))
            .map(|(i, _)| i)
            .ok_or("need surveys at both ends")?;
        let west = survey[gap];
        let east = survey[gap + 1];
        if !(west[0] < mid && east[0] > s) {
            return Err("shore profiles do not bracket the channel and trestle".into());
        }
        // The measured shore grade meets the flat channel crest on a vertical
        // parabola tangent at both ends. Reflect the crest on the far approach
        // and interpolate to the measured low trestle at its first bent.
        let crown = mhw + d.channel_clearance_ft * FOOT + channel.section.depth;
        let half = d.channel_width_ft * FOOT / 2.;
        let crest = as_ellipsoid(axis.position(mid, 0.), crown)?;
        let grade = (west[1] - survey[0][1]) / (west[0] - survey[0][0]);
        let curve = 2. * ((mid - half - west[0]) - (crest - west[1]) / grade);
        if !(0. ..mid - half - west[0]).contains(&curve) {
            return Err("measured grade cannot meet the drawn crest".into());
        }
        let east_grade = (crest - east[1]) / (s - mid - half - curve / 2.);
        let interpolated = |x: f64| {
            if x <= west[0] || x >= east[0] {
                return height(&survey, x);
            }
            if x >= s {
                return east[1];
            }
            let a = ((x - mid).abs() - half).max(0.);
            let fall = if a < curve {
                a * a / (2. * curve)
            } else {
                a - curve / 2.
            };
            crest - if x < mid { grade } else { east_grade } * fall
        };
        let steps = (length / 5.).ceil() as usize;
        let stations: Vec<_> = (0..=steps).map(|i| length * i as f64 / steps as f64).collect();
        let profile = laps::parallel::map(&stations, |_, &x| {
            let g = axis.position(x, 0.);
            [g.lat.to_degrees(), g.lon.to_degrees(), interpolated(x)]
        });
        // Both decks share the published high-rise support stations. The
        // surveyor reads stations from each mapped way's own first node.
        if reversed {
            for run in &mut runs {
                run.stations = [length - run.stations[1], length - run.stations[0]];
            }
            runs.reverse();
        }
        let mut posts = Vec::new();
        for (start, end, row) in [
            (0., s, &d.lighting.high_rise),
            (s, length, &d.lighting.trestle),
        ] {
            let mut x = row.phase + ((start - row.phase) / row.pitch).ceil() * row.pitch;
            while x < end {
                let offset = if reversed { -row.offset } else { row.offset };
                let mut g = axis.position(x, offset);
                g.height = interpolated(x) + row.mount;
                posts.push(landmark::girder::Pole {
                    station: if reversed { length - x } else { x },
                    foot: row.foot,
                    tip: row.offset,
                    top: row.mount,
                    basis: landmark::girder::Basis::Rule,
                });
                lamps.push(Light {
                    what: "roadway".into(),
                    at: geodesy::to_ecef(g).to_array(),
                    ground: false,
                    mount: 0.,
                    facing: 0.,
                    fixture: d.lighting.fixture.clone(),
                    phase: 0.,
                });
                x += row.pitch;
            }
        }
        posts.sort_by(|a, b| a.station.total_cmp(&b.station));
        let citations = d.sources.join(" ");
        let out = json!({"ways":[way],"profile":profile,"girder_runs":runs,"lamp_posts":posts,"source":citations});
        fs::write(&args.profile[n], out.to_string()).map_err(|e| e.to_string())?;
        laps::lap("register the carriageway profile, supports and lamp rows");
    }
    let set = Set {
        format: lights::FORMAT,
        name: d.name,
        attribution: vec![map.attribution],
        sources: d.sources,
        lights: lamps,
    };
    fs::write(
        args.lights,
        serde_json::to_vec(&set).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
