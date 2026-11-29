//! A covered stadium's exterior in polar sections. The map identifies the
//! building, the point cloud supplies metre coordinates (including all levels).
mod datum;
mod lidar;
mod local_cloud;
mod nadcon;
use clap::Parser;
use geodesy::Geodetic;
use glam::DVec2;
use landmark::{osm::Extract, plan::Plan};
use serde_json::{Value, json};
use std::{f64::consts::TAU, fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    way: i64,
    #[arg(long)]
    name: String,
    #[arg(long)]
    attribution: String,
    /// Vertical distance below the measured central roof separating the
    /// main roof from the lower annular terraces. Picked in the lidar profile.
    #[arg(long)]
    roof_drop: f64,
    /// Stacked facade drums, from the architect's description.
    #[arg(long, conflicts_with = "brace_count")]
    drums: Option<usize>,
    /// Single ribbed metal facade under an overhanging roof.
    #[arg(long, conflicts_with_all = ["drums", "brace_count"])]
    steel_wall: bool,
    /// Circular roof and repeated perimeter frames in the original design.
    #[arg(long, requires = "brace_height")]
    brace_count: Option<usize>,
    #[arg(long, requires = "brace_count")]
    brace_height: Option<f64>,
    /// A mapped entrance or plaza node and the published glazed height (m).
    #[arg(long,value_parser = atrium)]
    atrium: Vec<(i64, f64)>,
    /// Total glazed curtain-wall area in square metres from the facade contractor.
    #[arg(long, requires = "atrium")]
    glass_area: Option<f64>,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    nadcon: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}

fn atrium(s: &str) -> Result<(i64, f64), String> {
    let (id, height) = s
        .split_once(':')
        .ok_or("atrium needs a mapped node and height")?;
    Ok((
        id.parse::<i64>().map_err(|e| e.to_string())?,
        height.parse::<f64>().map_err(|e| e.to_string())?,
    ))
}

fn q(v: &mut [f64], fraction: f64) -> Option<f64> {
    let i = (v.len().checked_sub(1)? as f64 * fraction).round() as usize;
    Some(*v.select_nth_unstable_by(i, f64::total_cmp).1)
}

const N: usize = 96;
fn median_neighbours(v: &[f64], i: usize) -> f64 {
    let mut window = [v[(i + N - 1) % N], v[i], v[(i + 1) % N]];
    q(&mut window, 0.5).unwrap()
}

fn main() -> Result<(), String> {
    let a = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(a.map).map_err(|e| e.to_string())?)?;
    let way = map.way(a.way).ok_or("missing arena way")?;
    let mut polygon = map.line(way).ok_or("missing arena footprint")?;
    if polygon.len() < 5 || polygon.pop() != polygon.first().copied() {
        return Err("arena footprint must close".into());
    }
    let ll: Vec<_> = polygon
        .iter()
        .map(|&(lat, lon)| DVec2::new(lat, lon))
        .collect();
    let middle = (ll.iter().copied().reduce(DVec2::min).unwrap()
        + ll.iter().copied().reduce(DVec2::max).unwrap())
        * 0.5;
    let plan = Plan::at(Geodetic::from_degrees(middle.x, middle.y, 0.));
    let ring: Vec<_> = ll
        .iter()
        .map(|p| {
            plan.of(geodesy::to_ecef(Geodetic::from_degrees(p.x, p.y, 0.)))
                .truncate()
        })
        .collect();
    let radius = ring.iter().map(|p| p.length()).fold(0., f64::max) + 10.;
    let cloud = local_cloud::measured(
        &a.lidar,
        &plan,
        [-radius, -radius, radius, radius],
        &a.geoid18,
        &a.nadcon,
    )?;
    laps::lap("read returns around mapped arena");
    let mut outline = Vec::new();
    for i in 0..N {
        let d = DVec2::from_angle(TAU * i as f64 / N as f64);
        let r = ring
            .iter()
            .zip(ring.iter().cycle().skip(1))
            .filter_map(|(&p, &b)| {
                let e = b - p;
                let den = d.perp_dot(e);
                let t = p.perp_dot(d) / den;
                let r = p.perp_dot(e) / den;
                ((0.0..=1.).contains(&t) && r > 0.).then_some(r)
            })
            .max_by(f64::total_cmp)
            .ok_or("arena does not surround its centre")?;
        outline.push(r);
    }
    let mut sectors = vec![Vec::new(); N];
    let mut grade = Vec::new();
    for (class, p) in cloud {
        let angle = p.y.atan2(p.x);
        let i = ((angle / TAU * N as f64).round() as i32).rem_euclid(N as i32) as usize;
        let r = p.truncate().length();
        if class == 2 && (outline[i]..outline[i] + 10.).contains(&r) {
            grade.push(p.z)
        }
        if !matches!(class, 2 | 7 | 9 | 18) && r <= outline[i] + 1. {
            sectors[i].push((r, p.z, angle));
        }
    }
    // The promenades are raised above street level. The lower decile of
    // classified exterior ground measures the approach at the foot of the
    // facade without picking an isolated low return.
    let ground = q(&mut grade, 0.1).ok_or("no classified exterior ground")?;
    let centre_height = q(
        &mut sectors
            .iter()
            .flatten()
            .filter(|(r, _, _)| *r < 5.)
            .map(|p| p.1)
            .collect::<Vec<_>>(),
        0.5,
    )
    .ok_or("no returns on central roof")?;
    let cutoff = centre_height - a.roof_drop;
    // Each bearing votes once for the roof radius. Discard the last percent
    // of isolated returns and smooth single-sector outliers round the lip.
    let round = a.brace_count.is_some();
    let radii = sectors
        .iter()
        .enumerate()
        .map(|(i, s)| {
            if !round {
                let mut strips = vec![Vec::new(); outline[i].ceil() as usize + 2];
                for &(r, z, _) in s {
                    strips[r as usize].push(z)
                }
                // Stop at the first metre of the lower terrace. Roof rails
                // beyond it must not extend the main canopy to the outer wall.
                if let Some(j) = (outline[i] as usize / 2..strips.len())
                    .find(|&j| q(&mut strips[j], 0.5).is_none_or(|z| z < cutoff))
                {
                    return Ok(j as f64);
                }
            }
            q(
                &mut s
                    .iter()
                    .filter(|p| p.1 > cutoff)
                    .map(|p| p.0)
                    .collect::<Vec<_>>(),
                0.99,
            )
            .ok_or("missing roof edge")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let radius = q(&mut radii.clone(), 0.5).unwrap();
    let rim: Vec<_> = (0..N)
        .map(|i| {
            if round {
                radius
            } else {
                median_neighbours(&radii, i)
            }
        })
        .collect();
    // Equal fractions of the measured radius line up a cap and its annulus
    // even on an oval roof. Pool all bearings on a round roof; on a drum,
    // pool adjacent bearings only so the asymmetrical eaves keep their shape.
    const STRIPS: usize = 32;
    let mut bins = vec![vec![Vec::new(); STRIPS + 1]; N];
    for (i, sector) in sectors.iter().enumerate() {
        for &(r, z, _) in sector {
            let j = (r / rim[i] * STRIPS as f64).round() as usize;
            if j <= STRIPS && z >= cutoff {
                bins[i][j].push(z)
            }
        }
    }
    let mut rows = Vec::new();
    let mut eave = Vec::new();
    let mut roof_heights = Vec::new();
    for j in 0..=STRIPS {
        let global = q(
            &mut bins
                .iter()
                .flat_map(|b| b[j].iter().copied())
                .collect::<Vec<_>>(),
            0.5,
        )
        .ok_or("empty roof strip")?;
        let z: Vec<_> = (0..N)
            .map(|i| {
                if round || j == 0 {
                    return global;
                }
                q(
                    &mut [(i + N - 1) % N, i, (i + 1) % N]
                        .into_iter()
                        .flat_map(|k| bins[k][j].iter().copied())
                        .collect::<Vec<_>>(),
                    0.5,
                )
                .unwrap_or(global)
            })
            .collect();
        let profile: Vec<_> = (0..N)
            .map(|i| [rim[i] * j as f64 / STRIPS as f64, z[i]])
            .collect();
        roof_heights.push(global);
        rows.push(json!({"profile":profile,"finish":"membrane"}));
        if j == STRIPS {
            eave = z
        }
    }
    let top = q(&mut eave.clone(), 0.5).unwrap();
    let mut braces = Value::Null;
    if let (Some(count), Some(height)) = (a.brace_count, a.brace_height) {
        // The newer lid drops onto the original concrete dish. Its steepest
        // downward step locates the join independently of the lid diameter.
        let join = roof_heights
            .windows(2)
            .enumerate()
            .max_by(|(_, a), (_, b)| (a[0] - a[1]).total_cmp(&(b[0] - b[1])))
            .ok_or("missing roof profile")?
            .0
            + 1;
        for row in &mut rows[join..] {
            row["finish"] = json!("concrete");
        }
        if count == 0 || height <= 0. {
            return Err("invalid perimeter frames".into());
        }
        // Fold facade returns at the crossing elevation into one repeating
        // bay. The highest-density interval gives the crossing's phase;
        // the central half of its returns measures the apparent member width.
        let mut crossing = Vec::new();
        let mid = top - height * 0.5;
        for &(r, z, angle) in sectors.iter().flatten() {
            if (z - mid).abs() < 0.5 && (r - radius).abs() < 2. {
                crossing.push((angle, r));
            }
        }
        if crossing.len() < count {
            return Err(format!("only {} frame returns", crossing.len()));
        }
        let wave = crossing
            .iter()
            .map(|(ang, _)| DVec2::from_angle(*ang * count as f64))
            .sum::<DVec2>();
        let phase = wave.y.atan2(wave.x) / count as f64;
        let period = TAU / count as f64;
        let mut offsets: Vec<_> = crossing
            .iter()
            .map(|(angle, _)| {
                ((*angle - phase + period * 0.5).rem_euclid(period) - period * 0.5) * radius
            })
            .collect();
        let width = q(&mut offsets, 0.75).unwrap() - q(&mut offsets, 0.25).unwrap();
        let outer = q(&mut crossing.iter().map(|p| p.1).collect::<Vec<_>>(), 0.8).unwrap();
        let glass = q(&mut crossing.iter().map(|p| p.1).collect::<Vec<_>>(), 0.1).unwrap();
        for (r, z, mat) in [
            (glass, top, "concrete"),
            (glass, top - height, "glass"),
            (glass, ground, "concrete"),
        ] {
            rows.push(json!({"profile":vec![[r,z];N],"finish":mat}));
        }
        braces = json!({"count":count,"radius":outer,"top":top,"height":height,"width":width,"phase":phase-period*0.5});
    } else {
        let drums = a
            .drums
            .or(a.steel_wall.then_some(1))
            .filter(|n| *n > 0)
            .ok_or("missing facade drum count")?;
        // For each measured circumference sample the outer returns of the
        // corresponding horizontal band. The map supplies a wall where
        // overhead lidar does not reach behind an overhang.
        // Measure the flat terrace around the main lid in the step below
        // the cutoff. A single horizontal ring carries this roof surface.
        let mut terrace_returns = sectors
            .iter()
            .enumerate()
            .flat_map(|(i, s)| {
                let lip = rim[i];
                s.iter()
                    .filter(move |p| p.0 > lip + 1. && p.1 < cutoff && p.1 > top - a.roof_drop * 2.)
                    .map(|p| p.1)
            })
            .collect::<Vec<_>>();
        let top = q(&mut terrace_returns, 0.5).unwrap_or(top);
        rows.push(
            json!({"profile":rim.iter().map(|r|[*r,top]).collect::<Vec<_>>(),"finish":"metal"}),
        );
        let mut outlines = Vec::new();
        for j in (0..drums).rev() {
            let lo = ground + (top - ground) * j as f64 / drums as f64;
            let hi = ground + (top - ground) * (j + 1) as f64 / drums as f64;
            let radii: Vec<_> = sectors
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let mut sample: Vec<_> = s
                        .iter()
                        .filter(|p| p.0 > rim[i] * 0.8 && (lo..hi).contains(&p.1))
                        .map(|p| p.0)
                        .collect();
                    if sample.len() < 5 {
                        outline[i]
                    } else {
                        q(&mut sample, 0.95).unwrap()
                    }
                })
                .collect();
            outlines.push((
                lo,
                hi,
                (0..N)
                    .map(|i| median_neighbours(&radii, i))
                    .collect::<Vec<_>>(),
            ));
        }
        for (j, (lo, hi, r)) in outlines.iter().enumerate() {
            for (mat, z) in [
                ("metal", hi),
                (
                    if j == drums - 1 && !a.steel_wall {
                        "glass"
                    } else {
                        "metal"
                    },
                    lo,
                ),
            ] {
                rows.push(
                    json!({"profile":r.iter().map(|x|[*x,*z]).collect::<Vec<_>>(),"finish":mat}),
                );
            }
        }
    }
    let mut atria = Vec::new();
    if !a.atrium.is_empty() {
        let area = a.glass_area.ok_or("atria need a measured glazing area")?;
        let heights: f64 = a.atrium.iter().map(|p| p.1).sum();
        for (id, height) in a.atrium {
            let node = map.node(id).ok_or("missing atrium reference point")?;
            let p = plan.of(geodesy::to_ecef(Geodetic::from_degrees(
                node.lat, node.lon, 0.,
            )));
            // Equal arc lengths partition the published total glazed area.
            // Exact facade panel boundaries are absent from the map.
            atria.push(json!({"angle":p.y.atan2(p.x),"width":area/heights,"top":ground+height}));
        }
    }
    let mut out = json!({"name":a.name,"attribution":[a.attribution,map.attribution],"plan":plan,"osm_ways":[a.way],"osm_relations":[],
                    "ground":ground,"roof_edge_radius_median":radius,"shell":{"rows":rows,"braces":braces,"atria":atria}});
    if a.steel_wall {
        out["street_grade"] = json!([q(&mut grade, 0.1), q(&mut grade, 0.9)]);
    }
    laps::lap("measure roof and facade sections");
    fs::write(a.out, serde_json::to_vec(&out).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}
