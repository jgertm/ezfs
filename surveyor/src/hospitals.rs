//! Select hospital campuses from the regional map and its building footprints.
use building::record::decode_footprints;
use building::shape::{Plane, area, centroid};
use clap::Parser;
use serde::Serialize;
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    osm: PathBuf,
    #[arg(long)]
    minimum_area: f64,
    #[arg(long)]
    candidates: PathBuf,
    #[arg(long)]
    extensions: PathBuf,
    #[arg(long,num_args=1..)]
    microsoft: Vec<PathBuf>,
    #[arg(long)]
    out: PathBuf,
    #[arg(required = true)]
    blocks: Vec<PathBuf>,
}

#[derive(Clone, Serialize)]
struct Outline {
    source: i64,
    part: bool,
    mapped_height: Option<f32>,
    mapped_levels: Option<f32>,
    parking: bool,
    microsoft_height: Option<f32>,
    kind: u8,
    wall_family: Option<usize>,
    wall_colour: Option<[u8; 3]>,
    roof_family: Option<usize>,
    roof_colour: Option<[u8; 3]>,
    rings: Vec<Vec<[f64; 2]>>,
}

#[derive(Clone, Serialize)]
struct Campus {
    name: String,
    bounds: [f64; 4],
    area_m2: f64,
    buildings: Vec<Outline>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let named = map_areas::read_named(&mapfile::Map::open(&args.osm)?, |tags| {
        let mut site = false;
        let mut hospital = false;
        let mut parking = false;
        for tag in tags {
            parking |= matches!(tag, ("building", "parking") | ("parking", "multi-storey"));
            site |= tag == ("amenity", "hospital");
            hospital |= matches!(tag, ("building" | "healthcare", "hospital"));
        }
        if site {
            Some(1)
        } else if parking {
            Some(3)
        } else if hospital {
            Some(2)
        } else {
            None
        }
    })?;
    let (names, areas): (Vec<_>, Vec<_>) = named.into_iter().unzip();
    let pieces = laps::parallel::map(&args.blocks, |_, path| -> Result<Vec<_>, String> {
        let block = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("missing tile name")?;
        let tile: Vec<u32> = block
            .split('_')
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| "invalid tile")?;
        let &[level, x, y] = tile.as_slice() else {
            return Err("invalid tile address".into());
        };
        let tile = terrain::TileId {
            level: level as u8,
            x,
            y,
        };
        let nearby: Vec<_> = areas
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                a.reaches(
                    tile.south(),
                    tile.west(),
                    tile.south() + tile.size(),
                    tile.west() + tile.size(),
                )
            })
            .collect();
        let (parking, nearby): (Vec<_>, Vec<_>) =
            nearby.into_iter().partition(|(_, a)| a.class == 3);
        let mut selected = Vec::new();
        if nearby.is_empty() {
            return Ok(selected);
        }
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        for f in decode_footprints(&bytes)? {
            if f.structure {
                continue;
            }
            let first = f.rings[0][0];
            // Cheap rejection before projecting the whole footprint.
            let extent =
                f.rings[0]
                    .iter()
                    .fold([first[0], first[1], first[0], first[1]], |b, p| {
                        [
                            b[0].min(p[0]),
                            b[1].min(p[1]),
                            b[2].max(p[0]),
                            b[3].max(p[1]),
                        ]
                    });
            if !nearby
                .iter()
                .any(|(_, a)| a.reaches(extent[0], extent[1], extent[2], extent[3]))
            {
                continue;
            }
            let plane = Plane::new(first);
            let rings: Vec<Vec<_>> = f
                .rings
                .iter()
                .map(|r| r.iter().map(|&p| plane.to_plane(p)).collect())
                .collect();
            let centre = plane.from_plane(centroid(&rings));
            for &(index, campus) in &nearby {
                // A concave building can have its centroid outside its own outline.
                let same_outline = campus
                    .bounds
                    .iter()
                    .zip(extent)
                    .all(|(a, b)| (a - b).abs() < 1e-7);
                if same_outline || campus.contains(centre[0], centre[1]) {
                    selected.push((
                        index,
                        area(&rings),
                        Outline {
                            parking: parking.iter().any(|(_, p)| {
                                p.contains(centre[0], centre[1])
                                    || p.bounds
                                        .iter()
                                        .zip(extent)
                                        .all(|(a, b)| (a - b).abs() < 1e-7)
                            }),
                            microsoft_height: None,
                            source: f.source.code(),
                            part: f.part,
                            mapped_height: f.height,
                            mapped_levels: f.levels,
                            kind: f.kind.code(),
                            wall_family: f.style.wall.map(|w| {
                                building::look::Family::ALL
                                    .iter()
                                    .position(|family| *family == w.0)
                                    .unwrap()
                            }),
                            wall_colour: f.style.wall_colour,
                            roof_family: f.style.roof.map(|r| {
                                building::look::RoofFamily::ALL
                                    .iter()
                                    .position(|family| *family == r.0)
                                    .unwrap()
                            }),
                            roof_colour: f.style.roof_colour,
                            rings: f.rings.clone(),
                        },
                    ));
                }
            }
        }
        Ok(selected)
    });
    let mut sites: Vec<_> = areas
        .iter()
        .zip(names)
        .map(|(a, name)| Campus {
            name,
            bounds: a.bounds,
            area_m2: 0.,
            buildings: vec![],
        })
        .collect();
    for block in pieces {
        for (index, area, outline) in block? {
            if !outline.part {
                sites[index].area_m2 += area;
            }
            sites[index].buildings.push(outline);
        }
    }
    // Group mapped pieces of one named institution within a kilometre.
    // Distinct branches of the same organisation keep their own entry.
    let mut grouped = Vec::<Campus>::new();
    for site in sites
        .iter()
        .filter(|s| !s.name.is_empty() && !s.buildings.is_empty())
    {
        let centre = |s: &Campus| {
            [
                (s.bounds[0] + s.bounds[2]) * 0.5,
                (s.bounds[1] + s.bounds[3]) * 0.5,
            ]
        };
        let previous = grouped.iter_mut().find(|g| {
            let a = centre(g);
            let b = centre(site);
            g.name.eq_ignore_ascii_case(&site.name)
                && ((a[0] - b[0]) * 111_000.)
                    .hypot((a[1] - b[1]) * 111_000. * a[0].to_radians().cos())
                    < 1_000.
        });
        if let Some(g) = previous {
            for f in &site.buildings {
                if !g.buildings.iter().any(|p| p.source == f.source) {
                    if !f.part {
                        let plane = Plane::new(f.rings[0][0]);
                        g.area_m2 += area(
                            &f.rings
                                .iter()
                                .map(|r| r.iter().map(|&p| plane.to_plane(p)).collect())
                                .collect::<Vec<_>>(),
                        );
                    }
                    g.buildings.push(f.clone());
                }
            }
            for j in 0..2 {
                g.bounds[j] = g.bounds[j].min(site.bounds[j]);
                g.bounds[j + 2] = g.bounds[j + 2].max(site.bounds[j + 2]);
            }
        } else {
            grouped.push(site.clone());
        }
    }
    grouped.retain(|s| {
        s.area_m2 >= 5_000.
            || s.buildings.iter().any(|f| {
                f.mapped_height.is_some_and(|h| h >= 24.)
                    || f.mapped_levels.is_some_and(|l| l >= 7.)
            })
    });
    grouped.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then(a.bounds[0].total_cmp(&b.bounds[0]))
    });
    fs::write(args.candidates, serde_json::to_vec(&grouped)?)?;
    // The existing tile procurement covers the original area cohort. Keep the
    // wider discovery output available for the next coverage decision.
    sites = sites
        .into_iter()
        .zip(&areas)
        .filter(|(_, a)| a.class == 1)
        .map(|(s, _)| s)
        .collect();
    sites.retain(|s| s.area_m2 >= args.minimum_area);
    sites.sort_by(|a, b| {
        a.bounds[0]
            .total_cmp(&b.bounds[0])
            .then(a.bounds[1].total_cmp(&b.bounds[1]))
    });
    let extensions: Vec<String> = serde_json::from_slice(&fs::read(args.extensions)?)?;
    for name in extensions {
        if !sites.iter().any(|s| s.name == name) {
            let mut found = grouped.iter().filter(|s| s.name == name);
            let site = found
                .next()
                .ok_or_else(|| format!("missing hospital {name}"))?;
            if found.next().is_some() {
                return Err(format!("ambiguous hospital {name}").into());
            }
            sites.push(site.clone());
        }
    }
    // Match one Microsoft outline and height to one whole mapped building.
    // Use the same centroid and factor-of-two area test as the regional survey.
    let matches = laps::parallel::map(&args.microsoft, |_, path| -> Result<Vec<_>, String> {
        let block = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("missing block")?;
        let coords = block
            .split('_')
            .map(str::parse::<u32>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "bad block")?;
        let [level, x, y] = coords[..] else {
            return Err("bad block".into());
        };
        let tile = terrain::TileId {
            level: level as u8,
            x,
            y,
        };
        let local: Vec<_> = sites
            .iter()
            .filter(|s| {
                s.bounds[0] <= tile.south() + tile.size()
                    && s.bounds[2] >= tile.south()
                    && s.bounds[1] <= tile.west() + tile.size()
                    && s.bounds[3] >= tile.west()
            })
            .collect();
        let mut hits = vec![];
        if local.is_empty() {
            return Ok(hits);
        }
        for m in decode_footprints(&fs::read(path).map_err(|e| e.to_string())?)? {
            let Some(h) = m.height.filter(|h| *h > 0.) else {
                continue;
            };
            let [lat, lon] = m.rings[0][0];
            for site in &local {
                let [s, w, n, e] = site.bounds;
                if lat < s - 0.001 || lat > n + 0.001 || lon < w - 0.001 || lon > e + 0.001 {
                    continue;
                }
                let plane = Plane::new([lat, lon]);
                let project = |rings: &Vec<Vec<[f64; 2]>>| {
                    rings
                        .iter()
                        .map(|r| r.iter().map(|&p| plane.to_plane(p)).collect())
                        .collect::<Vec<_>>()
                };
                let mr = project(&m.rings);
                let centre = plane.from_plane(centroid(&mr));
                let ma = area(&mr);
                for f in site
                    .buildings
                    .iter()
                    .filter(|f| !f.part && building::shape::contains(&f.rings, centre))
                {
                    let ratio = ma / area(&project(&f.rings));
                    if (0.5..=2.).contains(&ratio) {
                        hits.push((f.source, ma, h));
                    }
                }
            }
        }
        Ok(hits)
    });
    let mut heights = std::collections::BTreeMap::<i64, (f64, f32)>::new();
    for block in matches {
        for (id, a, h) in block? {
            let v = heights.entry(id).or_insert((0., 0.));
            if a > v.0 {
                *v = (a, h);
            }
        }
    }
    for site in &mut sites {
        for f in &mut site.buildings {
            f.microsoft_height = heights.get(&f.source).map(|h| h.1);
        }
        site.buildings.sort_by_key(|f| f.source);
    }
    eprintln!("{} hospital campuses qualify", sites.len());
    fs::write(args.out, serde_json::to_vec(&sites)?)?;
    Ok(())
}
