//! Recover crane stations and boom attitudes from steel returns along mapped quays.
mod datum;
mod lidar;
use clap::Parser;
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::{osm::Extract, plan::Plan};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    /// Named straight quay faces, each with two OSM end nodes and the inland side.
    #[arg(long)]
    berths: PathBuf,
    #[arg(long)]
    sea: PathBuf,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    pavement: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}

#[derive(serde::Deserialize)]
struct Terminal {
    name: String,
    faces: Vec<(String, i64, i64, i32)>,
    rail_gauge: f64,
    portal_clearance: f64,
    yards: Vec<i64>,
    source: String,
}
struct Face {
    name: String,
    start: DVec2,
    along: DVec2,
    inland: DVec2,
    length: f64,
}

fn quantile(mut v: Vec<f64>, q: f64) -> Result<f64, String> {
    if v.is_empty() {
        return Err("no lidar returns in measurement".into());
    }
    v.sort_unstable_by(f64::total_cmp);
    Ok(v[((v.len() - 1) as f64 * q).round() as usize])
}

// Bin steel in 1.5 m cubes so a face seen on two flight lines has no more
// influence than one seen once. A gantry occupies contiguous along-rail
// stations well above containers. Neighbours parked side by side sometimes
// touch: divide a joined interval by this row's median isolated portal width.
fn stations(steel: &[DVec3], gauge: f64) -> Result<Vec<(f64, f64)>, String> {
    let mut bins = BTreeMap::<i32, usize>::new();
    for p in steel
        .iter()
        .filter(|p| p.z > 38. && p.y > 0. && p.y < 1.7 * gauge)
    {
        *bins.entry((p.x / 1.5).round() as i32).or_default() += 1;
    }
    let mut runs = Vec::<(i32, i32)>::new();
    for (bin, _) in bins.into_iter().filter(|(_, count)| *count >= 2) {
        if let Some(last) = runs.last_mut()
            && bin - last.1 <= 2
        {
            last.1 = bin;
        } else {
            runs.push((bin, bin));
        }
    }
    let runs: Vec<_> = runs
        .into_iter()
        .filter(|(a, b)| b - a > 4)
        .map(|(a, b)| (a as f64 * 1.5 - 0.75, (b - a + 1) as f64 * 1.5))
        .collect();
    let typical = quantile(
        runs.iter()
            .map(|r| r.1)
            .filter(|&w| w < 1.3 * gauge)
            .collect(),
        0.5,
    )?;
    Ok(runs
        .into_iter()
        .flat_map(|(a, w)| {
            let n = (w / (typical + 1.5)).round().max(1.) as usize;
            (0..n).map(move |k| {
                (
                    a + w * k as f64 / n as f64,
                    a + w * (k + 1) as f64 / n as f64,
                )
            })
        })
        .collect())
}

fn measure(face: &Face, cloud: &[(DVec3, u8)], gauge: f64) -> Result<(Vec<Value>, Value), String> {
    let mut ground = Vec::new();
    let mut cells = BTreeSet::new();
    let mut steel = Vec::new();
    for &(p, class) in cloud {
        let d = p.truncate() - face.start;
        let (s, t) = (d.dot(face.along), d.dot(face.inland));
        if !(-3. ..face.length + 3.).contains(&s) || !(-100. ..90.).contains(&t) {
            continue;
        }
        if class == 2 {
            if (3. ..gauge).contains(&t) {
                ground.push(p.z);
            }
        } else if cells.insert([
            (s / 1.5).floor() as i32,
            (t / 1.5).floor() as i32,
            (p.z / 1.5).floor() as i32,
        ]) {
            steel.push(DVec3::new(s, t, p.z));
        }
    }
    let base = quantile(ground, 0.5)?;
    for p in &mut steel {
        p.z -= base;
    }
    let mut cranes = Vec::new();
    for (lo, hi) in stations(&steel, gauge)? {
        let points: Vec<_> = steel.iter().filter(|p| p.x >= lo && p.x < hi).collect();
        // The trolley runway is the strongest horizontal band above the
        // legs and between the rails. Its waterside hinge sits above
        // the waterside foot. Measure the foot in the lowest clear steel.
        let mut heights = BTreeMap::<i32, usize>::new();
        for p in points
            .iter()
            .filter(|p| p.y > gauge / 2. && p.y < gauge && p.z > gauge)
        {
            *heights.entry(p.z.round() as i32).or_default() += 1;
        }
        let deck = *heights
            .iter()
            .max_by_key(|(_, n)| **n)
            .ok_or("no trolley runway")?
            .0 as f64;
        let feet: Vec<_> = points
            .iter()
            .filter(|p| p.y >= 0. && p.y < gauge * 0.5 && p.z > 2. && p.z < deck * 0.6)
            .map(|p| p.y)
            .collect();
        let rail = if feet.is_empty() {
            quantile(
                points
                    .iter()
                    .filter(|p| p.y >= 0. && p.z < deck)
                    .map(|p| p.y)
                    .collect(),
                0.05,
            )?
        } else {
            quantile(feet, 0.5)?
        };
        // The two wheel bogies run at ground level. Samples halfway up
        // the inclined legs understate their gauge. Require both tracks
        // to be represented within two 1.5 m cells of the wharf top.
        let track = |low, high| {
            let wheels: Vec<_> = points
                .iter()
                .filter(|p| p.z > 0. && p.z <= 3. && p.y >= low && p.y < high)
                .map(|p| p.y)
                .collect();
            if wheels.len() >= 5 {
                quantile(wheels, 0.5).ok()
            } else {
                None
            }
        };
        let waterside = track(0., gauge / 2.);
        let landside = track(rail + gauge * 0.65, rail + gauge * 1.35);
        let measured_gauge = waterside.zip(landside).map(|(a, b)| b - a);
        let rail = waterside.unwrap_or(rail);
        let back = quantile(points.iter().map(|p| p.y).collect(), 0.995)?;
        let mast = quantile(
            points
                .iter()
                .filter(|p| p.y >= rail && p.y <= rail + gauge)
                .map(|p| p.z)
                .collect(),
            0.995,
        )?;
        // A folded boom approaches vertical. Test its crown first, otherwise
        // use the high end of the outboard tip, rejecting low ship returns.
        let water: Vec<_> = points
            .iter()
            .filter(|p| p.y < rail && p.z >= deck - 4.)
            .collect();
        let tip = if water.is_empty() {
            None
        } else {
            let far = quantile(water.iter().map(|p| p.y).collect(), 0.003)?;
            let high = quantile(water.iter().map(|p| p.z).collect(), 0.997)?;
            let z = quantile(
                water
                    .iter()
                    .filter(|p| p.y <= far + 3.)
                    .map(|p| p.z)
                    .collect(),
                0.8,
            )?;
            let crown_y = quantile(
                water
                    .iter()
                    .filter(|p| p.z >= high - 3.)
                    .map(|p| p.y)
                    .collect(),
                0.5,
            )?;
            let (y, z) = if rail - far < gauge && high > z + gauge * 0.5 && high > mast + 4. {
                (crown_y, high)
            } else {
                (far, z)
            };
            ((rail - y).hypot(z - deck) > gauge / 2.).then_some([y, z])
        };
        let mid = (hi + lo) / 2.;
        let extent = |mut v: Vec<f64>| -> Option<f64> {
            if v.len() < 5 {
                return None;
            }
            v.sort_unstable_by(f64::total_cmp);
            let last = (v.len() - 1) as f64;
            Some(v[(last * 0.95).round() as usize] - v[(last * 0.05).round() as usize])
        };
        let leg = extent(
            points
                .iter()
                .filter(|p| {
                    p.x < mid && (p.y - rail).abs() < 4. && p.z > deck * 0.25 && p.z < deck * 0.4
                })
                .map(|p| p.x)
                .collect(),
        );
        let jib_width = extent(
            points
                .iter()
                .filter(|p| p.y < rail - gauge / 2. && p.z > deck - 4.)
                .map(|p| p.x)
                .collect(),
        );
        let deck_depth = extent(
            points
                .iter()
                .filter(|p| p.y > rail + gauge && p.z > deck - 5. && p.z < deck + 5.)
                .map(|p| p.z)
                .collect(),
        );
        // Measure the depth perpendicular to the boom in its middle
        // portion. Limit the band around its own axis so hoist ropes and
        // backstays cannot turn into the top surface of a box girder.
        let boom_depth = tip.and_then(|[y, z]| {
            let axis = DVec2::new(y - rail, z - deck);
            let length = axis.length();
            let unit = axis / length;
            extent(
                points
                    .iter()
                    .filter_map(|p| {
                        let offset = DVec2::new(p.y - rail, p.z - deck);
                        let station = offset.dot(unit) / length;
                        let residual = offset.dot(unit.perp());
                        ((0.4..0.8).contains(&station) && residual.abs() < 4.).then_some(residual)
                    })
                    .collect(),
            )
        });
        let at = face.start + ((lo + hi) * 0.5) * face.along + rail * face.inland;
        cranes.push(json!({"berth":face.name,"station":(lo+hi)/2.,"at":at.extend(base).to_array(),"inland":face.inland.to_array(),"width":hi-lo,"runway":deck,"mast":mast,"back":back-rail,"rail":rail,"measured_gauge":measured_gauge,"leg":leg,"jib_width":jib_width,"deck_depth":deck_depth,"boom_depth":boom_depth,"tip":tip.map(|[t,z]|[rail-t,z-deck])}));
    }
    let width = gauge
        + quantile(
            cranes.iter().filter_map(|c| c["rail"].as_f64()).collect(),
            0.5,
        )?;
    Ok((
        cranes,
        json!({"at":face.start.extend(base).to_array(),"along":face.along.to_array(),"inland":face.inland.to_array(),"length":face.length,"width":width,"berth":face.name}),
    ))
}

/// Neighbouring terminal parcels share boundary node IDs. Cancel the
/// common directed edges before simplification, so a lease boundary
/// through one paved yard never becomes two overlapping pavement areas.
fn yards(
    map: &Extract,
    parcels: &[i64],
    project: &impl Fn(i64) -> Result<DVec2, String>,
) -> Result<Vec<landmark::pavement::Area>, String> {
    use landmark::pavement::{Area, kind, twice_area};
    let mut edges = BTreeSet::new();
    for &id in parcels {
        let mut nodes = map
            .way(id)
            .ok_or_else(|| format!("missing terminal parcel {id}"))?
            .nodes
            .clone();
        if nodes.len() < 4 || nodes.first() != nodes.last() {
            return Err(format!("open terminal parcel {id}"));
        }
        let coords = nodes
            .iter()
            .map(|&n| project(n).map(|p| p.to_array()))
            .collect::<Result<Vec<_>, _>>()?;
        if twice_area(&coords) < 0. {
            nodes.reverse();
        }
        for w in nodes.windows(2) {
            if !edges.remove(&(w[1], w[0])) && !edges.insert((w[0], w[1])) {
                return Err(format!("duplicate yard edge {w:?}"));
            }
        }
    }
    let n = edges.len();
    let mut next: BTreeMap<_, _> = edges.into_iter().collect();
    if next.len() != n {
        return Err("ambiguous boundary at a terminal corner".into());
    }
    let mut areas: Vec<Area> = Vec::new();
    let mut holes = Vec::new();
    while let Some((&start, _)) = next.first_key_value() {
        let mut at = start;
        let mut ring = Vec::new();
        loop {
            ring.push(project(at)?.to_array());
            at = next.remove(&at).ok_or("open terminal boundary")?;
            if at == start {
                break;
            }
        }
        if twice_area(&ring) > 0. {
            areas.push(Area {
                kind: kind::ASPHALT,
                outline: ring,
                holes: Vec::new(),
            });
        } else {
            holes.push(ring);
        }
    }
    for hole in holes {
        let owner = areas
            .iter_mut()
            .filter(|a| landmark::airport::inside(&a.outline, DVec2::from_array(hole[0])))
            .min_by(|a, b| twice_area(&a.outline).total_cmp(&twice_area(&b.outline)))
            .ok_or("yard hole has no enclosing parcel")?;
        owner.holes.push(hole);
    }
    Ok(areas)
}

fn main() -> Result<(), String> {
    let a = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(a.map).map_err(|e| e.to_string())?)?;
    let site: Terminal = serde_json::from_slice(&fs::read(a.berths).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let b = map.bounds;
    let plan = Plan::at(Geodetic::from_degrees(
        (b.south + b.north) / 2.,
        (b.east + b.west) / 2.,
        0.,
    ));
    let node = |id| {
        map.node(id)
            .map(|n| {
                plan.of(geodesy::to_ecef(Geodetic::from_degrees(n.lat, n.lon, 0.)))
                    .truncate()
            })
            .ok_or_else(|| format!("missing quay node {id}"))
    };
    let mut faces = Vec::new();
    for (name, a, b, side) in site.faces {
        let start = node(a)?;
        let line = node(b)? - start;
        let along = line.normalize();
        faces.push(Face {
            name,
            start,
            along,
            inland: along.perp() * f64::from(side),
            length: line.length(),
        });
    }
    let region = source::Bounds {
        south: b.south,
        north: b.north,
        west: b.west,
        east: b.east,
    };
    // Class 15 follows the crane steel in this survey. Sample ground in
    // narrow strips of the native grid before the geodetic conversion.
    let (survey, _) = lidar::selected(&a.lidar, &a.geoid18, region, &|_| true, &|c, x, y| {
        c == 15 || (c == 2 && x.rem_euclid(8.) < 0.5 && y.rem_euclid(8.) < 0.5)
    })?;
    if survey.adjustment != datum::Nad83::Adjustment2011 {
        return Err("expected NAD83(2011) crane survey".into());
    }
    laps::lap("read steel and wharf ground");
    let cloud: Vec<_> = survey
        .returns
        .iter()
        .map(|r| {
            (
                plan.of(geodesy::to_ecef(Geodetic {
                    lat: r.lat,
                    lon: r.lon,
                    height: r.height,
                })),
                r.class,
            )
        })
        .collect();
    let rows = laps::parallel::map(&faces, |_, face| {
        measure(face, &cloud, site.rail_gauge).map_err(|e| format!("{}: {e}", face.name))
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    let cranes: Vec<_> = rows.iter().flat_map(|r| r.0.iter()).collect();
    let sea = terrain_geoid::Geoid::decode(&fs::read(a.sea).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{e:?}"))?;
    let berths: Vec<_> = rows
        .iter()
        .map(|r| {
            let mut berth = r.1.clone();
            let at: DVec3 =
                glam::DVec3::from_array(serde_json::from_value(berth["at"].clone()).unwrap());
            let g = geodesy::from_ecef(plan.position(at));
            berth["above_sea"] =
                json!(g.height - sea.height(g.lat.to_degrees(), g.lon.to_degrees()));
            berth
        })
        .collect();
    // Keep terminal parcels separate: their longest edge supplies the storage grid's
    // orientation. Buildings and mapped transport corridors remain exclusion zones.
    let storage: Vec<_> = site
        .yards
        .iter()
        .filter(|&&id| id != 27234325)
        .map(|&id| {
            let way = map.way(id).ok_or("missing storage parcel")?;
            let outline = way
                .nodes
                .iter()
                .map(|&n| node(n).map(|p| p.to_array()))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(json!({"id":id,"outline":outline}))
        })
        .collect::<Result<_, String>>()?;
    let exclusions: Vec<_> = map
        .ways
        .iter()
        .filter(|w| {
            w.tags.contains_key("building")
                || w.tags.contains_key("highway")
                || w.tags.contains_key("railway")
        })
        .filter_map(|w| {
            let points = w
                .nodes
                .iter()
                .map(|&n| node(n).map(|p| p.to_array()))
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            Some(json!({"points":points,"building":w.tags.contains_key("building")}))
        })
        .collect();
    let data = json!({
        "name":site.name, "plan":plan, "rail_gauge":site.rail_gauge, "portal_clearance":site.portal_clearance,
        "cranes":cranes, "berths":berths, "storage":storage, "exclusions":exclusions, "source":site.source, "map_credit":map.attribution,
        "osm_ways":[], "osm_relations":[]
    });
    fs::write(a.out, serde_json::to_vec_pretty(&data).unwrap()).map_err(|e| e.to_string())?;
    let areas = yards(&map, &site.yards, &node)?;
    let height = quantile(
        berths
            .iter()
            .map(|b| {
                let at: [f64; 3] = serde_json::from_value(b["at"].clone()).unwrap();
                geodesy::from_ecef(plan.position(DVec3::from_array(at))).height
            })
            .collect(),
        0.5,
    )?;
    let pavement = json!({"plan":plan,"height":height,"areas":areas,"marks":[]});
    fs::write(a.pavement, serde_json::to_vec(&pavement).unwrap()).map_err(|e| e.to_string())?;
    laps::lap("fit portals and boom tips along quay faces");
    eprintln!(
        "{} crane stations on {} quay faces",
        cranes.len(),
        faces.len()
    );
    Ok(())
}
