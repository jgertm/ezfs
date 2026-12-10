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
    out: PathBuf,
    #[arg(required = true)]
    blocks: Vec<PathBuf>,
}

#[derive(Serialize)]
struct Outline {
    source: i64,
    part: bool,
    mapped_height: Option<f32>,
    rings: Vec<Vec<[f64; 2]>>,
}

#[derive(Serialize)]
struct Campus {
    name: String,
    bounds: [f64; 4],
    area_m2: f64,
    buildings: Vec<Outline>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let named = map_areas::read_named(&args.osm, |mut tags| {
        tags.any(|tag| tag == ("amenity", "hospital")).then_some(1)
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
                if campus.contains(centre[0], centre[1]) {
                    selected.push((
                        index,
                        area(&rings),
                        Outline {
                            source: f.source.code(),
                            part: f.part,
                            mapped_height: f.height,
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
    sites.retain(|s| s.area_m2 >= args.minimum_area);
    sites.sort_by(|a, b| {
        a.bounds[0]
            .total_cmp(&b.bounds[0])
            .then(a.bounds[1].total_cmp(&b.bounds[1]))
    });
    for site in &mut sites {
        site.buildings.sort_by_key(|f| f.source);
    }
    eprintln!("{} hospital campuses qualify", sites.len());
    fs::write(args.out, serde_json::to_vec(&sites)?)?;
    Ok(())
}
