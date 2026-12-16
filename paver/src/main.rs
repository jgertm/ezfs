//! Cuts the roads and railways of an OpenStreetMap file into tiles.
//! `road` says what a tile is and what the rules are; `road/defs.bzl`
//! runs this.

mod flow;
mod land;
mod network;
mod osm;
mod report;
mod routes;
mod work;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use indexing::pages::{self, Paging};
use road::{Jurisdiction, RoadTile};
use terrain::TileId;

#[derive(Clone, Copy, clap::ValueEnum)]
enum Phase {
    Map,
    Land,
    Network,
    Cut,
    Light,
    Encode,
    Pages,
    Report,
}

#[derive(Parser)]
#[command(about = "Cuts the roads and railways of an OpenStreetMap file into tiles")]
struct Cli {
    #[arg(long, value_enum)]
    phase: Phase,
    #[arg(long)]
    package: String,
    #[arg(long)]
    work: PathBuf,
    #[arg(long, default_value = "10")]
    partition_level: u8,
    #[arg(long,value_parser=parse_block)]
    block: Option<TileId>,
    /// The set's name: its directories are `<name>_<block level>_<x>_<y>`
    /// and `<name>_top_<root level>_<x>_<y>`.
    #[arg(long)]
    name: String,
    /// Whose standards the roads of the file were built to: US, US-CA.
    #[arg(long)]
    jurisdiction: String,
    /// The quadtree level of the set's root tiles.
    #[arg(long)]
    root_level: u8,
    /// The root tiles: x,y of each, separated by semicolons.
    #[arg(long, value_delimiter = ';', required = true)]
    roots: Vec<String>,
    /// The level below which tiles are cut only under `--blocks`.
    #[arg(long)]
    block_level: u8,
    /// The tiles at the block level to cut down to the leaf level.
    #[arg(long, value_delimiter = ';', required = true)]
    blocks: Vec<String>,
    /// The finest level.
    #[arg(long)]
    leaf: u8,
    /// Quadtree levels the set's index pages are rooted at.
    #[arg(long, required = true, value_delimiter = ',')]
    page_levels: Vec<u8>,
    /// Measured bridges that are landmarks of their own
    /// (`<name>.bridge.json`): their roads are theirs.
    #[arg(long)]
    bridge: Vec<PathBuf>,
    /// Every bridge of the map, as `surveyor spans` found them, and what
    /// `modeller spans` made of them: the decks the roads stop at.
    #[arg(long)]
    spans: Option<PathBuf>,
    #[arg(long, requires = "spans")]
    summaries: Option<PathBuf>,
    /// The directory the set's directories are written into.
    #[arg(long)]
    out: PathBuf,
    /// What was made, JSON: `report`.
    #[arg(long)]
    report: PathBuf,
    /// An OpenStreetMap file, .osm.pbf.
    osm: PathBuf,
}

fn parse_block(value: &str) -> Result<TileId, String> {
    let coords = value
        .split(',')
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    match coords.as_slice() {
        [l, x, y] => Ok(TileId {
            level: u8::try_from(*l).map_err(|e| e.to_string())?,
            x: *x,
            y: *y,
        }),
        _ => Err("expected level,x,y".into()),
    }
}
fn tiles(level: u8, list: &[String]) -> Result<BTreeSet<TileId>, String> {
    list.iter()
        .map(|text| {
            let (x, y) = text
                .split_once(',')
                .ok_or(format!("{text}: a tile is x,y"))?;
            let number = |n: &str| n.trim().parse::<u32>().map_err(|e| format!("{text}: {e}"));
            Ok(TileId {
                level,
                x: number(x)?,
                y: number(y)?,
            })
        })
        .collect()
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(path, bytes))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn run(cli: Cli) -> Result<(), String> {
    let jurisdiction = Jurisdiction::named(&cli.jurisdiction)?;
    let roots = tiles(cli.root_level, &cli.roots)?;
    let blocks = tiles(cli.block_level, &cli.blocks)?;
    if cli.root_level >= cli.block_level || cli.block_level > cli.leaf {
        return Err("levels go root, block, leaf, the root above the block".into());
    }
    if let Some(stray) = blocks
        .iter()
        .find(|block| !roots.contains(&block.ancestor(cli.root_level)))
    {
        return Err(format!(
            "block {}/{}/{} is under no root",
            stray.level, stray.x, stray.y
        ));
    }
    let region = network::Region {
        root_level: cli.root_level,
        roots: &roots,
        block_level: cli.block_level,
        blocks: &blocks,
    };
    let work = cli.work.as_path();
    let path = |name: &str| work.join(name);
    let groups: BTreeSet<_> = roots
        .iter()
        .copied()
        .chain(blocks.iter().copied())
        .chain(
            blocks
                .iter()
                .flat_map(|block| block.descendants(cli.partition_level)),
        )
        .collect();
    let group = |id: TileId| {
        id.ancestor(if id.level >= cli.partition_level {
            cli.partition_level
        } else if id.level >= cli.block_level {
            cli.block_level
        } else {
            cli.root_level
        })
    };
    let key = |id: TileId| format!("{}_{}_{}", id.level, id.x, id.y);
    let directory = |id: TileId| {
        let b = id.ancestor(if id.level >= cli.block_level {
            cli.block_level
        } else {
            cli.root_level
        });
        format!(
            "{}_{}{}",
            cli.name,
            if b.level == cli.root_level {
                "top_"
            } else {
                ""
            },
            key(b)
        )
    };
    match cli.phase {
        Phase::Map => {
            let (ways, spans, counts, outlines, tunnels) = osm::ways(&cli.osm, jurisdiction, &region)?;
            store(
                &path("ways"),
                &(ways, spans, counts, mapfile::snapshot(&cli.osm)?),
            )?;
            store(&path("tunnels"), &tunnels)?;
            store(&path("outlines"), &outlines)
        }
        Phase::Land => {
            let outlines: Vec<osm::Outline> = load(&path("outlines"))?;
            let mut land = land::lay(&outlines, &region, cli.leaf);
            drop(outlines);
            let (ways, bridges, _, _): (Vec<osm::Way>, Vec<osm::Way>, osm::Counts, i64) =
                load(&path("ways"))?;
            let classify = |list: &[osm::Way]| {
                laps::parallel::map(list, |_, way| {
                    road::lighting::lighting(way.described.class, jurisdiction).is_some()
                        && land.lit(way)
                })
            };
            let mut flags = classify(&ways);
            flags.extend(classify(&bridges));
            // Whether the ways with traffic are urban: their volume
            // (`routes`).
            let built = |list: &[osm::Way]| {
                laps::parallel::map(list, |_, way| road::traffic::carries(way.described.class) && land.urban(way))
            };
            let mut urban = built(&ways);
            urban.extend(built(&bridges));
            store(&path("urban"), &urban)?;
            let rates = land.illuminate(&ways, &bridges, &flags, jurisdiction);
            store(&path("lit"), &flags)?;
            for g in groups.iter().filter(|g| g.level == cli.partition_level) {
                let values = g
                    .descendants(cli.leaf)
                    .map(|id| rates.get(&id).copied().unwrap_or(0.))
                    .collect::<Vec<_>>();
                let record =
                    serde_json::json!({"level":cli.leaf,"block":[g.level,g.x,g.y],"rates":values});
                write(
                    &path(&format!("{}.calibration.json", key(*g))),
                    &serde_json::to_vec(&record).map_err(|e| e.to_string())?,
                )?;
            }
            store(&path("land"), &land)
        }
        Phase::Network => {
            let (ways, spans, mut counts, snapshot): (
                Vec<osm::Way>,
                Vec<osm::Way>,
                osm::Counts,
                i64,
            ) = load(&path("ways"))?;
            let flags: Vec<bool> = load(&path("lit"))?;
            let (mut ways, mut spans) = (ways, spans);
            if flags.len() != ways.len() + spans.len() {
                return Err("road light flags do not match the mapped ways".into());
            }
            for (way, lit) in ways.iter_mut().chain(&mut spans).zip(flags) {
                way.lit = lit;
            }
            let urban: Vec<bool> = load(&path("urban"))?;
            for (way, urban) in ways.iter_mut().chain(&mut spans).zip(urban) {
                way.tags.urban = urban;
            }
            // Routes over the whole network, its bridges and tunnels
            // included, before the bridges are taken off the ground.
            let mut tunnels: Vec<osm::Way> = load(&path("tunnels"))?;
            // A tunnel is in built-up land where a way on the ground at
            // either of its ends is: its volume is then the same.
            let urban_at: HashSet<i64> = ways
                .iter()
                .chain(&spans)
                .filter(|way| way.tags.urban)
                .flat_map(|way| [way.nodes.first(), way.nodes.last()].into_iter().flatten().copied())
                .collect();
            for tunnel in &mut tunnels {
                tunnel.tags.urban = [tunnel.nodes.first(), tunnel.nodes.last()].into_iter().flatten().any(|node| urban_at.contains(node));
            }
            let mapped: Vec<osm::Way> = ways
                .iter()
                .chain(&spans)
                .chain(&tunnels)
                .filter(|way| road::traffic::carries(way.described.class))
                .cloned()
                .collect();
            let mapped: Vec<&osm::Way> = mapped.iter().collect();
            let routes = routes::build(&mapped, jurisdiction);
            laps::lap("the routes made");
            // How many of all the mapped ways, of any class, have each
            // node: where a way of the network begins at no other.
            let mut ways_at: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
            for way in ways.iter().chain(&spans).chain(&tunnels) {
                let nodes: BTreeSet<i64> = way.nodes.iter().copied().collect();
                for node in nodes {
                    *ways_at.entry(node).or_default() += 1;
                }
            }
            let (shares, flow) = flow::share(&mapped, &ways_at);
            laps::lap("the flow shared");
            let bridges = cli
                .bridge
                .iter()
                .map(|path| {
                    let text =
                        fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
                    landmark::bridge::Bridge::from_json(&text)
                        .map_err(|e| format!("{}: {e}", path.display()))
                })
                .collect::<Result<Vec<_>, String>>()?;

            for bridge in &bridges {
                counts.landmark_ways += network::join(&mut ways, bridge, &spans);
            }
            if let (Some(decks), Some(made)) = (&cli.spans, &cli.summaries) {
                let read = |path: &PathBuf| {
                    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
                };
                let decks = landmark::span::Spans::from_json(&read(decks)?)?;
                let made: Vec<landmark::viaduct::Summary> =
                    serde_json::from_str(&read(made)?).map_err(|e| e.to_string())?;
                let landmarks: Vec<i64> = bridges
                    .iter()
                    .flat_map(|b| b.sources.osm.ways.iter().copied())
                    .collect();
                counts.bridge_ways = network::carry(&mut ways, &spans, &decks, &made, &landmarks);
                counts.decks = made.len();
            }
            laps::lap("the bridges joined");
            network::chain(&mut ways);
            laps::lap("the ways chained");
            routes::assign(&mut ways, &routes, &mapped, &shares);
            laps::lap("the routes assigned");
            for way in &mut ways {
                way.nodes.clear();
            }
            store(
                &path("network"),
                &ways.iter().filter(|w| w.lit).collect::<Vec<_>>(),
            )?;
            let rep = report::Report::network(jurisdiction, snapshot, counts, &ways, flow);
            write(
                &path("network.json"),
                &serde_json::to_vec(&rep).map_err(|e| e.to_string())?,
            )?;
            // Retain the entire way in each intersected block so initial stripe
            // phase, simplification and the frame at the way's start stay the same.
            let mut portions: BTreeMap<TileId, Vec<&osm::Way>> = BTreeMap::new();
            for way in &ways {
                let (mut lo, mut hi) = ([90f64, 180.], [-90f64, -180.]);
                for &(lat, lon) in &way.points {
                    lo = [lo[0].min(lat), lo[1].min(lon)];
                    hi = [hi[0].max(lat), hi[1].max(lon)];
                }
                for (level, last) in [
                    (cli.root_level, cli.block_level - 1),
                    (cli.block_level, cli.partition_level - 1),
                    (cli.partition_level, cli.leaf),
                ] {
                    if way.described.min_level > last {
                        continue;
                    }
                    // Extend the bounds by the shader's
                    // sampling reach and one lattice step at the coarsest level.
                    let scale = road::tile::metres_per_degree(way.points[0].0);
                    let reach = way.described.width / 2.
                        + (road::grid::REACH as f64 + 0.5) * road::tile::spacing(level);
                    let dy = reach / scale[1] + road::tile::step(level);
                    let dx = 1.05 * reach / scale[0] + road::tile::step(level);
                    let a = TileId::containing(level, lo[0] - dy, lo[1] - dx);
                    let b = TileId::containing(level, hi[0] + dy, hi[1] + dx);
                    for y in a.y..=b.y {
                        for x in a.x..=b.x {
                            let id = TileId { level, x, y };
                            if groups.contains(&id) {
                                portions.entry(id).or_default().push(way);
                            }
                        }
                    }
                }
            }
            let all: Vec<_> = groups.iter().copied().collect();
            laps::parallel::map(&all, |_, id| {
                store(
                    &path(&format!("{}.ways", key(*id))),
                    &portions.get(id).map(Vec::as_slice).unwrap_or_default(),
                )
            })
            .into_iter()
            .collect()
        }
        Phase::Cut => {
            let id = cli.block.ok_or("missing block")?;
            let ways: Vec<osm::Way> = load(&path(&format!("{}.ways", key(id))))?;
            let last = if id.level == cli.root_level {
                cli.block_level - 1
            } else if id.level == cli.block_level {
                cli.partition_level - 1
            } else {
                cli.leaf
            };
            let levels: Vec<_> = (id.level..=last).collect();
            let cuts = laps::parallel::map(&levels, |_, &l| {
                network::cut_in(&ways, l, &region, Some(id))
            });
            let lines: BTreeMap<_, _> = cuts
                .into_iter()
                .flatten()
                .map(|(id, lines)| (work::address(id), lines))
                .collect();
            store(
                &path(&format!("{}.ids", key(id))),
                &lines.keys().collect::<Vec<_>>(),
            )?;
            store(&path(&format!("{}.lines", key(id))), &lines)
        }
        Phase::Light => {
            let land = load(&path("land"))?;
            let ways: Vec<osm::Way> = load(&path("network"))?;
            let mut made = BTreeMap::new();
            for &block in &groups {
                for addr in load::<Vec<work::Address>>(&path(&format!("{}.ids", key(block))))? {
                    let id = work::tile(addr);
                    for level in cli.root_level..=id.level {
                        let parent = id.ancestor(level);
                        made.entry(parent)
                            .or_insert_with(|| RoadTile::empty(parent));
                    }
                }
            }
            for &id in &roots {
                made.entry(id).or_insert_with(|| RoadTile::empty(id));
            }
            let light = land::glow(&land, &ways, jurisdiction, &mut made);
            let mut parts: BTreeMap<_, Vec<_>> = BTreeMap::new();
            for (id, tile) in made {
                parts
                    .entry(group(id))
                    .or_default()
                    .push((work::address(id), tile.glow));
            }
            for id in groups {
                store(
                    &path(&format!("{}.light", key(id))),
                    &parts.remove(&id).unwrap_or_default(),
                )?;
            }
            write(
                &path("light.json"),
                &serde_json::to_vec(&light).map_err(|e| e.to_string())?,
            )
        }
        Phase::Encode => {
            let id = cli.block.ok_or("missing block")?;
            let lines: BTreeMap<work::Address, Vec<road::Line>> =
                load(&path(&format!("{}.lines", key(id))))?;
            let light: Vec<(work::Address, Option<Vec<[u8; 4]>>)> =
                load(&path(&format!("{}.light", key(id))))?;
            let results = laps::parallel::map(&light, |_, (addr, glow)| {
                let id = work::tile(*addr);
                let tile = RoadTile {
                    id,
                    jurisdiction,
                    lines: lines.get(addr).cloned().unwrap_or_default(),
                    glow: glow.clone(),
                };
                let (file, table) = tile.encode_with_table();
                let bytes = table.words.len() * 4;
                if table.dropped > 0 || bytes > road::grid::MOST_BYTES {
                    return Err(format!(
                        "{id:?}: {bytes} bytes, {} items dropped",
                        table.dropped
                    ));
                }
                let size = file.len();
                Ok((
                    id.level,
                    tile.lines.len(),
                    tile.lines.iter().map(|l| l.points.len()).sum::<usize>(),
                    size,
                    bytes,
                    id,
                    file,
                ))
            })
            .into_iter()
            .collect::<Result<Vec<_>, String>>()?;
            let mut archive = archive(&path(&format!("{}.tar", key(id))))?;
            let mut sizes = Vec::new();
            for (level, lines, points, size, bytes, tile, contents) in results {
                append(
                    &mut archive,
                    &format!(
                        "{}/{}/{}",
                        cli.package,
                        directory(tile),
                        tile.file(road::EXTENSION)
                    ),
                    &contents,
                )?;
                sizes.push((level, lines, points, size, bytes));
            }
            archive.finish().map_err(|e| e.to_string())?;
            store(&path(&format!("{}.sizes", key(id))), &sizes)
        }
        Phase::Pages => {
            let top = cli.block.ok_or("missing block")?;
            let dir = cli.out.join(directory(top));
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let mut parts = vec![top];
            if top.level == cli.block_level {
                parts.extend(top.descendants(cli.partition_level));
            }
            for part in parts {
                let file = fs::File::open(path(&format!("{}.tar", key(part))))
                    .map_err(|e| e.to_string())?;
                let mut archive = tar::Archive::new(file);
                let prefix = Path::new(&cli.package).join(directory(part));
                for entry in archive.entries().map_err(|e| e.to_string())? {
                    let mut entry = entry.map_err(|e| e.to_string())?;
                    let name = entry.path().map_err(|e| e.to_string())?.into_owned();
                    let rel = name.strip_prefix(&prefix).map_err(|e| e.to_string())?;
                    let output = dir.join(rel);
                    fs::create_dir_all(output.parent().unwrap()).map_err(|e| e.to_string())?;
                    entry.unpack(output).map_err(|e| e.to_string())?;
                }
            }
            let paging = Paging {
                page_levels: &cli.page_levels,
                leaf_level: cli.leaf,
                extension: road::EXTENSION,
            };
            let children: Vec<_> = blocks
                .iter()
                .filter(|b| b.ancestor(cli.root_level) == top)
                .map(|b| cli.out.join(directory(*b)))
                .collect();
            pages::write(
                &dir,
                top,
                if top.level == cli.root_level {
                    cli.block_level - 1
                } else {
                    cli.leaf
                },
                &paging,
                &pages::blocks(&children)?,
            )?;
            let mut archive = archive(&path(&format!("{}.pages.tar", key(top))))?;
            let file = dir.join(top.page_path());
            if file.exists() {
                append(
                    &mut archive,
                    &format!("{}/{}/{}", cli.package, directory(top), top.page_path()),
                    &fs::read(file).map_err(|e| e.to_string())?,
                )?;
            }
            archive.finish().map_err(|e| e.to_string())
        }
        Phase::Report => {
            let mut r: serde_json::Value =
                serde_json::from_slice(&fs::read(path("network.json")).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            r["light"] =
                serde_json::from_slice(&fs::read(path("light.json")).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            let mut levels = BTreeMap::<u8, report::LevelCount>::new();
            let mut sizes = BTreeMap::<u8, Vec<u64>>::new();
            for id in groups {
                for (level, lines, points, size, table) in
                    load::<Vec<(u8, usize, usize, usize, usize)>>(&path(&format!(
                        "{}.sizes",
                        key(id)
                    )))?
                {
                    let c = levels.entry(level).or_default();
                    c.tiles += 1;
                    c.empty += u64::from(lines == 0);
                    c.lines += lines as u64;
                    c.points += points as u64;
                    c.bytes += size as u64;
                    c.largest_table = c.largest_table.max(table as u64);
                    sizes.entry(level).or_default().push(size as u64);
                }
            }
            for (level, mut v) in sizes {
                v.sort_unstable();
                let c = levels.get_mut(&level).unwrap();
                c.largest = *v.last().unwrap();
                c.median = v[v.len() / 2];
                c.ninety_fifth = v[v.len() * 95 / 100];
            }
            r["levels"] = serde_json::to_value(levels).map_err(|e| e.to_string())?;
            write(
                &cli.report,
                &serde_json::to_vec_pretty(&r).map_err(|e| e.to_string())?,
            )
        }
    }
}
fn store<T: serde::Serialize>(p: &Path, value: &T) -> Result<(), String> {
    write(p, &postcard::to_allocvec(value).map_err(|e| e.to_string())?)
}
fn load<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T, String> {
    postcard::from_bytes(&fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?)
        .map_err(|e| format!("{}: {e}", p.display()))
}
fn archive(path: &Path) -> Result<tar::Builder<std::io::BufWriter<fs::File>>, String> {
    fs::File::create(path)
        .map(|f| tar::Builder::new(std::io::BufWriter::new(f)))
        .map_err(|e| format!("{}: {e}", path.display()))
}
fn append<W: std::io::Write>(
    archive: &mut tar::Builder<W>,
    path: &str,
    contents: &[u8],
) -> Result<(), String> {
    let mut header = tar::Header::new_gnu();
    header.set_size(contents.len() as u64);
    header.set_mode(0o644);
    header.set_mtime(0);
    archive
        .append_data(&mut header, path, contents)
        .map_err(|e| e.to_string())
}
fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("paver: {message}");
            ExitCode::FAILURE
        }
    }
}
