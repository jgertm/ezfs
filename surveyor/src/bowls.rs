//! A stadium in radial sections between its mapped field opening and outside wall.
mod datum;
mod field_grade;
mod lidar;
mod light_banks;
mod local_cloud;
mod nadcon;

use clap::Parser;
use geodesy::Geodetic;
use glam::DVec2;
use landmark::{osm::Extract, plan::Plan};
use serde_json::json;
use std::{collections::BTreeSet, f64::consts::TAU, fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    relation: i64,
    #[arg(long)]
    opening: i64,
    #[arg(long)]
    field: i64,
    /// Closed mapped display housings with height and min_height above grade.
    #[arg(long, value_delimiter = ',')]
    screens: Vec<i64>,
    /// Optional box of suites beside the stands, measured separately.
    #[arg(long)]
    suite: Option<i64>,
    /// Number of free-standing floodlight arrays in the operator’s inventory.
    #[arg(long, default_value_t = 0)]
    banks: usize,
    /// Mapped outfield fence. The published centre-field height is used for
    /// the thin wire and wall, which the two-dimensional way cannot measure.
    #[arg(long, requires = "fence_height")]
    fence: Option<i64>,
    #[arg(long, requires = "fence")]
    fence_height: Option<f64>,
    /// Nested playing surfaces in the grass, outermost first (clay, grass, clay).
    #[arg(long, value_delimiter = ',')]
    infield: Vec<i64>,
    /// Representative colours/materials of the seating and outside walls.
    #[arg(long, value_parser = ["red", "green"])]
    seating: String,
    #[arg(long, value_parser = ["brick", "concrete"])]
    exterior: String,
    #[arg(long)]
    name: String,
    #[arg(long)]
    attribution: String,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    nadcon: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long, num_args = 1.., required = true)]
    terrain: Vec<PathBuf>,
    #[arg(long)]
    leaf_level: u8,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}

fn quantile(v: &mut [f64], q: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let i = ((v.len() - 1) as f64 * q).round() as usize;
    Some(*v.select_nth_unstable_by(i, f64::total_cmp).1)
}

// First intersection along a ray from the centre of the field.
fn boundary(ring: &[DVec2], direction: DVec2) -> Option<f64> {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .filter_map(|(&a, &b)| {
            let edge = b - a;
            let d = direction.perp_dot(edge);
            let u = a.perp_dot(direction) / d;
            let r = a.perp_dot(edge) / d;
            ((0.0..=1.0).contains(&u) && r > 0.).then_some(r)
        })
        .min_by(f64::total_cmp)
}

// Isotonic least-squares fit using the pool-adjacent-violators algorithm.
fn increasing(z: &mut [f64]) {
    let mut blocks: Vec<(f64, usize)> = Vec::new();
    for &h in z.iter() {
        blocks.push((h, 1));
        while blocks.len() > 1 {
            let i = blocks.len() - 2;
            let (a, n) = blocks[i];
            let (b, m) = blocks[i + 1];
            if a / n as f64 <= b / m as f64 {
                break;
            }
            blocks.pop();
            blocks[i] = (a + b, n + m);
        }
    }
    let mut start = 0;
    for (sum, count) in blocks {
        z[start..start + count].fill(sum / count as f64);
        start += count;
    }
}

fn main() -> Result<(), String> {
    let a = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(&a.map).map_err(|e| e.to_string())?)?;
    let relation = map
        .relations
        .iter()
        .find(|r| r.id == a.relation)
        .ok_or("missing mapped stadium")?;
    let outer = relation
        .members
        .iter()
        .find(|m| m.role == "outer")
        .ok_or("missing outer wall")?
        .id;
    let line = |id| {
        let mut p = map
            .way(id)
            .and_then(|w| map.line(w))
            .ok_or_else(|| format!("missing footprint {id}"))?;
        if p.first() != p.last() || p.len() < 4 {
            return Err(format!("open footprint {id}"));
        }
        p.pop();
        Ok(p)
    };
    let field = line(a.field)?;
    let limits = field.iter().map(|&(y, x)| DVec2::new(y, x)).fold(
        (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(p), hi.max(p)),
    );
    let c = (limits.0 + limits.1) * 0.5;
    let plan = Plan::at(Geodetic::from_degrees(c.x, c.y, 0.));
    let polygon = |id| -> Result<Vec<DVec2>, String> {
        Ok(line(id)?
            .into_iter()
            .map(|(y, x)| {
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(y, x, 0.)))
                    .truncate()
            })
            .collect())
    };
    let wall = polygon(outer)?;
    let opening = polygon(a.opening)?;
    let pitch = polygon(a.field)?;
    let suite = a.suite.map(polygon).transpose()?.unwrap_or_default();
    let infield = a
        .infield
        .iter()
        .map(|&id| polygon(id))
        .collect::<Result<Vec<_>, _>>()?;
    let arrays = |v: &[DVec2]| v.iter().map(|p| p.to_array()).collect::<Vec<_>>();
    let inside = |ring: &[[f64; 2]], p: DVec2| landmark::plan::inside(ring, p);
    let (wall_xy, pitch_xy, suite_xy) = (arrays(&wall), arrays(&pitch), arrays(&suite));
    let limit = wall.iter().map(|p| p.abs()).fold(DVec2::ZERO, DVec2::max) + DVec2::splat(5.);
    let cloud = local_cloud::measured(
        &a.lidar,
        &plan,
        [-limit.x, -limit.y, limit.x, limit.y],
        &a.geoid18,
        &a.nadcon,
    )?;
    laps::lap("read stadium returns in the local plane");
    // 128 bearings, 16 strips from field to wall. A bin spans about 3–8 m
    // along the seats. Its upper quartile follows the upper occupied surface
    // above concourse returns without taking the light standards for seating.
    const N: usize = 128;
    const R: usize = 16;
    let mut bins = vec![vec![Vec::new(); R]; N];
    let mut bounds = Vec::with_capacity(N);
    for i in 0..N {
        let d = DVec2::from_angle(TAU * i as f64 / N as f64);
        let inner = boundary(&opening, d).ok_or("opening does not surround field")?;
        let mut outer = boundary(&wall, d).ok_or("outside wall does not surround field")?;
        if let Some(r) = boundary(&suite, d) {
            outer = outer.min(r);
        }
        if outer <= inner {
            return Err(format!("inverted stadium section {i}"));
        }
        bounds.push([inner, outer]);
    }
    let highs = if a.banks == 0 {
        Vec::new()
    } else {
        cloud
            .iter()
            .filter(|(class, p)| !matches!(class, 7 | 9 | 18) && inside(&wall_xy, p.truncate()))
            .map(|(_, p)| *p)
            .collect()
    };
    let banks = light_banks::measure(&highs, a.banks)?;
    let bank_floor = banks
        .iter()
        .map(|p| p.bottom)
        .min_by(f64::total_cmp)
        .unwrap_or(f64::INFINITY);
    let mut screens = Vec::new();
    for id in a.screens {
        let outline = polygon(id)?;
        let centre = outline.iter().sum::<DVec2>() / outline.len() as f64;
        let way = map.way(id).ok_or("missing display housing")?;
        let height = |key| -> Result<f64, String> {
            way.tags
                .get(key)
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| format!("missing {key} on screen {id}"))
        };
        // A building part's heights are above local grade. Use the exterior
        // ground within one screen length, beyond the enclosing stadium wall.
        let length = outline
            .iter()
            .flat_map(|a| outline.iter().map(move |b| a.distance(*b)))
            .fold(0.0, f64::max);
        let mut grade = cloud
            .iter()
            .filter(|(class, p)| {
                *class == 2
                    && p.truncate().distance(centre) <= length
                    && !inside(&wall_xy, p.truncate())
            })
            .map(|(_, p)| p.z)
            .collect::<Vec<_>>();
        let ground = quantile(&mut grade, 0.5).ok_or("no ground outside screen")?;
        let bottom = ground + height("min_height")?;
        let top = ground + height("height")?;
        if bottom >= top {
            return Err(format!("inverted screen {id}"));
        }
        screens.push((outline, bottom, top));
    }
    let screen_areas: Vec<_> = screens.iter().map(|(p, z, _)| (arrays(p), *z)).collect();
    let mut turf = Vec::new();
    let mut suite_heights = Vec::new();
    for (class, p) in cloud {
        if matches!(class, 7 | 9 | 18) || p.z >= bank_floor {
            continue;
        }
        let xy = p.truncate();
        if screen_areas
            .iter()
            .any(|(outline, z)| p.z >= *z && inside(outline, xy))
        {
            continue;
        }
        if !suite.is_empty() && inside(&suite_xy, xy) {
            suite_heights.push(p.z);
            continue;
        }
        if inside(&pitch_xy, xy) {
            turf.push(p.z);
            continue;
        }
        let i = ((xy.y.atan2(xy.x) / TAU * N as f64).round() as i64).rem_euclid(N as i64) as usize;
        let [start, end] = bounds[i];
        let along = (xy.length() - start) / (end - start);
        if (0.0..1.0).contains(&along) {
            bins[i][(along * R as f64) as usize].push(p.z);
        }
    }
    let floor = quantile(&mut turf, 0.5).ok_or("no playing surface returns")?;
    let terrain = landmark_ground::Ground::new(&landmark_ground::blocks(&a.terrain), a.leaf_level)?;
    let field_plane = field_grade::field_plane(&terrain, &plan, &opening, floor)?;
    let mut profiles = Vec::new();
    for (i, row) in bins.iter_mut().enumerate() {
        let z: Vec<_> = row.iter_mut().map(|v| quantile(v, 0.75)).collect();
        if z.iter().all(Option::is_none) {
            return Err(format!("no seating returns on bearing {i}"));
        }
        let filled = std::array::from_fn::<_, R, _>(|j| {
            z.iter()
                .enumerate()
                .filter_map(|(k, h)| Some((j.abs_diff(k), (*h)?)))
                .min_by_key(|v| v.0)
                .unwrap()
                .1
                .max(floor)
        });
        profiles.push(filled);
    }
    let mut sections = Vec::new();
    for (i, &[start, end]) in bounds.iter().enumerate() {
        // Five neighbouring bearings span one run of stands. Their median
        // removes the occasional view through the deck to a concourse or up
        // to a pole. Fit the continuous roof/rake, not those individual hits.
        let mut z: [f64; R] = std::array::from_fn(|j| {
            let mut v: [f64; 5] = std::array::from_fn(|k| profiles[(i + N + k - 2) % N][j]);
            v.sort_by(f64::total_cmp);
            v[2]
        });
        let rim = (0..R).max_by(|&a, &b| z[a].total_cmp(&z[b])).unwrap();
        increasing(&mut z[..=rim]);
        z[rim..].reverse();
        increasing(&mut z[rim..]);
        z[rim..].reverse();
        let sample = |at: f64| {
            let j = at.floor() as usize;
            let h = z[j] + (at - j as f64) * (z[(j + 1).min(R - 1)] - z[j]);
            [start + (end - start) * (at + 0.5) / R as f64, h]
        };
        // Join rim to rim even when its distance from the field varies.
        // Connecting a roof ridge to the underside of the next section
        // instead puts diagonal creases across otherwise continuous tiers.
        let mut section = vec![[start, floor], [start, z[0]]];
        for j in 0..=8 {
            section.push(sample(rim as f64 * j as f64 / 8.));
        }
        for j in 1..=3 {
            section.push(sample(rim as f64 + (R - 1 - rim) as f64 * j as f64 / 3.));
        }
        section.extend([[end, z[R - 1]], [end, floor]]);
        sections.push(section);
    }
    let mut owned = BTreeSet::from([outer]);
    for w in &map.ways {
        if w.tags.contains_key("building:part")
            && let Ok(r) = polygon(w.id)
        {
            let centre = r.iter().sum::<DVec2>() / r.len() as f64;
            if inside(&wall_xy, centre) {
                owned.insert(w.id);
            }
        }
    }
    // Completely enclosed mapped parts of the stadium can themselves be relations.
    let mut relations = BTreeSet::from([a.relation]);
    for r in &map.relations {
        if r.tags.contains_key("building:part")
            && r.members.iter().filter(|m| m.role == "outer").any(|m| {
                polygon(m.id)
                    .is_ok_and(|p| inside(&wall_xy, p.iter().sum::<DVec2>() / p.len() as f64))
            })
        {
            relations.insert(r.id);
        }
    }
    let sport = map
        .way(a.field)
        .and_then(|w| w.tags.get("sport"))
        .ok_or("unidentified playing field")?;
    let fence = if let Some(id) = a.fence {
        map.way(id)
            .and_then(|w| map.line(w))
            .ok_or("missing outfield fence")?
            .into_iter()
            .map(|(lat, lon)| {
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                    .truncate()
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let data = json!({
        "name": a.name,
        "plan": plan,
        "attribution": [a.attribution, map.attribution],
        "osm_ways": owned,
        "osm_relations": relations,
        "sport": sport,
        "seating": a.seating,
        "exterior": a.exterior,
        "sections": sections,
        "opening": opening,
        "floor": floor,
        "field_plane": field_plane,
        "field": pitch,
        "field_returns": turf.len(),
        "infield": infield,
        "fence": fence,
        "fence_height": a.fence_height,
        "suite": suite,
        "suite_top": quantile(&mut suite_heights, 0.9),
        "banks": banks,
        "screens": screens,
    });
    laps::lap("measure field, stands and roof");
    fs::write(a.out, serde_json::to_vec(&data).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}
