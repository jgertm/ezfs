//! Registers a repeated through-truss elevation to the mapped road, one
//! surveyed cantilever and the navigation datums at both channel crossings.
mod axis;
use axis::Axis;
use clap::Parser;
use geodesy::Geodetic;
use landmark::{nbi::Record, osm::Extract, plan::Plan};
use serde::Deserialize;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    drawing: PathBuf,
    #[arg(long)]
    inventory: PathBuf,
    #[arg(long)]
    survey: PathBuf,
    #[arg(long)]
    shore: PathBuf,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    upper: PathBuf,
    #[arg(long)]
    lower: PathBuf,
    #[arg(long)]
    truss: PathBuf,
    #[arg(long)]
    lights: PathBuf,
}
#[derive(Deserialize)]
struct Drawing {
    name: String,
    lower: i64,
    upper: i64,
    upper_axis: Vec<i64>,
    registration: [f64; 2],
    channel_ft: f64,
    approach_bay_ft: f64,
    regular_bays: [usize; 3],
    panels: usize,
    portal_width_ft: f64,
    roadway_width_ft: f64,
    mhw_navd88_m: f64,
    channel_widths_ft: [f64; 2],
    clearances_ft: [f64; 2],
    sources: Vec<String>,
    fixture: lights::Fixture,
}
#[derive(Deserialize)]
struct Survey {
    profile: Vec<[f64; 3]>,
    parallel_profile: Vec<[f64; 2]>,
    #[serde(default)]
    sections: Vec<(f64, f64, Option<f64>, Option<[f64; 2]>)>,
    #[serde(default)]
    pole_heads: Vec<[f64; 3]>,
}
fn load<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T, String> {
    serde_json::from_slice(&fs::read(p).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", p.display()))
}
fn median(mut values: Vec<f64>) -> Result<f64, String> {
    let i = values.len() / 2;
    if values.is_empty() {
        return Err("no lidar samples in truss section".into());
    }
    Ok(*values.select_nth_unstable_by(i, f64::total_cmp).1)
}
fn at(samples: &[[f64; 2]], s: f64) -> f64 {
    let i = samples
        .partition_point(|p| p[0] < s)
        .clamp(1, samples.len() - 1);
    let [a, b] = [samples[i - 1], samples[i]];
    a[1] + (b[1] - a[1]) * ((s - a[0]) / (b[0] - a[0])).clamp(0., 1.)
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    let d: Drawing = load(&a.drawing)?;
    let nbi: Record = load(&a.inventory)?;
    if nbi.main.design_code != "10" || nbi.main_spans != 6 {
        return Err("expected two three-span through trusses in the inventory".into());
    }
    let map: Extract = load(&a.map)?;
    let section: Survey = load(&a.survey)?;
    let shore: Survey = load(&a.shore)?;
    let line = map
        .line(map.way(d.lower).ok_or("missing lower roadway")?)
        .ok_or("incomplete roadway")?;
    let axis = Axis::new(
        &line
            .iter()
            .map(|&(lat, lon)| Geodetic::from_degrees(lat, lon, 0.))
            .collect::<Vec<_>>(),
        0.,
    );
    let upper_line: Vec<_> = d
        .upper_axis
        .iter()
        .map(|&id| {
            map.line(map.way(id).ok_or("missing upper roadway")?)
                .ok_or("incomplete upper roadway")
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .map(|(lat, lon)| Geodetic::from_degrees(lat, lon, 0.))
        .collect();
    let mut upper_line = upper_line;
    upper_line.dedup_by(|a, b| a.lat == b.lat && a.lon == b.lon);
    let upper_axis = Axis::new(&upper_line, 0.);
    let (racon, _) = axis.locate(
        d.registration[0].to_radians(),
        d.registration[1].to_radians(),
    );
    const FT: f64 = 0.3048;
    let half = d.channel_ft * FT / 2.;
    // The charted RACON identifies the span. Register its axis to the
    // lidar crest above the eastern channel pier, resolved in five-metre bins.
    let pier = section
        .sections
        .iter()
        .filter(|p| (p.0 - racon - half).abs() < 25.)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .ok_or("channel pier outside the survey")?;
    let west = pier.0 - half;
    let bay = d.approach_bay_ft * FT;
    let east = west + 4. * half + d.regular_bays[1] as f64 * bay;
    let centres = [west, east];
    let width = d.portal_width_ft * FT;
    let mut measured: Vec<_> = section
        .profile
        .iter()
        .chain(&shore.profile)
        .map(|&[lat, lon, h]| [axis.locate(lat.to_radians(), lon.to_radians()).0, h])
        .collect();
    measured.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let road = |s: f64, range: f64| {
        median(
            measured
                .iter()
                .filter(|p| (p[0] - s).abs() < range)
                .map(|p| p[1])
                .collect(),
        )
    };
    let delta = median(
        section
            .sections
            .iter()
            .filter(|p| (p.0 - west).abs() < half / 2.)
            .filter_map(|p| p.2)
            .collect(),
    )?;
    let west_top = road(west, 20.)?;
    let geoid = source::load(
        &a.geoid18,
        source::Bounds {
            south: map.bounds.south,
            north: map.bounds.north,
            west: map.bounds.west,
            east: map.bounds.east,
        }
        .grown(0.01),
    )?
    .ok_or("outside GEOID18")?;
    let mhw = |s| -> Result<f64, String> {
        let g = geodesy::wgs84_to_nad83(axis.position(s, 0.));
        let h = geoid
            .at(g.lat.to_degrees(), g.lon.to_degrees())
            .ok_or("truss outside geoid")?;
        Ok(geodesy::nad83_to_wgs84(Geodetic {
            height: h + d.mhw_navd88_m,
            ..g
        })
        .height)
    };
    let east_top =
        west_top + (d.clearances_ft[1] - d.clearances_ft[0]) * FT + mhw(east)? - mhw(west)?;
    // Sample the eastern half of the western main span and its anchor arm.
    // Mirror about the channel and translate the same design to its eastern
    // counterpart. Ten divisions per half capture the curved silhouette.
    let mut crown = Vec::new();
    let mut shell = Vec::new();
    // The cross-frame masks the upper road near each channel pier. Pavement
    // visible on either side anchors the short interpolation through it.
    let before = 0.65 * half;
    let after = 1.35 * half;
    let bridge_over_pier = [
        [before, road(west + before, 15.)?],
        [after, road(west + after, 15.)?],
    ];
    for i in 0..=20 {
        let x = half * i as f64 / 10.;
        let s = west + x;
        let deck = if (before..after).contains(&x) {
            at(&bridge_over_pier, x)
        } else {
            road(s, 12.)?
        };
        let roof = median(
            section
                .sections
                .iter()
                .filter(|p| (p.0 - s).abs() < 9.)
                .map(|p| p.1)
                .collect(),
        )?;
        let roof = if i == 10 { pier.1 } else { roof };
        crown.push([x, deck - west_top]);
        shell.push([x, (roof - deck).max(0.)]);
    }
    // Follow the mapped upper carriageway on both shores. The lower
    // centreline disappears under the upper surface as the approaches
    // converge; using that strip alone switches floors at the merge.
    let regular_start = west - 2. * half - d.regular_bays[0] as f64 * bay;
    let regular_end = east + 2. * half + d.regular_bays[2] as f64 * bay;
    let mut control = Vec::new();
    let mut lower_shore = Vec::new();
    for s in (0..axis.last() as usize).step_by(25).map(|s| s as f64) {
        if centres.iter().any(|c| (s - c).abs() < 2. * half + 20.) {
            continue;
        }
        let upper = section
            .parallel_profile
            .iter()
            .chain(&shore.parallel_profile)
            .filter(|p| (p[0] - s).abs() < 25.)
            .map(|p| p[1])
            .collect();
        if let Ok(h) = median(upper) {
            control.push([s, h]);
            if !(regular_start..=regular_end).contains(&s) {
                // On the way into the stack the lower road cannot be more
                // than one storey below the upper. Once the decks overlap,
                // rays down the mapped lower way hit the upper road. Take
                // the upper-minus-separation there, and use the measured
                // lower surface where the carriageways are side by side.
                let measured_lower = road(s, 25.)?;
                lower_shore.push([s, measured_lower, h]);
            }
        }
    }
    for (&centre, top) in centres.iter().zip([west_top, east_top]) {
        for &[x, z] in &crown {
            for sign in [-1., 1.] {
                control.push([centre + sign * x, top + z]);
            }
        }
    }
    control.sort_by(|a, b| a[0].total_cmp(&b[0]));
    control.dedup_by(|a, b| (a[0] - b[0]).abs() < 0.01);
    let mut lower_control: Vec<_> = control
        .iter()
        .filter(|p| (regular_start..=regular_end).contains(&p[0]))
        .map(|p| [p[0], p[1] - delta])
        .collect();
    for [s, low, high] in lower_shore {
        let p = axis.position(s, 0.);
        let gap = upper_axis.locate(p.lat, p.lon).1.abs();
        lower_control.push([
            s,
            if gap > width * 0.75 {
                low
            } else {
                high - delta
            },
        ]);
    }
    lower_control.sort_by(|a, b| a[0].total_cmp(&b[0]));
    // Outer edges of high steel on both sides, measured over the open
    // main span. This places both decks about the same physical axis.
    let sides = |j| {
        median(
            section
                .sections
                .iter()
                .filter(|p| (p.0 - west).abs() < half && p.1 > west_top + 3.)
                .filter_map(|p| p.3.map(|v| v[j]))
                .collect(),
        )
    };
    let left = sides(0)?;
    let right = sides(1)?;
    let centre_offset = (left + right) / 2.;
    let steel_width = right - left;
    if steel_width < width {
        return Err(format!(
            "exterior steel {steel_width} m narrower than portal {width} m"
        ));
    }
    let plan = Plan::at(axis.position((west + east) / 2., 0.));
    let local = |s, o, h| {
        plan.of(geodesy::to_ecef(Geodetic {
            height: h,
            ..axis.position(s, centre_offset + o)
        }))
    };
    let ll = |s| {
        let g = axis.position(s, 0.);
        [g.lat.to_degrees(), g.lon.to_degrees()]
    };
    let mut bays = Vec::new();
    let mut supports = Vec::new();
    let mut s = regular_start;
    for (i, count) in d.regular_bays.into_iter().enumerate() {
        let regular = std::iter::repeat_n((bay, d.panels, false), count);
        let cantilever = [
            (half, d.panels, true),
            (2. * half, 2 * d.panels, true),
            (half, d.panels, true),
        ];
        for (len, panels, through) in
            regular.chain(cantilever.into_iter().take(if i < 2 { 3 } else { 0 }))
        {
            supports.push(ll(s));
            let mut lower = Vec::new();
            let mut upper = Vec::new();
            for j in 0..=panels {
                let x = s + len * j as f64 / panels as f64;
                let road = at(&control, x);
                let rise = if through {
                    at(&shell, (x - centres[i]).abs())
                } else {
                    0.
                };
                lower.push([-0.5, 0.5].map(|o| local(x, o * steel_width, road - delta)));
                upper.push([-0.5, 0.5].map(|o| local(x, o * steel_width, road + rise)));
            }
            bays.push(json!({"lower":lower,"upper":upper,"through":through}));
            s += len;
        }
    }
    supports.push(ll(s));
    let range = [ll(regular_start), ll(regular_end)];
    let half_width = d.channel_widths_ft[0] * FT / 2.;
    let edge = at(&control, west - half_width).min(at(&control, west + half_width));
    let depth = edge - delta - mhw(west)? - d.clearances_ft[0] * FT;
    let mut centreline = Vec::new();
    for i in 0..=((regular_end - regular_start) / 100.).ceil() as usize {
        let p = axis.position(
            (regular_start + i as f64 * 100.).min(regular_end),
            centre_offset,
        );
        centreline.push([p.lat.to_degrees(), p.lon.to_degrees()]);
    }
    if !(0.2..6.).contains(&depth) {
        return Err(format!("lidar road to charted soffit {depth:.2} m"));
    }
    for (way, path, lower) in [(d.upper, &a.upper, false), (d.lower, &a.lower, true)] {
        let profile: Vec<_> = (if lower { &lower_control } else { &control })
            .iter()
            .map(|&[s, h]| {
                let [lat, lon] = ll(s);
                [lat, lon, h]
            })
            .collect();
        let piers = if lower { supports.as_slice() } else { &[] };
        let profile = json!({"ways":[way],"profile":profile,"source":"2010 and 2025 lidar, Caltrans repeated cantilevers and NOAA channel clearances","through_truss":{"range":range,"centreline":centreline,"piers":piers,"width":width,"paved_width":d.roadway_width_ft * FT,"depth":depth}});
        fs::write(path, profile.to_string()).map_err(|e| e.to_string())?;
    }
    // Apply the same fixed-bridge channel indication used at Dumbarton
    // independently to each navigable span (33 CFR 118.65).
    let mut lamps = Vec::new();
    let mut light = |what: &str, at: glam::DVec3, fixture, facing: f32| {
        lamps.push(lights::Light {
            what: what.into(),
            at: at.to_array(),
            fixture,
            ground: false,
            mount: 0.,
            phase: 0.,
            facing,
        })
    };
    for &centre in &centres {
        for side in [-1., 1.] {
            let at = local(
                centre,
                side * steel_width / 2.,
                at(&control, centre) - delta - depth,
            );
            light(
                "channel_centre",
                plan.position(at),
                lights::Fixture::Channel { green: true },
                0.,
            );
            for s in [centre - half, centre + half] {
                let f = axis.frame(s);
                let g = axis.position(s, centre_offset + side * steel_width / 2.);
                let outward = f.right * side;
                let north = glam::DVec3::new(
                    -g.lat.sin() * g.lon.cos(),
                    -g.lat.sin() * g.lon.sin(),
                    g.lat.cos(),
                );
                let east = glam::DVec3::new(-g.lon.sin(), g.lon.cos(), 0.);
                let az = outward.dot(east).atan2(outward.dot(north)).to_degrees();
                light(
                    "channel_pier",
                    geodesy::to_ecef(Geodetic {
                        height: mhw(s)? + 2.,
                        ..g
                    }),
                    lights::Fixture::Channel { green: false },
                    az as f32,
                );
            }
        }
    }
    for &[lat, lon, h] in section.pole_heads.iter().chain(&shore.pole_heads) {
        light(
            "roadway",
            geodesy::to_ecef(Geodetic::from_degrees(lat, lon, h)),
            d.fixture,
            0.,
        );
    }
    let set = lights::Set {
        format: lights::FORMAT,
        name: d.name.clone(),
        attribution: vec![map.attribution.clone()],
        sources: d.sources.clone(),
        lights: lamps,
    };
    fs::write(
        a.lights,
        serde_json::to_vec(&set).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let data = json!({"name":d.name,"plan":plan,"attribution":d.sources,"osm_ways":[],"osm_relations":[],"bays":bays,"member_width":width/20.,"channels":centres.map(ll),"deck_separation":delta,"deck_depth":depth,"centre_offset":centre_offset,"steel_width":steel_width});
    fs::write(a.truss, data.to_string()).map_err(|e| e.to_string())?;
    eprintln!(
        "{}: {} through and connecting bays, measured floor separation {delta:.2} m, road to channel soffit {depth:.2} m",
        d.name,
        bays.len()
    );
    laps::lap("register truss elevation, deck profiles and surveyed silhouette");
    Ok(())
}
