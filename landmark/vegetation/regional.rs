use super::street;
use super::*;
use osmpbf::Element;
use std::collections::BTreeMap;

#[derive(Parser)]
struct Region {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    path: String,
    #[arg(long)]
    entry: PathBuf,
    #[arg(long, value_delimiter = ',')]
    terrain: Vec<PathBuf>,
    #[arg(long)]
    street_density: Option<PathBuf>,
    #[arg(long)]
    street_roots: Option<PathBuf>,
    /// Where no tree stands: `clear.rs`.
    #[arg(long)]
    clear: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Mapped,
    Woodland,
    Street,
}

pub type Root = (f64, f64, String, Source);

fn tree<'a>(
    lat: f64,
    lon: f64,
    tags: impl Iterator<Item = (&'a str, &'a str)>,
    out: &mut Vec<Root>,
) {
    let mut trunk = false;
    let mut species = "";
    for (k, v) in tags {
        match k {
            "natural" => trunk = v == "tree",
            "species" => species = v,
            "genus" if species.is_empty() => species = v,
            _ => (),
        }
    }
    if trunk {
        out.push((lat, lon, species.into(), Source::Mapped));
    }
}

fn scatter(area: &map_areas::Area, roots: &mut Vec<Root>) {
    // Cells address the random stream. Each can be empty or hold several
    // trees, and every candidate has its own latitude and longitude. Shared
    // addresses give overlapping polygons the same candidates at their seam.
    // Mean four per cell, matching one per 0.0006-degree cell before.
    const STEP: f64 = 0.0012;
    let [south, west, north, east] = area.bounds;
    for row in ((south.max(36.3) / STEP).floor() as i32)..=((north.min(39.) / STEP).floor() as i32)
    {
        let bottom = row as f64 * STEP;
        // Only edges crossing this strip can change point-in-polygon
        // parity. Check at the candidate's actual latitude to keep holes.
        let edges: Vec<_> = area
            .lines
            .iter()
            .flat_map(|line| line.windows(2))
            .filter(|e| e[0].0.min(e[1].0) < bottom + STEP && e[0].0.max(e[1].0) >= bottom)
            .collect();
        if edges.is_empty() {
            continue;
        }
        for col in
            ((west.max(-123.1) / STEP).floor() as i32)..=((east.min(-120.8) / STEP).floor() as i32)
        {
            let key = noise::VEGETATION.key().0;
            let count = noise::xxh32(key, &[row as u32, col as u32]) % 9;
            for i in 0..count {
                let seed = noise::xxh32(key, &[row as u32, col as u32, i]);
                let lat = bottom + ((seed >> 16) as f64 + 0.5) * (STEP / 65536.);
                let lon = (col as f64 + ((seed & 65535) as f64 + 0.5) / 65536.) * STEP;
                let inside = edges.iter().fold(false, |inside, edge| {
                    let ((a, b), (c, d)) = (edge[0], edge[1]);
                    inside ^ ((a > lat) != (c > lat) && lon < b + (lat - a) * (d - b) / (c - a))
                });
                if inside {
                    let family = match area.class {
                        1 => "Pinus",
                        2 if seed & 256 != 0 => "Pinus",
                        _ => "",
                    };
                    roots.push((lat, lon, family.into(), Source::Woodland));
                }
            }
        }
    }
}

pub fn run() -> Result<(), String> {
    let args = Region::parse_from(std::env::args().skip(1));
    laps::lap("regional trees: begin");
    let map = mapfile::Map::open(&args.map)?;
    let outlines = map_areas::outlines(&map, |tags| {
        let exclusion = args.street_density.is_some() && street::exclusion(tags.clone());
        let mut wood = false;
        let mut class = 0;
        for (k, v) in tags {
            match (k, v) {
                ("natural", "wood") | ("landuse", "forest") => wood = true,
                ("leaf_type", "needleleaved") => class = 1,
                ("leaf_type", "mixed") => class = 2,
                _ => (),
            }
        }
        [wood.then_some(class), exclusion.then_some(0)]
    })?;
    // One pass over the map's nodes, which are most of it: for the mapped
    // trees, for the nodes of the woods' and the exclusions' outlines,
    // and for those the street trees' roads and buildings are made of.
    let projection = args.street_density.as_ref().map(|_| street::Projection::new());
    let (mut roots, corners, nodes) = map.fold(
        mapfile::NODES,
        || (Vec::new(), Vec::new(), Vec::new()),
        |e, (roots, corners, nodes)| {
            let (id, lat, lon) = match e {
                Element::DenseNode(n) => {
                    tree(n.lat(), n.lon(), n.tags(), roots);
                    (n.id(), n.lat(), n.lon())
                }
                Element::Node(n) => {
                    tree(n.lat(), n.lon(), n.tags(), roots);
                    (n.id(), n.lat(), n.lon())
                }
                _ => return,
            };
            corners.extend(outlines.node(id, lat, lon));
            nodes.extend(projection.as_ref().and_then(|p| p.node(lat, lon)).map(|at| (id, at)));
        },
        |mut all, mut block| {
            all.0.append(&mut block.0);
            all.1.append(&mut block.1);
            all.2.append(&mut block.2);
            all
        },
    )?;
    laps::lap("regional trees: the map's nodes");
    let [woods, mut exclusions] = outlines.areas(corners);
    laps::lap("regional trees: woods and exclusions");
    for area in &woods {
        scatter(area, &mut roots);
    }
    laps::lap("regional trees: woodland scatter");
    let order = |a: &Root, b: &Root| {
        a.0.total_cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.cmp(&b.2))
    };
    laps::parallel::sort_by(&mut roots, order);
    roots.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    let original = roots.len();
    if let Some(density) = &args.street_density {
        exclusions.extend(woods);
        let added = street::infer(&map, density, &exclusions, nodes, &mut roots)?;
        eprintln!("Street tree density: {added} roots before terrain clipping");
        if let Some(path) = &args.street_roots {
            let mut out = csv::Writer::from_path(path).map_err(|e| e.to_string())?;
            out.write_record(["lat", "lon"])
                .map_err(|e| e.to_string())?;
            for (lat, lon, _, _) in &roots[original..] {
                out.serialize((lat, lon)).map_err(|e| e.to_string())?;
            }
            out.flush().map_err(|e| e.to_string())?;
        }
        laps::lap("regional trees: street trees done");
        laps::parallel::sort_by(&mut roots, order);
    }
    // Each latitude row has a bounded decoded terrain cache. Rows and the
    // mesh compression they feed can run concurrently, with results in row order.
    let rows: Vec<_> = roots.chunk_by(|a, b| row(a.0) == row(b.0)).collect();
    laps::lap("regional trees: order");
    let clear = args.clear.as_deref().map_or(Ok(crate::clear::Clear::none()), crate::clear::Clear::read)?;
    let built = laps::parallel::map(&rows, |_, roots| build_row(&args, &clear, roots));
    laps::lap("regional trees: rows");
    let mut entries = Vec::new();
    let mut count = 0;
    for result in built {
        let (batch, n) = result?;
        entries.extend(batch);
        count += n;
    }
    eprintln!(
        "Regional trees: {count} roots in {} streaming batches",
        entries.len()
    );
    if entries.is_empty() {
        return Err("no regional vegetation found".into());
    }
    fs::write(args.entry, serde_json::to_vec(&entries).unwrap()).map_err(|e| e.to_string())
}

/// Rows of work per degree of latitude: each row keeps one decoded
/// terrain cache, and the rows run in parallel.
const ROWS: f64 = 32.;

fn row(lat: f64) -> i32 {
    (lat * ROWS).floor() as i32
}

fn build_row(args: &Region, clear: &crate::clear::Clear, roots: &[Root]) -> Result<(Vec<serde_json::Value>, usize), String> {
    let ground = Ground::new(&args.terrain, 13)?;
    let mut cells = BTreeMap::new();
    for &(lat, lon, ref species, source) in roots {
        if (37.755..=37.805).contains(&lat) && (-122.477..=-122.466).contains(&lon) {
            continue;
        }
        if !ground.covers(lat, lon) {
            continue;
        }
        let Some((z, water)) = ground.height_and_water(lat, lon) else {
            continue;
        };
        if water > 0.5 {
            continue;
        }
        let y = tile(lat);
        let (group, h, r, base) = form(species, 0);
        let x = tile(lon);
        let (_, origin, trees) = cells.entry((y, x, group)).or_insert_with(|| {
            let plan = Plan::at(geodesy::Geodetic::from_degrees(
                (y as f64 + 0.5) / TILES,
                (x as f64 + 0.5) / TILES,
                0.,
            ));
            (plan, plan.on_ellipsoid(DVec2::ZERO, 0.), Vec::new())
        });
        let seed = noise::xxh32(
            noise::VEGETATION.key().0,
            &[
                (lat * 1e7).round() as i32 as u32,
                (lon * 1e7).round() as i32 as u32,
            ],
        );
        let height = h * (0.65 + 0.55 * f64::from(seed & 255) / 255.);
        let radius = height * r * (0.82 + 0.36 * f64::from((seed >> 16) & 255) / 255.);
        if clear.blocks(lat, lon, z, height, radius) {
            continue;
        }
        trees.push(Crown {
            root: geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, z)) - *origin,
            height,
            radius,
            base,
            seed,
            inferred: source == Source::Woodland,
            street: source == Source::Street,
        });
    }
    let mut entries = Vec::new();
    let mut count = 0;
    for ((y, x, group), (plan, origin, trees)) in cells {
        for (part, trees) in trees.chunks(4096).enumerate() {
            let key = format!("{y}_{x}_{group}_{part}");
            // A directory for each row of cells: one directory of all
            // of them is too large a listing for a remote executor (about
            // 4 MB, the gRPC message limit; tools/buildbuddy/README.md).
            fs::create_dir_all(args.out.join(y.to_string())).map_err(|e| e.to_string())?;
            let files: Vec<_> = (0..3).map(|i| format!("{y}/{key}.{i}.lmk")).collect();
            let out: Vec<_> = files.iter().map(|f| args.out.join(f)).collect();
            let paths: Vec<_> = files.iter().map(|f| format!("{}/{f}", args.path)).collect();
            count += trees.len();
            let mut entry = write_levels(
                &trees,
                plan,
                origin,
                group,
                format!("Bay Area trees {key}"),
                vec!["© OpenStreetMap contributors (ODbL)".into()],
                &out,
                &paths,
            )?;
            // Traverse until the widest crown spans one pixel. The generic
            // landmark threshold otherwise keeps a tree to 1/16 px of height.
            entry.thickness = trees.iter().map(|t| t.radius * 2.0).fold(0., f64::max) / 16.;
            let mut entry = serde_json::to_value(entry).map_err(|e| e.to_string())?;
            entry["shadow_level"] = 2.into();
            entries.push(entry);
        }
    }
    Ok((entries, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rectangle([s, w, n, e]: [f64; 4]) -> map_areas::Area {
        map_areas::Area {
            class: 0,
            bounds: [s, w, n, e],
            lines: vec![vec![(s, w), (s, e), (n, e), (n, w), (s, w)]],
        }
    }

    fn positions(areas: &[map_areas::Area]) -> Vec<(f64, f64)> {
        let mut roots = Vec::new();
        for area in areas {
            scatter(area, &mut roots);
        }
        let mut points: Vec<_> = roots.into_iter().map(|t| (t.0, t.1)).collect();
        points.sort_by(|a, b| a.partial_cmp(b).unwrap());
        points.dedup();
        points
    }

    #[test]
    fn polygon_splits_overlaps_and_holes_preserve_world_candidates() {
        let bounds = [37.8, -122.2, 37.824, -122.176];
        let whole = positions(&[rectangle(bounds)]);
        assert_eq!(whole, positions(&[rectangle(bounds)]));
        // A seam cuts through sampling cells; overlap must add no candidates.
        assert_eq!(
            whole,
            positions(&[
                rectangle([37.8, -122.2, 37.824, -122.1873]),
                rectangle([37.8, -122.1901, 37.824, -122.176]),
            ])
        );
        assert_eq!(
            whole,
            positions(&[
                rectangle([37.8, -122.2, 37.8113, -122.176]),
                rectangle([37.8113, -122.2, 37.824, -122.176]),
            ])
        );
        let hole = [37.807, -122.195, 37.817, -122.181];
        let mut stand = rectangle(bounds);
        stand.lines.extend(rectangle(hole).lines);
        let expected: Vec<_> = whole
            .into_iter()
            .filter(|&(lat, lon)| {
                !(lat > hole[0] && lat < hole[2] && lon > hole[1] && lon < hole[3])
            })
            .collect();
        assert!(!expected.is_empty());
        assert_eq!(expected, positions(&[stand]));
    }

    #[test]
    fn scatter_retains_density_and_mapped_trunks() {
        // 100 by 100 cells, four expected crowns each: same density as the
        // former one-crown grid with half this cell width.
        let points = positions(&[rectangle([37.8, -122.28, 37.92, -122.16])]);
        assert!((39000..41000).contains(&points.len()), "{}", points.len());
        let mut mapped = Vec::new();
        tree(
            37.8312345,
            -122.1834567,
            [("natural", "tree"), ("genus", "Quercus")].into_iter(),
            &mut mapped,
        );
        assert_eq!(
            mapped,
            vec![(37.8312345, -122.1834567, "Quercus".into(), Source::Mapped)]
        );
    }
}
