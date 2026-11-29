//! A stadium in radial sections between its mapped field opening and outside wall.
mod datum;
mod field_grade;
mod goals;
mod lidar;
mod light_banks;
mod local_cloud;
mod nadcon;
mod tiers;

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
    /// The map locates a collegiate field, whose paint is laid out to NCAA Rule 1.
    #[arg(long)]
    college_field: bool,
    /// Pitch width in metres from the operator, when the map traces the
    /// entire grass opening. The two goal positions are measured from lidar.
    #[arg(long)]
    soccer_width: Option<f64>,
    /// Closed mapped display housings with height and min_height above grade.
    #[arg(long, value_delimiter = ',')]
    screens: Vec<i64>,
    /// Complete display structures outside the stadium wall. Each mapped
    /// building includes its elevated screen and the parts supporting it.
    #[arg(long, value_delimiter = ',')]
    screen_assemblies: Vec<i64>,
    /// Display whose mapped housing has a surveyed top and whose operator
    /// publishes its face height in metres. The return at the upper decile
    /// measures the top while rejecting individual fixtures above it.
    #[arg(long, requires = "display_height")]
    display: Option<i64>,
    #[arg(long, requires = "display")]
    display_height: Option<f64>,
    /// Optional box of suites beside the stands, measured separately.
    #[arg(long)]
    suite: Option<i64>,
    /// Number of free-standing floodlight arrays in the operator’s inventory.
    #[arg(long, default_value_t = 0)]
    banks: usize,
    /// Metres outside the mapped exterior in which freestanding lights stand.
    #[arg(long, default_value_t = 0.)]
    bank_margin: f64,
    /// Mapped outfield fence. The published centre-field height is used for
    /// the thin wire and wall, which the two-dimensional way cannot measure.
    #[arg(long, requires = "fence_height")]
    fence: Option<i64>,
    #[arg(long, requires = "fence")]
    fence_height: Option<f64>,
    /// Nested playing surfaces in the grass, outermost first (clay, grass, clay).
    #[arg(long, value_delimiter = ',')]
    infield: Vec<i64>,
    /// Mapped nodes of the first field-facing corner of each structural side,
    /// in counterclockwise order. Each side has an OSM node, name and ordered
    /// picks in metres from the field edge (s=seats, r=roof, c=concourse).
    #[arg(long, num_args = 1.., required = true)]
    stand: Vec<String>,
    /// Representative colours/materials of the seating and outside walls.
    #[arg(long, value_parser = ["red", "green", "aluminum"])]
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
    let limit = wall.iter().map(|p| p.abs()).fold(DVec2::ZERO, DVec2::max)
        + DVec2::splat(5.0f64.max(a.bank_margin));
    let cloud = local_cloud::samples(
        &a.lidar,
        &plan,
        [-limit.x, -limit.y, limit.x, limit.y],
        &a.geoid18,
        &a.nadcon,
        |c, p, i| (c, p, i),
    )?;
    laps::lap("read stadium returns in the local plane");
    // 128 field-to-wall bearings. A one-metre bin runs across the seats;
    // its upper quartile rejects returns under a deck. Each bearing has
    // one vote in the median trace, regardless of laser return density.
    const N: usize = 128;
    let mapped_opening = opening;
    let mut turf_edge = Vec::new();
    let opening = if a.soccer_width.is_some() {
        // The map records the old baseball layout. Separate the bright turf,
        // darker warning track and rising stands in one-metre radial bins.
        // The fifth percentile at midfield sets the grass threshold within
        // this flight strip, independently of the scanner's intensity units.
        let centre: Vec<_> = cloud
            .iter()
            .filter(|(_, p, _)| p.truncate().length() < 20.)
            .collect();
        let grass = quantile(
            &mut centre.iter().map(|p| p.2 as f64).collect::<Vec<_>>(),
            0.05,
        )
        .ok_or("no midfield intensity")?;
        let base = quantile(&mut centre.iter().map(|p| p.1.z).collect::<Vec<_>>(), 0.5).unwrap();
        let mut bins = vec![vec![Vec::new(); limit.length().ceil() as usize + 1]; N];
        for &(class, p, intensity) in &cloud {
            if matches!(class, 7 | 18) {
                continue;
            }
            let i =
                ((p.y.atan2(p.x) / TAU * N as f64).round() as i64).rem_euclid(N as i64) as usize;
            bins[i][p.truncate().length() as usize].push((p.z, intensity));
        }
        let mut measured = Vec::new();
        for (i, ray) in bins.iter().enumerate() {
            let d = DVec2::from_angle(TAU * i as f64 / N as f64);
            let mapped = boundary(&mapped_opening, d).ok_or("missing mapped field edge")?;
            let start = (mapped * 0.7) as usize;
            let end = boundary(&wall, d).ok_or("missing exterior")? as usize;
            let trace = ray[start..end]
                .iter()
                .map(|bin| {
                    let z = quantile(&mut bin.iter().map(|p| p.0).collect::<Vec<_>>(), 0.5);
                    let intensity =
                        quantile(&mut bin.iter().map(|p| p.1 as f64).collect::<Vec<_>>(), 0.5);
                    (z, intensity)
                })
                .collect::<Vec<_>>();
            let seats = trace
                .windows(3)
                .position(|w| w.iter().all(|p| p.0.is_some_and(|z| z > base + 0.45)))
                .ok_or(format!("missing front row at bearing {i}"))?;
            let grass_end = trace[..seats]
                .iter()
                .rposition(|p| p.1.is_some_and(|v| v >= grass))
                .ok_or("missing grass at edge")?
                + 1;
            measured.push(d * ((start + seats) as f64));
            turf_edge.push(d * ((start + grass_end) as f64));
        }
        measured
    } else {
        mapped_opening.clone()
    };
    let mut against_suite = Vec::new();
    let mut bounds = Vec::with_capacity(N);
    for i in 0..N {
        let d = DVec2::from_angle(TAU * i as f64 / N as f64);
        let inner = if !turf_edge.is_empty() {
            opening[i].length()
        } else {
            boundary(&opening, d).ok_or("opening does not surround field")?
        };
        let mut outer = boundary(&wall, d).ok_or("outside wall does not surround field")?;
        let suite_front = boundary(&suite, d).filter(|&r| r < outer);
        against_suite.push(suite_front.is_some());
        if let Some(r) = suite_front {
            outer = r;
        }
        if outer <= inner {
            return Err(format!("inverted stadium section {i}"));
        }
        bounds.push([inner, outer]);
    }
    // Width is the shortest horizontal distance to the mapped front. The
    // parallel curves round a doorway recess without bridging across a
    // whole bleacher or turning its upper rows into a copy of the doorway.
    let edges: Vec<_> = opening
        .iter()
        .zip(opening.iter().cycle().skip(1))
        .filter_map(|(&a, &b)| {
            let line = b - a;
            (line.length_squared() > 0.).then(|| (a, line, 1. / line.length_squared()))
        })
        .collect();
    let depth = |p: DVec2| {
        edges
            .iter()
            .map(|&(a, line, inv)| {
                let v = p - a;
                (v - line * (v.dot(line) * inv).clamp(0., 1.)).length_squared()
            })
            .fold(f64::INFINITY, f64::min)
            .sqrt()
    };
    let mut metre_bins: Vec<Vec<Vec<f64>>> = bounds
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let dir = DVec2::from_angle(TAU * i as f64 / N as f64);
            vec![Vec::new(); depth(dir * b[1]).ceil() as usize + 1]
        })
        .collect();
    let mut starts = Vec::new();
    for stand in &a.stand {
        let spec: Vec<_> = stand.split(':').collect();
        let [node, name, tiers] = spec.as_slice() else {
            return Err(format!("invalid stand {stand}"));
        };
        let id = node.parse::<i64>().map_err(|e| e.to_string())?;
        let idx = map
            .way(a.opening)
            .unwrap()
            .nodes
            .iter()
            .position(|&n| n == id)
            .ok_or_else(|| format!("{id} is not on the field opening"))?;
        let angle = mapped_opening[idx].y.atan2(mapped_opening[idx].x);
        let first = ((angle / TAU * N as f64).round() as i64).rem_euclid(N as i64) as usize;
        starts.push((
            first,
            *name,
            tiers
                .split(',')
                .map(tiers::Pick::parse)
                .collect::<Result<Vec<_>, _>>()?,
        ));
    }
    starts.sort_by_key(|v| v.0);
    let highs = if a.banks == 0 {
        Vec::new()
    } else {
        cloud
            .iter()
            .filter(|(class, p, _)| {
                !matches!(class, 7 | 9 | 18)
                    && (inside(&wall_xy, p.truncate())
                        || (a.bank_margin > 0.
                            && wall
                                .iter()
                                .zip(wall.iter().cycle().skip(1))
                                .any(|(&u, &v)| {
                                    let edge = v - u;
                                    let delta = p.truncate() - u;
                                    let t = (delta.dot(edge) / edge.length_squared()).clamp(0., 1.);
                                    (delta - edge * t).length_squared()
                                        <= a.bank_margin * a.bank_margin
                                })))
            })
            .map(|(_, p, _)| *p)
            .collect()
    };
    let banks = light_banks::measure(&highs, a.banks)?;
    let bank_floor = banks
        .iter()
        .map(|p| p.bottom)
        .min_by(f64::total_cmp)
        .unwrap_or(f64::INFINITY);
    let mut screens = Vec::new();
    let mut screen_ways = BTreeSet::new();
    for assembly in a.screen_assemblies {
        let envelope = polygon(assembly)?;
        let ring = arrays(&envelope);
        let before = screens.len();
        // Use the ground around the assembly for every part, including the
        // narrow columns which may themselves contain no ground returns.
        let centre = envelope.iter().sum::<DVec2>() / envelope.len() as f64;
        let radius = envelope
            .iter()
            .map(|p| p.distance(centre))
            .fold(0., f64::max);
        let mut ground: Vec<_> = cloud
            .iter()
            .filter(|(class, p, _)| {
                *class == 2
                    && p.truncate().distance(centre) <= 2. * radius
                    && !inside(&wall_xy, p.truncate())
            })
            .map(|v| v.1.z)
            .collect();
        let base = quantile(&mut ground, 0.5).ok_or("no ground beside display")?;
        for w in &map.ways {
            if !w.tags.contains_key("building:part") {
                continue;
            }
            let Some(h) = w.tags.get("height").and_then(|v| v.parse::<f64>().ok()) else {
                continue;
            };
            let part = polygon(w.id)?;
            let c = part.iter().sum::<DVec2>() / part.len() as f64;
            if inside(&ring, c) {
                let low = w
                    .tags
                    .get("min_height")
                    .map(|v| v.parse::<f64>())
                    .transpose()
                    .map_err(|e| e.to_string())?
                    .unwrap_or(0.);
                screens.push((part, base + low, base + h));
                screen_ways.insert(w.id);
            }
        }
        if screens.len() == before {
            return Err(format!("display {assembly} has no mapped parts"));
        }
        screen_ways.insert(assembly);
    }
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
            .filter(|(class, p, _)| {
                *class == 2
                    && p.truncate().distance(centre) <= length
                    && !inside(&wall_xy, p.truncate())
            })
            .map(|(_, p, _)| p.z)
            .collect::<Vec<_>>();
        let ground = quantile(&mut grade, 0.5).ok_or("no ground outside screen")?;
        let bottom = ground + height("min_height")?;
        let top = ground + height("height")?;
        if bottom >= top {
            return Err(format!("inverted screen {id}"));
        }
        screens.push((outline, bottom, top));
    }
    if let (Some(id), Some(height)) = (a.display, a.display_height) {
        let outline = polygon(id)?;
        let ring = arrays(&outline);
        let mut z = cloud
            .iter()
            .filter(|(class, p, _)| {
                !matches!(class, 7 | 9 | 18) && p.z < bank_floor && inside(&ring, p.truncate())
            })
            .map(|(_, p, _)| p.z)
            .collect::<Vec<_>>();
        let top = quantile(&mut z, 0.9).ok_or("no returns on the display housing")?;
        screens.push((outline, top - height, top));
    }
    let screen_areas: Vec<_> = screens.iter().map(|(p, z, _)| (arrays(p), *z)).collect();
    let mut exterior_grade: Vec<_> = if a.soccer_width.is_some() {
        cloud
            .iter()
            .filter(|(class, p, _)| *class == 2 && !inside(&wall_xy, p.truncate()))
            .map(|p| p.1.z)
            .collect()
    } else {
        Vec::new()
    };
    let mut turf = Vec::new();
    let mut suite_heights = Vec::new();
    for (class, p, _) in cloud {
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
            turf.push(p);
            if a.soccer_width.is_none() {
                continue;
            }
        }
        let i = ((xy.y.atan2(xy.x) / TAU * N as f64).round() as i64).rem_euclid(N as i64) as usize;
        let [start, end] = bounds[i];
        let along = (xy.length() - start) / (end - start);
        if (0.0..1.0).contains(&along) {
            let x = depth(xy);
            if x >= 0.
                && let Some(bin) = metre_bins[i].get_mut(x as usize)
            {
                bin.push(p.z);
            }
        }
    }
    let floor = quantile(&mut turf.iter().map(|p| p.z).collect::<Vec<_>>(), 0.5)
        .ok_or("no playing surface returns")?;
    let terrain = landmark_ground::Ground::new(&landmark_ground::blocks(&a.terrain), a.leaf_level)?;
    let field_plane = field_grade::field_plane(&terrain, &plan, &opening, floor)?;
    let depths: Vec<Vec<_>> = metre_bins
        .iter_mut()
        .map(|row| row.iter_mut().map(|v| quantile(v, 0.75)).collect())
        .collect();
    let mut stand_profiles = Vec::new();
    let mut failures = Vec::new();
    for k in 0..starts.len() {
        let (start, name, picks) = &starts[k];
        let start = *start;
        let stop = if k + 1 == starts.len() {
            starts[0].0 + N
        } else {
            starts[k + 1].0
        };
        let rays = start..stop;
        let max = rays
            .clone()
            .map(|i| depths[i % N].len())
            .max()
            .ok_or("empty side")?;
        let mut profile = Vec::new();
        for j in 0..max {
            let mut z = rays
                .clone()
                .filter_map(|i| depths[i % N].get(j).copied().flatten())
                .collect::<Vec<_>>();
            if z.len() * 2 < rays.len() {
                break;
            }
            profile.push(quantile(&mut z, 0.5).ok_or("empty side profile")?);
        }
        let bands = match tiers::fit(&profile, picks) {
            Ok(b) => b,
            Err(e) => {
                failures.push(format!(
                    "{name}: {e}; measured elevation strip by strip above field: {:?}",
                    profile
                        .iter()
                        .map(|h| (h - floor).round() as i32)
                        .collect::<Vec<_>>()
                ));
                continue;
            }
        };
        let mut outside = rays
            .clone()
            .filter(|i| !against_suite[i % N])
            .filter_map(|i| depths[i % N].iter().rev().flatten().next().copied())
            .collect::<Vec<_>>();
        let exterior_top = quantile(&mut outside, 0.5)
            .unwrap_or(bands.last().unwrap().back[1])
            .max(floor);
        // Save the shared bands and their intersections with the mapped
        // offset curves. Bisection to a millimetre is finer than the lidar.
        let mut stations = Vec::new();
        for i in start..=stop {
            let i = i % N;
            let dir = DVec2::from_angle(TAU * i as f64 / N as f64);
            let [foot, outside] = bounds[i];
            let width = depth(dir * outside);
            let mut radii = vec![foot];
            for band in &bands {
                let x = band.back[0];
                let (mut lo, mut hi) = (foot, outside);
                if x >= width {
                    lo = outside;
                }
                while hi - lo > 0.001 {
                    let mid = (lo + hi) * 0.5;
                    if depth(dir * mid) < x {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                radii.push((lo + hi) * 0.5);
            }
            stations.push(json!({"radii":radii,"width":width}));
        }
        stand_profiles.push(
            json!({"name":name,"bands":bands,"start":start,"stop":stop,"stations":stations,
            "median_profile":profile,"exterior_top":exterior_top}),
        );
    }
    if !failures.is_empty() {
        return Err(failures.join("\n"));
    }
    let mut owned = BTreeSet::from([outer]);
    owned.extend(screen_ways);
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
    let count = turf.len();
    let soccer = if let Some(width) = a.soccer_width {
        if sport != "soccer" || !(45.0..=90.0).contains(&width) {
            return Err("soccer layout requires a mapped soccer pitch and regulation width".into());
        }
        let goals = goals::centres(&turf, floor)?;
        // The map includes pitch-side equipment. Compare the terrain to
        // ground-level hits, excluding the goals and raised equipment.
        turf.retain(|p| (p.z - floor).abs() < 0.5);
        Some(json!({"goals":goals,"width":width}))
    } else {
        None
    };
    let mut data = json!({
        "name": a.name,
        "plan": plan,
        "attribution": [a.attribution, map.attribution],
        "osm_ways": owned,
        "osm_relations": relations,
        "sport": sport,
        "seating": a.seating,
        "exterior": a.exterior,
        "stands":stand_profiles,"bounds":bounds,"against_suite":against_suite,
        "opening": opening,
        "floor": floor,
        "field_plane": field_plane,
        "field": pitch,
        "field_returns": count,
        "terrain_minus_turf": field_grade::terrain_error(&terrain, &plan, &turf)?,
        "infield": infield,
        "fence": fence,
        "fence_height": a.fence_height,
        "suite": suite,
        "suite_top": quantile(&mut suite_heights, 0.9),
        "banks": banks,
        "screens": screens,
    });
    if a.college_field {
        data["college_field"] = json!(true);
    }
    if let Some(pitch) = soccer {
        data["soccer"] = pitch;
        data["soccer"]["turf_edge"] = json!(turf_edge);
        let mut grade = Vec::new();
        for fraction in [0.25, 0.5, 0.75] {
            grade.push(
                quantile(&mut exterior_grade, fraction)
                    .ok_or("no exterior grade around the sunken field")?,
            );
        }
        data["exterior_grade_quartiles"] = json!(grade);
    }
    laps::lap("measure field, stands and roof");
    fs::write(a.out, serde_json::to_vec(&data).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}
