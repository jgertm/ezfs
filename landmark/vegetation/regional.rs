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
}

fn tree<'a>(
    lat: f64,
    lon: f64,
    tags: impl Iterator<Item = (&'a str, &'a str)>,
    out: &mut Vec<(f64, f64, String, bool)>,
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
        out.push((lat, lon, species.into(), false));
    }
}

pub fn run() -> Result<(), String> {
    let args = Region::parse_from(std::env::args().skip(1));
    let mut ground = Ground::new(&args.terrain, 13)?;
    let mut roots = mapfile::gather(&args.map, |e, out| match e {
        Element::DenseNode(n) => tree(n.lat(), n.lon(), n.tags(), out),
        Element::Node(n) => tree(n.lat(), n.lon(), n.tags(), out),
        _ => (),
    })?;
    let woods = map_areas::read(&args.map, |tags| {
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
        wood.then_some(class)
    })?;
    // Cells address the random stream. Each can be empty or hold several
    // trees, and every candidate has its own latitude and longitude. Shared
    // addresses give overlapping polygons the same candidates at their seam.
    const STEP: f64 = 0.0012;
    for area in woods {
        let [south, west, north, east] = area.bounds;
        for row in
            ((south.max(36.3) / STEP).floor() as i32)..=((north.min(39.) / STEP).floor() as i32)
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
            for col in ((west.max(-123.1) / STEP).floor() as i32)
                ..=((east.min(-120.8) / STEP).floor() as i32)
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
                        roots.push((lat, lon, family.into(), true));
                    }
                }
            }
        }
    }
    roots.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.cmp(&b.2))
    });
    roots.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    let mut cells = BTreeMap::new();
    let mut ground_row = None;
    for (lat, lon, species, inferred) in roots {
        if (37.755..=37.805).contains(&lat) && (-122.477..=-122.466).contains(&lon) {
            continue;
        }
        if !ground.covers(lat, lon) {
            continue;
        }
        // Roots are sorted south to north. Release decoded terrain behind the
        // sweep rather than retaining every high-resolution tile in the region.
        let y = (lat * 32.).floor() as i32;
        if ground_row != Some(y) {
            ground = Ground::new(&args.terrain, 13)?;
            ground_row = Some(y);
        }
        let Some(z) = ground.height(lat, lon) else {
            continue;
        };
        if ground.water(lat, lon).unwrap_or(1.) > 0.5 {
            continue;
        }
        let (group, h, r, base) = form(&species, 0);
        let x = (lon * 32.).floor() as i32;
        let (_, origin, trees) = cells.entry((y, x, group)).or_insert_with(|| {
            let plan = Plan::at(geodesy::Geodetic::from_degrees(
                (y as f64 + 0.5) / 32.,
                (x as f64 + 0.5) / 32.,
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
        trees.push(Crown {
            root: geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, z)) - *origin,
            height,
            radius: height * r * (0.82 + 0.36 * f64::from((seed >> 16) & 255) / 255.),
            base,
            seed,
            inferred,
        });
    }
    let mut entries = Vec::new();
    let mut count = 0;
    for ((y, x, group), (plan, origin, trees)) in cells {
        for (part, trees) in trees.chunks(4096).enumerate() {
            let key = format!("{y}_{x}_{group}_{part}");
            let files: Vec<_> = (0..3).map(|i| format!("{key}.{i}.lmk")).collect();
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
    eprintln!(
        "Regional trees: {count} roots in {} streaming batches",
        entries.len()
    );
    if entries.is_empty() {
        return Err("no regional vegetation found".into());
    }
    fs::write(args.entry, serde_json::to_vec(&entries).unwrap()).map_err(|e| e.to_string())
}
