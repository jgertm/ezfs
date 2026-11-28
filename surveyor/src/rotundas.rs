//! Measure circular roofs from the connected building-class returns
//! at a mapped roof seed; the seed never determines the fitted centre.
mod datum;
mod grid;
mod lidar;
use clap::Parser;
use geodesy::Geodetic;
use glam::DVec2;
use landmark::plan::Plan;
use serde_json::json;
use std::{collections::{BTreeSet, VecDeque}, fs, path::PathBuf};

#[derive(Parser)]
struct Cli {
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    out: PathBuf,
    /// A point on each roof as latitude,longitude. First roof surrounds the garden.
    #[arg(long, required = true)]
    roof: Vec<String>,
    #[arg(long)]
    name: String,
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    pond: i64,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}

fn quantile(mut v: Vec<f64>, q: f64) -> Result<f64, String> {
    if v.is_empty() {
        return Err("no returns for a measured dimension".into());
    }
    v.sort_unstable_by(f64::total_cmp);
    Ok(v[((v.len() - 1) as f64 * q).round() as usize])
}

fn main() -> Result<(), String> {
    let a = Cli::parse();
    let sites = a
        .roof
        .iter()
        .map(|s| {
            let (lat, lon) = s.split_once(',').ok_or("expected latitude,longitude")?;
            Ok(Geodetic::from_degrees(
                lat.parse().map_err(|_| "invalid latitude")?,
                lon.parse().map_err(|_| "invalid longitude")?,
                0.,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let plan = Plan::at(sites[0]);
    let seeds = sites.iter().map(|s| plan.of(geodesy::to_ecef(*s)).truncate()).collect::<Vec<_>>();
    let lo = seeds.iter().copied().fold(DVec2::splat(f64::INFINITY), DVec2::min) - DVec2::splat(510.);
    let hi = seeds.iter().copied().fold(DVec2::splat(f64::NEG_INFINITY), DVec2::max) + DVec2::splat(510.);
    let bounds = [lo.x, lo.y, hi.x, hi.y];
    let survey = lidar::within(&a.lidar, &plan, bounds, &a.geoid18)?;
    let grid = grid::Grid::new(plan, bounds, 2., &survey.returns);
    laps::lap("grid classified returns");
    let xy = |i: usize| {
        let (x, y) = grid.middle(i % grid.columns, i / grid.columns);
        DVec2::new(x, y)
    };
    let mut roofs = Vec::new();
    let mut footprints = Vec::new();
    let mut trees = Vec::new();
    for (n, seed) in seeds.iter().enumerate() {
        // The glass theater roof is unclassified in this county survey.
        // Starting at its mapped centre, follow connected roof cells up
        // to the sharp vertical step down to the surrounding hillside.
        let seed_top = grid.at(seed.x, seed.y).ok_or("roof seed outside grid")?.top as f64;
        let on_roof = |c: &grid::Cell| {
            if n == 0 {
                c.building > 0
            } else {
                c.returns > 0 && c.ground == 0 && (c.top as f64 - seed_top).abs() < 2.
            }
        };
        let start = grid
            .cells
            .iter()
            .enumerate()
            .filter(|(_, c)| on_roof(c))
            .min_by(|(i, _), (j, _)| xy(*i).distance_squared(*seed).total_cmp(&xy(*j).distance_squared(*seed)))
            .ok_or("no building returns")?
            .0;
        let mut seen = vec![false; grid.cells.len()];
        let mut queue = VecDeque::from([start]);
        seen[start] = true;
        let mut roof = Vec::new();
        while let Some(i) = queue.pop_front() {
            roof.push(i);
            for j in [i.checked_sub(grid.columns), i.checked_add(grid.columns), i.checked_sub(1), i.checked_add(1)]
                .into_iter()
                .flatten()
            {
                if j < seen.len() && !seen[j] && on_roof(&grid.cells[j]) && xy(j).distance_squared(xy(i)) < 5. {
                    seen[j] = true;
                    queue.push_back(j);
                }
            }
        }
        let centre = roof.iter().map(|i| xy(*i)).sum::<DVec2>() / roof.len() as f64;
        let mut limits = vec![(f64::INFINITY, 0f64); 72];
        for &i in &roof {
            let p = xy(i) - centre;
            let j = ((p.y.atan2(p.x).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU * 72.) as usize).min(71);
            limits[j].0 = limits[j].0.min(p.length());
            limits[j].1 = limits[j].1.max(p.length());
        }
        let outer = quantile(limits.iter().map(|p| p.1).collect(), 0.5)? + grid.cell / 2.;
        let inner = if seen[grid.index(centre.x, centre.y).unwrap()] {
            0.
        } else {
            quantile(limits.iter().map(|p| p.0).collect(), 0.5)? - grid.cell / 2.
        };
        let grounds = grid
            .cells
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                let r = xy(*i).distance(centre);
                r > outer && r < outer + 6.
            })
            .filter_map(|(_, c)| c.ground_height())
            .collect();
        let ground = quantile(grounds, 0.5)?;
        let top = quantile(roof.iter().map(|i| grid.cells[*i].roof().unwrap_or(grid.cells[*i].top as f64)).collect(), 0.5)?;
        let to_z = |p: DVec2, h: f64| plan.of(plan.on_ellipsoid(p, h)).z;
        // Median roof height in successive radial bins, each one grid cell
        // wide. The two solar fields and the raised strip between them are
        // visible in this section without assuming their widths.
        let bins = ((outer - inner) / grid.cell).ceil() as usize;
        let mut bands = vec![Vec::new(); bins];
        for &i in &roof {
            let radius = xy(i).distance(centre);
            let j = (((radius - inner) / (outer - inner) * bins as f64) as usize).min(bins - 1);
            bands[j].push(grid.cells[i].top as f64);
        }
        let profile = bands
            .into_iter()
            .enumerate()
            .filter(|(_, v)| !v.is_empty())
            .map(|(j, v)| {
                let r = inner + (j as f64 + 0.5) * (outer - inner) / bins as f64;
                Ok([r, to_z(centre, quantile(v, 0.5)?)])
            })
            .collect::<Result<Vec<_>, String>>()?;
        footprints.push((centre, inner, outer));
        roofs.push(json!({"xy":centre,"outer":outer,"inner":inner,"ground":to_z(centre,ground),"top":to_z(centre,top),"profile":profile}));
        if n == 0 {
            // Crown peaks within the court, separated by the radius of the first
            // closed contour at half their height. Omit the park structures.
            let local_ground = |i: usize| {
                let p = xy(i);
                grid.cells[i]
                    .ground_height()
                    .or_else(|| {
                        [2., 4., 8., 16.].into_iter().find_map(|r| {
                            let values: Vec<_> = [DVec2::X, -DVec2::X, DVec2::Y, -DVec2::Y]
                                .into_iter()
                                .filter_map(|d| grid.at((p + d * r).x, (p + d * r).y)?.ground_height())
                                .collect();
                            quantile(values, 0.5).ok()
                        })
                    })
                    .unwrap_or(ground)
            };
            let mut peaks = (0..seen.len())
                .filter(|&i| {
                    xy(i).distance(centre) < inner
                        && grid.cells[i].returns > 0
                        && grid.cells[i].building == 0
                        && grid.cells[i].top as f64 > local_ground(i) + 2.
                })
                .collect::<Vec<_>>();
            peaks.sort_by(|&a, &b| grid.cells[b].top.total_cmp(&grid.cells[a].top));
            let mut covered = vec![false; seen.len()];
            for i in peaks {
                if covered[i] {
                    continue;
                }
                let p = xy(i);
                let h = grid.cells[i].top as f64;
                let ground = local_ground(i);
                let mut widths = Vec::new();
                for d in [DVec2::X, -DVec2::X, DVec2::Y, -DVec2::Y] {
                    let mut w = grid.cell / 2.;
                    while w < inner
                        && grid
                            .at((p + d * w).x, (p + d * w).y)
                            .is_some_and(|c| c.building == 0 && c.top as f64 > (h + ground) / 2.)
                    {
                        w += grid.cell;
                    }
                    widths.push(w);
                }
                let radius = quantile(widths, 0.25)?.min(h - ground);
                for dy in -(radius.ceil() as i32)..=radius.ceil() as i32 {
                    for dx in -(radius.ceil() as i32)..=radius.ceil() as i32 {
                        if (dx as f64).hypot(dy as f64) <= radius
                            && let Some(j) = grid.index(p.x + dx as f64, p.y + dy as f64)
                        {
                            covered[j] = true;
                        }
                    }
                }
                trees.push(json!([p.x, p.y, to_z(p, ground), h - ground, radius]));
            }
        }
    }
    laps::lap("measure circular buildings and crowns");
    let map = landmark::osm::Extract::from_json(&fs::read_to_string(a.map).map_err(|e| e.to_string())?)?;
    // Select whole buildings by the seed on the roof. A multipolygon
    // includes its outer and inner ways. Select mapped roof parts only
    // when their vertices fall on the measured roof (outside its court).
    let mut ways = BTreeSet::new();
    let mut relations = BTreeSet::new();
    let mut outlines = std::collections::BTreeMap::new();
    for way in &map.ways {
        if way.nodes.len() < 4 || way.nodes.first() != way.nodes.last() {
            continue;
        }
        let points = map.line(way).ok_or("incomplete building outline")?.into_iter()
            .map(|(lat, lon)| plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.))).truncate().to_array())
            .collect::<Vec<_>>();
        if way.tags.contains_key("building") && seeds.iter().any(|p| landmark::airport::inside(&points, *p)) {
            ways.insert(way.id);
        }
        if way.tags.contains_key("building:part") && footprints.iter().any(|&(centre, inner, outer)| {
            points.iter().all(|&p| (inner..=outer).contains(&centre.distance(DVec2::from_array(p))))
        }) {
            ways.insert(way.id);
        }
        outlines.insert(way.id, points);
    }
    for relation in map.relations.iter().filter(|r| r.tags.contains_key("building") && r.tags.get("type").is_some_and(|t| t == "multipolygon")) {
        let contains = |role, point: DVec2| relation.members.iter().any(|m| m.kind == landmark::osm::Kind::Way && m.role == role &&
            outlines.get(&m.id).is_some_and(|line| landmark::airport::inside(line, point)));
        if seeds.iter().any(|&p| contains("outer", p) && !contains("inner", p)) {
            relations.insert(relation.id);
            ways.extend(relation.members.iter().filter(|m| m.kind == landmark::osm::Kind::Way).map(|m| m.id));
        }
    }
    let shore = map.line(map.way(a.pond).ok_or("missing mapped pond")?).ok_or("incomplete shore")?;
    let pond: Vec<_> = shore
        .iter()
        .map(|&(lat, lon)| plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.))).truncate())
        .collect();
    let data = json!({"name":a.name,"osm_ways":ways,"osm_relations":relations,"plan":plan,"attribution":"2020 Santa Clara County lidar, USGS and NOAA Digital Coast","roofs":roofs,"trees":trees,"pond":pond,"map_credit":map.attribution});
    fs::write(a.out, serde_json::to_vec(&data).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
