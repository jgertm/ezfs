//! Cuts the roads and railways of an OpenStreetMap file into tiles.
//! `road` says what a tile is and what the rules are; `road/defs.bzl`
//! runs this.

mod land;
mod network;
mod osm;
mod pavement;
mod report;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use road::{Jurisdiction, RoadTile};
use terrain::TileId;
use indexing::pages::{self, Paging};

#[derive(Parser)]
#[command(about = "Cuts the roads and railways of an OpenStreetMap file into tiles")]
struct Cli {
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
    /// Airports' pavement and the paint on it (`<name>.pavement.json`):
    /// laid in the tiles with the roads.
    #[arg(long)]
    pavement: Vec<PathBuf>,
    /// The directory the set's directories are written into.
    #[arg(long)]
    out: PathBuf,
    /// What was made, JSON: `report`.
    #[arg(long)]
    report: PathBuf,
    /// An OpenStreetMap file, .osm.pbf.
    osm: PathBuf,
}

fn tiles(level: u8, list: &[String]) -> Result<BTreeSet<TileId>, String> {
    list.iter()
        .map(|text| {
            let (x, y) = text.split_once(',').ok_or(format!("{text}: a tile is x,y"))?;
            let number = |n: &str| n.trim().parse::<u32>().map_err(|e| format!("{text}: {e}"));
            Ok(TileId { level, x: number(x)?, y: number(y)? })
        })
        .collect()
}

/// Whether two areas of a tile overlap, as their finest outlines are:
/// a corner of one in the other.
fn overlapping(tile: &RoadTile) -> bool {
    let rings = |area: &road::tile::Area| -> Vec<Vec<[f64; 2]>> {
        area.versions.first().map(|v| v.rings.iter().map(|r| r.iter().map(|p| [p[0] as f64, p[1] as f64]).collect()).collect()).unwrap_or_default()
    };
    let all: Vec<Vec<Vec<[f64; 2]>>> = tile.areas.iter().map(rings).collect();
    (0..all.len()).any(|a| (0..all.len()).any(|b| a != b && all[a].iter().flatten().any(|p| road::tile::inside(&all[b], *p))))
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
    if let Some(stray) = blocks.iter().find(|block| !roots.contains(&block.ancestor(cli.root_level))) {
        return Err(format!("block {}/{}/{} is under no root", stray.level, stray.x, stray.y));
    }
    let bridges = cli
        .bridge
        .iter()
        .map(|path| {
            let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            landmark::bridge::Bridge::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
        })
        .collect::<Result<Vec<_>, String>>()?;

    let pavements = cli
        .pavement
        .iter()
        .map(|path| {
            let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            landmark::pavement::Pavement::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
        })
        .collect::<Result<Vec<_>, String>>()?;

    let region = network::Region { root_level: cli.root_level, roots: &roots, block_level: cli.block_level, blocks: &blocks };
    laps::lap("start");
    let (mut ways, spans, mut counts, outlines) = osm::ways(&cli.osm, jurisdiction, &region)?;
    laps::lap("reading the map");
    for bridge in &bridges {
        counts.landmark_ways += network::join(&mut ways, bridge, &spans);
    }
    if let (Some(decks), Some(made)) = (&cli.spans, &cli.summaries) {
        let read = |path: &PathBuf| fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()));
        let decks = landmark::span::Spans::from_json(&read(decks)?)?;
        let made: Vec<landmark::viaduct::Summary> = serde_json::from_str(&read(made)?).map_err(|e| e.to_string())?;
        let landmarks: Vec<i64> = bridges.iter().flat_map(|b| b.sources.osm.ways.iter().copied()).collect();
        counts.bridge_ways = network::carry(&mut ways, &spans, &decks, &made, &landmarks);
        counts.decks = made.len();
    }
    laps::lap("the bridges joined");
    network::chain(&mut ways);
    laps::lap("the ways chained");
    // Which ways are lit: those of a lit class through built-up land.
    let land = land::lay(&outlines, &region, cli.leaf);
    drop(outlines);
    laps::lap("the land laid");
    let lit = laps::parallel::map(&ways, |_, way| road::lighting::lighting(way.described.class, jurisdiction).is_some() && land.lit(way));
    for (way, lit) in ways.iter_mut().zip(lit) {
        way.lit = lit;
    }
    laps::lap("the lit ways found");

    // Each level's tiles, then which exist: those with a line, and
    // every tile above one, since a tile exists only if its parent
    // does. The roots always do.
    let mut made: BTreeMap<TileId, RoadTile> = BTreeMap::new();
    // A level's tiles are cut from the ways alone: each level on a
    // thread of its own.
    let levels: Vec<u8> = (cli.root_level..=cli.leaf).collect();
    let cuts = laps::parallel::map(&levels, |_, &level| network::cut(&ways, level, &region));
    for (level, cut) in levels.iter().copied().zip(cuts) {
        for (id, lines) in cut {
            made.insert(id, RoadTile { lines, jurisdiction, ..RoadTile::empty(id) });
        }
        for paved in &pavements {
            for (id, cut) in pavement::cut(paved, level, cli.leaf, &region) {
                let tile = made.entry(id).or_insert_with(|| RoadTile::empty(id));
                tile.areas.extend(cut.areas);
                tile.marks.extend(cut.marks);
            }
        }
    }
    laps::lap("the tiles cut");
    if let Some(tile) = made.values().find(|tile| overlapping(tile)) {
        return Err(format!("areas of pavement overlap in tile {}/{}/{}: the shader takes them not to", tile.id.level, tile.id.x, tile.id.y));
    }
    for id in made.keys().copied().collect::<Vec<_>>() {
        for level in cli.root_level..id.level {
            made.entry(id.ancestor(level)).or_insert_with(|| RoadTile { jurisdiction, ..RoadTile::empty(id.ancestor(level)) });
        }
    }
    for &root in &roots {
        made.entry(root).or_insert_with(|| RoadTile { jurisdiction, ..RoadTile::empty(root) });
    }
    laps::lap("overlaps looked for, parents added");
    let light = land::glow(&land, &ways, jurisdiction, &mut made);
    drop(land);
    laps::lap("the land's light");

    let directory = |id: TileId| {
        if id.level >= cli.block_level {
            let block = id.ancestor(cli.block_level);
            format!("{}_{}_{}_{}", cli.name, block.level, block.x, block.y)
        } else {
            let root = id.ancestor(cli.root_level);
            format!("{}_top_{}_{}_{}", cli.name, root.level, root.x, root.y)
        }
    };
    // Every directory the build expects is there, with or without roads.
    for &id in roots.iter().chain(&blocks) {
        let dir = cli.out.join(directory(id));
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    laps::lap("the directories made");
    // Deflating is most of the work: on every core.
    let all: Vec<&RoadTile> = made.values().collect();
    // From a queue: the coarse tiles, which come first, are each as
    // much work as hundreds of fine ones.
    let encoded: Vec<(Vec<u8>, road::grid::Table)> = laps::parallel::map(&all, |_, tile| tile.encode_with_table());
    laps::lap("the tiles encoded");
    // Every tile's table is held to what the shader can take, here,
    // where each is worked out: none leaves a thing out of a cell's
    // list, and none is over `road::grid::MOST_BYTES`.
    let mut tables: Vec<usize> = Vec::new();
    for (tile, (_, table)) in all.iter().zip(&encoded) {
        let bytes = table.words.len() * 4;
        if table.dropped > 0 {
            return Err(format!("{:?}: its table leaves {} things out of full cells", tile.id, table.dropped));
        }
        if bytes > road::grid::MOST_BYTES {
            return Err(format!("{:?}: a table of {bytes} bytes, over {}", tile.id, road::grid::MOST_BYTES));
        }
        tables.push(bytes);
    }
    let files: Vec<Vec<u8>> = encoded.into_iter().map(|(file, _)| file).collect();
    for (tile, file) in all.iter().zip(&files) {
        write(&cli.out.join(directory(tile.id)).join(tile.id.file(road::EXTENSION)), file)?;
    }

    let paging = Paging { page_levels: &cli.page_levels, leaf_level: cli.leaf, extension: road::EXTENSION };
    let block_dirs: Vec<PathBuf> = blocks.iter().map(|&block| cli.out.join(directory(block))).collect();
    for (&block, dir) in blocks.iter().zip(&block_dirs) {
        pages::write(dir, block, cli.leaf, &paging, &HashMap::new())?;
    }
    let below = pages::blocks(&block_dirs)?;
    for &root in &roots {
        pages::write(&cli.out.join(directory(root)), root, cli.block_level - 1, &paging, &below)?;
    }

    laps::lap("the files and pages written");
    let report = report::Report::new(jurisdiction, mapfile::snapshot(&cli.osm)?, counts, &ways, &all, &files, &tables, light);
    let mut json = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    json.push('\n');
    write(&cli.report, json.as_bytes())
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
