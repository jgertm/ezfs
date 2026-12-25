// One source for several tools (`BUILD.bazel`): each is built with the
// `tool_*` setting of the commands it has, and holds nothing of the
// other's, so that a change to how a landmark is modelled does not have
// every bridge of the region made again. What a tool leaves out is not
// dead code.
#![cfg_attr(not(all(tool_girders, tool_airports, tool_index, tool_spans, tool_buildings)), allow(dead_code, unused_imports))]

//! Makes landmarks' shapes from their descriptions. See
//! `landmark/defs.bzl` for the rules that run it, and `landmark::girder`,
//! `landmark::mesh` and `landmark::index` for what it writes.

#[cfg(tool_buildings)]
mod buildings;
#[cfg(tool_spans)]
mod spans;

use std::fs;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
#[cfg(tool_airports)]
use landmark::aerodrome;
#[cfg(tool_airports)]
use landmark::airport::Airport;
#[cfg(tool_girders)]
use landmark::bridge::Bridge;
#[cfg(tool_girders)]
use landmark::girder;
#[cfg(tool_buildings)]
use landmark_format::index;
#[cfg(not(tool_buildings))]
use landmark::index;
use index::{Entry, Index, Level, Lights};
use serde::Serialize;

#[derive(Parser)]
#[command(about = "Makes landmarks' shapes from their descriptions")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[cfg(tool_girders)]
    /// A girder bridge: its plan, its shape at each tolerance, and its
    /// entry for the list of landmarks.
    GirderBridge {
        /// The bridge as measured, from `surveyor bridge`.
        #[arg(long)]
        bridge: PathBuf,
        /// Where to write the plan: the description with what it leaves
        /// open filled by rules.
        #[arg(long)]
        plan: PathBuf,
        /// Where to write the entry.
        #[arg(long)]
        entry: PathBuf,
        /// How far each level may be from the finest, m, finest first.
        #[arg(long, value_delimiter = ',', required = true)]
        tolerances: Vec<f64>,
        /// Where to write each level's mesh, in the tolerances' order.
        #[arg(long, value_delimiter = ',', required = true)]
        out: Vec<PathBuf>,
        /// Where each mesh will be served, from the site's root.
        #[arg(long, value_delimiter = ',', required = true)]
        path: Vec<String>,
        /// The block directories of the terrain set the page draws
        /// around the bridge, and its finest level: the deck's ends are
        /// eased to the road drawn on it.
        #[arg(long, value_delimiter = ',')]
        terrain: Vec<PathBuf>,
        #[arg(long, requires = "terrain")]
        leaf_level: Option<u8>,
        /// Where to write its lights, and where they will be served.
        #[arg(long)]
        lights: PathBuf,
        #[arg(long)]
        lights_path: String,
    },
    #[cfg(tool_airports)]
    /// An airport: its plan, its pavement and the paint on it, the
    /// shape of what stands on it at each tolerance, where flights
    /// start, and its entry for the list of landmarks.
    Airport {
        /// The airport as measured, from `surveyor airport`.
        #[arg(long)]
        airport: PathBuf,
        #[arg(long)]
        plan: PathBuf,
        #[arg(long)]
        entry: PathBuf,
        /// Where to write the pavement and its paint, for the paver.
        #[arg(long)]
        pavement: PathBuf,
        /// Where to write its lights, and where they will be served.
        #[arg(long)]
        lights: PathBuf,
        #[arg(long)]
        lights_path: String,
        /// Where to write the runways flights start from.
        #[arg(long)]
        runways: PathBuf,
        #[arg(long, value_delimiter = ',', required = true)]
        tolerances: Vec<f64>,
        #[arg(long, value_delimiter = ',', required = true)]
        out: Vec<PathBuf>,
        #[arg(long, value_delimiter = ',', required = true)]
        path: Vec<String>,
        /// The block directories of the terrain set the page draws the
        /// airport on, and its finest level: the pavement is laid on its
        /// ground (`landmark_paving`).
        #[arg(long, value_delimiter = ',')]
        terrain: Vec<PathBuf>,
        #[arg(long, requires = "terrain")]
        leaf_level: Option<u8>,
        /// Where to write each level's pavement, in the tolerances'
        /// order, and where each will be served.
        #[arg(long, value_delimiter = ',', requires = "terrain")]
        pavement_out: Vec<PathBuf>,
        #[arg(long, value_delimiter = ',', requires = "terrain")]
        pavement_path: Vec<String>,
    },
    #[cfg(tool_buildings)]
    /// A block's buildings filed into the tree the page draws them from.
    Buildings {
        /// The block, `level,x,y`.
        #[arg(long)]
        block: String,
        /// The quarter of it whose tiles to make, `level,x,y`, of the
        /// level below the block's: a block's tiles are made a quarter
        /// at a time, its own tile from theirs (`buildings-top`).
        #[arg(long)]
        quarter: String,
        /// Where to write the blocks of buildings and of far casters the
        /// quarter's tile holds (`buildings::Items`), JSON, for the
        /// block's tile to be made from.
        #[arg(long)]
        items: PathBuf,
        /// Its buildings, from `surveyor building-heights`.
        #[arg(long)]
        buildings: PathBuf,
        /// The block's tar, to write its tiles into, each at
        /// `<prefix>/<level>/<x>/<y>.bld`.
        #[arg(long)]
        out: PathBuf,
        /// Where the block's tiles are on the site: the tree's
        /// directory and the block's (`building::tile::path`).
        #[arg(long)]
        prefix: String,
        /// Where to write the nodes of its root level's tiles, JSON.
        #[arg(long)]
        nodes: PathBuf,
        #[arg(long)]
        report: PathBuf,
        /// The paver's per-cell emitter rates for this block, for window light.
        #[arg(long)]
        road_light: PathBuf,
    },
    #[cfg(tool_buildings)]
    /// A block's own tile, from its quarters' (`buildings`).
    BuildingsTop {
        /// The block, `level,x,y`.
        #[arg(long)]
        block: String,
        /// Its buildings, from `surveyor building-heights`.
        #[arg(long)]
        buildings: PathBuf,
        /// Each quarter's `--items`, `--nodes` and `--report`.
        #[arg(long)]
        items: Vec<PathBuf>,
        #[arg(long)]
        quarter_nodes: Vec<PathBuf>,
        #[arg(long)]
        quarter_report: Vec<PathBuf>,
        /// The block's tile's tar, and its path's prefix, as `buildings`.
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        prefix: String,
        /// The nodes of the block's tile, and the block's report.
        #[arg(long)]
        nodes: PathBuf,
        #[arg(long)]
        report: PathBuf,
        #[arg(long)]
        road_light: PathBuf,
    },
    #[cfg(tool_buildings)]
    /// The root of the buildings' tree, `buildings.json`, from the blocks'.
    BuildingsRoot {
        /// Each block's nodes (`buildings`).
        #[arg(long)]
        nodes: Vec<PathBuf>,
        /// Each block's report (`buildings::Report`), for its window scale.
        #[arg(long)]
        reports: Vec<PathBuf>,
        /// Where the blocks' directories are served, from the site's root.
        #[arg(long)]
        dir: String,
        #[arg(long)]
        block_level: u8,
        #[arg(long)]
        out: PathBuf,
    },
    #[cfg(tool_airports)]
    /// Lays one level of a pavement on the ground the page draws
    /// (`landmark_paving::pave_level`): a build step of its own, so that
    /// the levels are laid apart and cached apart, and `pave-join` makes
    /// the files of them.
    PaveLevel {
        /// What it lays on the ground: `landmark::pavement`.
        #[arg(long)]
        pavement: PathBuf,
        /// The block directories of the terrain the pavement lies on, and
        /// the set's finest level.
        #[arg(long, value_delimiter = ',', required = true)]
        terrain: Vec<PathBuf>,
        #[arg(long)]
        leaf_level: u8,
        /// Every level's tolerance, finest first, and which level this is.
        #[arg(long, value_delimiter = ',', required = true)]
        tolerances: Vec<f64>,
        #[arg(long)]
        level: usize,
        /// The level as laid, and whether it is the finer level itself.
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        same: PathBuf,
    },
    #[cfg(tool_airports)]
    /// The files of a pavement's levels, each laid by `pave-level`, and
    /// the landmark's entry with them: where a level is the finer level
    /// itself, the finer level's file is its mesh, and the two share a
    /// file, as `lay` makes them in one step.
    /// An airport's far field (`landmark_paving::far_field`): its
    /// pavement's cover over its plan from the finest level's outlines and
    /// marks, and the mesh the page draws it on, laid on the ground at the
    /// coarsest tolerance.
    PaveFar {
        #[arg(long)]
        pavement: PathBuf,
        #[arg(long, value_delimiter = ',', required = true)]
        terrain: Vec<PathBuf>,
        #[arg(long)]
        leaf_level: u8,
        #[arg(long, value_delimiter = ',', required = true)]
        tolerances: Vec<f64>,
        #[arg(long)]
        field: PathBuf,
        #[arg(long)]
        mesh: PathBuf,
    },
    #[cfg(tool_airports)]
    PaveJoin {
        /// The landmark's entry, as its generator wrote it.
        #[arg(long)]
        entry: PathBuf,
        /// Each level's `--out` and `--same` from `pave-level`.
        #[arg(long, value_delimiter = ',', required = true)]
        laid: Vec<PathBuf>,
        #[arg(long, value_delimiter = ',', required = true)]
        same: Vec<PathBuf>,
        /// Where to write the entry with the pavement, each level's file,
        /// and where each will be served.
        #[arg(long)]
        out: PathBuf,
        #[arg(long, value_delimiter = ',', required = true)]
        pavement_out: Vec<PathBuf>,
        #[arg(long, value_delimiter = ',', required = true)]
        pavement_path: Vec<String>,
        /// The far field's texture and mesh (`pave-far`), and where they
        /// are served.
        #[arg(long)]
        far_field: Option<PathBuf>,
        #[arg(long)]
        far_mesh: Option<PathBuf>,
        #[arg(long)]
        far_field_path: Option<String>,
        #[arg(long)]
        far_mesh_path: Option<String>,
    },
    #[cfg(tool_airports)]
    /// Lays a landmark's pavement and paint on the ground the page draws
    /// (`landmark_paving`), and adds them to its entry, a file to each
    /// of its levels: what a port's yard or a pier lays down.
    Pave {
        /// The landmark's entry, as its generator wrote it.
        #[arg(long)]
        entry: PathBuf,
        /// What it lays on the ground: `landmark::pavement`.
        #[arg(long)]
        pavement: PathBuf,
        /// The block directories of the terrain set, and its finest level.
        #[arg(long, value_delimiter = ',', required = true)]
        terrain: Vec<PathBuf>,
        #[arg(long)]
        leaf_level: u8,
        /// Where to write the entry with the pavement, each level's file,
        /// and where each will be served.
        #[arg(long)]
        out: PathBuf,
        #[arg(long, value_delimiter = ',', required = true)]
        pavement_out: Vec<PathBuf>,
        #[arg(long, value_delimiter = ',', required = true)]
        pavement_path: Vec<String>,
    },
    #[cfg(tool_spans)]
    /// Every deck of the map: planned, made at each level of the tree
    /// the page draws them from, and filed into it.
    Spans {
        /// The decks, from `surveyor spans`.
        #[arg(long)]
        spans: PathBuf,
        /// The directory to write the tiles into, as `<level>/<x>/<y>.brg`.
        #[arg(long)]
        out: PathBuf,
        /// Where the tiles will be served, from the site's root.
        #[arg(long)]
        dir: String,
        /// Where to write the root of the tree, `bridges.json`.
        #[arg(long)]
        root: PathBuf,
        /// Where to write what each deck's plan comes to, JSON.
        #[arg(long)]
        summaries: PathBuf,
        /// Where to write what was made, JSON.
        #[arg(long)]
        report: PathBuf,
        /// The block directories of the terrain as cut, before any carve,
        /// and its finest level: the decks' profiles and the ground
        /// shaped to their approaches are made from it.
        #[arg(long, value_delimiter = ',', required = true)]
        terrain: Vec<PathBuf>,
        #[arg(long)]
        leaf_level: u8,
        /// Where to write the carve that shapes the terrain to the
        /// approaches and keeps it under the decks.
        #[arg(long)]
        carve: PathBuf,
        /// Where to write where no tree stands: the decks and the roads
        /// on embankments (landmark/vegetation/clear.rs).
        #[arg(long)]
        clear: PathBuf,
    },
    #[cfg(tool_index)]
    /// The list of landmarks, from their entries.
    Index {
        #[arg(long)]
        out: PathBuf,
        /// Sets of lights that belong to no landmark, and where each is
        /// served.
        #[arg(long)]
        lights: Vec<PathBuf>,
        #[arg(long)]
        lights_path: Vec<String>,
        /// The directory to write a region's lights into, cut into tiles.
        #[arg(long)]
        light_cells: PathBuf,
        /// Where that directory is served, from the site's root.
        #[arg(long)]
        light_cells_path: String,
        /// Where to write the root of the list as the page reads it, in
        /// pages (`landmark::index`, "The pages").
        #[arg(long)]
        root: PathBuf,
        /// The directory to write its pages into, and where it is served.
        #[arg(long)]
        pages: PathBuf,
        #[arg(long)]
        pages_path: String,
        /// An airport's pavement, a level's file, and where it is served
        /// (`--pavement-path`), in the same order: the landmarks' budgets
        /// count its chunks as draws (`landmark::budget`).
        #[arg(long)]
        pavement: Vec<PathBuf>,
        #[arg(long)]
        pavement_path: Vec<String>,
        #[arg(required = true)]
        entries: Vec<PathBuf>,
    },
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Lays a pavement on the ground of a built terrain set, a level for
/// each tolerance (`landmark_paving`), and writes each level's file: the
/// entries of each level's pavement for the list of landmarks.
#[cfg(tool_airports)]
fn lay(paved: &landmark::pavement::Pavement, terrain: &[PathBuf], leaf: u8, tolerances: &[f64], outs: &[PathBuf], paths: Vec<String>) -> Result<Vec<Option<index::Paved>>, String> {
    if outs.len() != tolerances.len() || paths.len() != tolerances.len() {
        return Err("as many --pavement-out and --pavement-path as --tolerances".into());
    }
    let ground = landmark_ground::Ground::new(&landmark_ground::blocks(terrain), leaf)?;
    // Each level's file deflated on a thread of its own as soon as the
    // level is final, while the coarser ones are cut.
    let (pavings, encoded) = std::thread::scope(|scope| -> Result<_, String> {
        let mut deflating = Vec::new();
        let pavings = landmark_paving::pave_with(paved, &ground, tolerances, |_, paving| {
            let paving = paving.clone();
            deflating.push(scope.spawn(move || paving.encode()));
        })?;
        let encoded: Vec<Vec<u8>> = deflating.into_iter().map(|h| h.join().expect("deflating a level")).collect();
        Ok((pavings, encoded))
    })?;
    laps::lap("pavement laid and deflated");
    let mut written: Vec<Option<index::Paved>> = Vec::new();
    for (n, (((paving, bytes), out), path)) in pavings.iter().zip(encoded).zip(outs).zip(paths).enumerate() {
        fs::write(out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
        // A level whose mesh is the finer one's, triangle for triangle,
        // names the finer one's file: it is fetched once and held once.
        if let Some(finer) = n.checked_sub(1).filter(|&m| pavings[m].chunks == paving.chunks && pavings[m].error == paving.error) {
            eprintln!("pavement at {} m: the same as at {} m, which it shares", paving.tolerance, pavings[finer].tolerance);
            written.push(written[finer].clone());
            continue;
        }
        eprintln!(
            "pavement at {} m: {} triangles, {} vertices in {} chunks, {:.3} m above the finest ground at most, {} bytes",
            paving.tolerance,
            paving.triangles(),
            paving.chunks.iter().map(|c| c.vertices.len()).sum::<usize>(),
            paving.chunks.len(),
            paving.error,
            bytes.len()
        );
        written.push(Some(index::Paved {
            path,
            bytes: bytes.len() as u64,
            inflated: paving.inflated_size() as u64,
            digest: index::digest(&bytes),
            triangles: paving.triangles() as u64,
            far: None,
        }));
    }
    laps::lap("pavement written");
    Ok(written)
}

fn write(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let mut json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    json.push('\n');
    fs::write(path, json).map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes a set of lights, and says where it is served.
#[cfg(any(tool_girders, tool_airports, tool_index))]
fn write_lights(set: &lights::Set, out: &Path, path: String) -> Result<Lights, String> {
    let mut json = serde_json::to_string(set).map_err(|e| e.to_string())?;
    json.push('\n');
    fs::write(out, &json).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(Lights::of(set, &json, path))
}

fn run(command: Command) -> Result<(), String> {
    match command {
        #[cfg(tool_girders)]
        Command::GirderBridge { bridge, plan, entry, tolerances, out, path, terrain, leaf_level, lights, lights_path } => {
            if tolerances.len() != out.len() || out.len() != path.len() {
                return Err("as many --out and --path as --tolerances".into());
            }
            if tolerances.windows(2).any(|w| w[0] >= w[1]) || tolerances[0] <= 0.0 {
                return Err("tolerances grow from the finest, and are more than nothing".into());
            }
            let bridge = Bridge::from_json(&read(&bridge)?)?;
            // What the deck's ends meet: the road on the ground the page
            // draws, at the finest level of the terrain there.
            let ends = match leaf_level {
                Some(leaf) => {
                    let ground = landmark_ground::Ground::new(&terrain, leaf)?;
                    let at = |station: f64| -> Result<girder::Sourced<f64>, String> {
                        let g = geodesy::from_ecef(bridge.frame(station).position);
                        let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
                        let height = ground.height(lat, lon).ok_or(format!("no terrain at the deck's end, {lat}, {lon}"))?;
                        Ok(girder::sourced(height, girder::Basis::Measured, "the terrain the road is drawn on, at the deck's end"))
                    };
                    Some([at(0.0)?, at(bridge.length)?])
                }
                None => None,
            };
            let made = girder::plan(&bridge, ends)?;
            write(&plan, &made)?;
            let set = lights::Set {
                format: lights::FORMAT,
                name: bridge.name.clone(),
                attribution: bridge.attribution.clone(),
                sources: vec![
                    "roadway: under the end of each pole's arm, as planned (landmark::girder); the head's lumens and colour are rules".into(),
                    "channel_centre, channel_pier: 33 CFR 118.65 under the longest span, which is taken to be the channel's: rule".into(),
                ],
                lights: girder::lights(&bridge, &made),
            };
            let lit = write_lights(&set, &lights, lights_path)?;
            let mut levels = Vec::new();
            let mut finest = None;
            for ((&tolerance, out), path) in tolerances.iter().zip(&out).zip(path) {
                let model = landmark::occlusion::bake(&girder::model(&bridge, &made, tolerance));
                let bytes = model.encode();
                fs::write(out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
                let mesh = model.mesh();
                levels.push(Level {
                    tolerance,
                    path,
                    bytes: bytes.len() as u64,
                    inflated: model.inflated_size() as u64,
                    digest: index::digest(&bytes),
                    triangles: mesh.indices.len() as u64 / 3,
                    pavement: None,
                });
                finest.get_or_insert(mesh);
            }
            let (centre, half) = girder::bounds(&bridge, &finest.expect("a level"));
            let thickness = bridge.deck().filter_map(|s| s.width()).fold(0.0, f64::max);
            write(
                &entry,
                &Entry {
                    name: bridge.name.clone(),
                    attribution: bridge.attribution.clone(),
                    centre: centre.to_array(),
                    half: half.map(|axis| axis.to_array()),
                    radius: half.iter().map(|axis| axis.length_squared()).sum::<f64>().sqrt(),
                    thickness,
                    tile: {
                        let radius = half.iter().map(|axis| axis.length_squared()).sum::<f64>().sqrt();
                        let id = index::owner(centre, radius);
                        [id.level as u32, id.x, id.y]
                    },
                    levels,
                    lights: Some(lit),
                    copies: None,
                },
            )
        }
        #[cfg(tool_airports)]
        Command::Airport { airport, plan, entry, pavement, lights, lights_path, runways, tolerances, out, path, terrain, leaf_level, pavement_out, pavement_path } => {
            if tolerances.len() != out.len() || out.len() != path.len() {
                return Err("as many --out and --path as --tolerances".into());
            }
            if tolerances.windows(2).any(|w| w[0] >= w[1]) || tolerances[0] <= 0.0 {
                return Err("tolerances grow from the finest, and are more than nothing".into());
            }
            let airport = Airport::from_json(&read(&airport)?)?;
            let made = aerodrome::plan(&airport)?;
            write(&plan, &made)?;
            let lit = write_lights(&aerodrome::light_set(&airport, &made), &lights, lights_path)?;
            let paved = aerodrome::pavement(&airport, &made)?;
            write(&pavement, &paved)?;
            // Where flights start: the record's runways, in WGS 84.
            let end = |end: &landmark::airport::RunwayEnd| {
                let at = geodesy::from_ecef(glam::DVec3::from_array(end.position));
                airfield::airport::End { id: end.id.clone(), lat: at.lat.to_degrees(), lon: at.lon.to_degrees(), displaced: end.displaced }
            };
            write(
                &runways,
                &airfield::airport::Airport {
                    name: airport.name.clone(),
                    ident: airport.ident.clone(),
                    runways: airport.runways.iter().map(|r| airfield::airport::Runway { width: r.width, ends: [end(&r.ends[0]), end(&r.ends[1])] }).collect(),
                },
            )?;
            // What it lays on the ground, at each level, on the ground
            // the page draws; and, on a thread of its own meanwhile, what
            // stands on it at each level, which does not depend on that.
            let (pavings, models) = std::thread::scope(|scope| -> Result<_, String> {
                let models = scope.spawn(|| {
                    tolerances
                        .iter()
                        .map(|&tolerance| Ok(landmark::occlusion::bake(&aerodrome::model(&airport, &made, tolerance)?)))
                        .collect::<Result<Vec<_>, String>>()
                });
                let pavings = match leaf_level {
                    Some(leaf) => lay(&paved, &terrain, leaf, &tolerances, &pavement_out, pavement_path)?,
                    None => vec![None; tolerances.len()],
                };
                let models = models.join().expect("modelling the airport")?;
                Ok((pavings, models))
            })?;
            laps::lap("the airport modelled");
            let mut levels = Vec::new();
            let mut finest = None;
            for ((((&tolerance, out), path), paving), model) in tolerances.iter().zip(&out).zip(path).zip(pavings).zip(models) {
                let bytes = model.encode();
                fs::write(out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
                let mesh = model.mesh();
                levels.push(Level {
                    tolerance,
                    path,
                    bytes: bytes.len() as u64,
                    inflated: model.inflated_size() as u64,
                    digest: index::digest(&bytes),
                    triangles: mesh.indices.len() as u64 / 3,
                    pavement: paving,
                });
                finest.get_or_insert(mesh);
            }
            let (centre, half) = aerodrome::bounds(&airport, &paved, &finest.expect("a level"));
            let radius = half.iter().map(|axis| axis.length_squared()).sum::<f64>().sqrt();
            let id = index::owner(centre, radius);
            write(
                &entry,
                &Entry {
                    name: format!("{} airport", airport.name),
                    attribution: airport.attribution.clone(),
                    centre: centre.to_array(),
                    half: half.map(|axis| axis.to_array()),
                    radius,
                    // Its widest runway: when that is a sixteenth of a
                    // pixel there is nothing left to see of an airport.
                    thickness: airport.runways.iter().map(|r| r.width).fold(1.0, f64::max),
                    tile: [id.level as u32, id.x, id.y],
                    levels,
                    lights: Some(lit),
                    copies: None,
                },
            )
        }
        #[cfg(tool_buildings)]
        Command::Buildings { block, quarter, items, buildings: path, out, prefix, nodes, report, road_light } => {
            let (block, list, light) = block_buildings(&block, &path, &road_light)?;
            let window_scale = light.scale;
            let quarter = tile_id(&quarter)?;
            if quarter.level != block.level + 1 || quarter.ancestor(block.level) != block {
                return Err(format!("{quarter:?} is not a quarter of {block:?}"));
            }
            let mine: Vec<building::Building> = list.into_iter().filter(|b| buildings::leaf(b).ancestor(quarter.level) == quarter).collect();
            let mut made = buildings::run(quarter, &mine, window_scale)?;
            (made.report.land_light_lm, made.report.windows_lm) = (light.land, light.windows);
            write_tar(&out, &prefix, &made.files)?;
            write(&items, &made.items)?;
            write(&nodes, &made.roots)?;
            write(&report, &made.report)
        }
        #[cfg(tool_buildings)]
        Command::BuildingsTop { block, buildings: path, items, quarter_nodes, quarter_report, out, prefix, nodes, report, road_light } => {
            let (block, list, light) = block_buildings(&block, &path, &road_light)?;
            let window_scale = light.scale;
            let json = |path: &PathBuf| -> Result<serde_json::Value, String> { serde_json::from_str(&read(path)?).map_err(|e| format!("{}: {e}", path.display())) };
            let (mut held, mut below, mut reports) = (std::collections::HashMap::new(), std::collections::HashMap::new(), Vec::new());
            for ((items, nodes), report) in items.iter().zip(&quarter_nodes).zip(&quarter_report) {
                let report: buildings::Report = serde_json::from_value(json(report)?).map_err(|e| format!("{}: {e}", report.display()))?;
                let quarter = terrain::TileId { level: report.block[0] as u8, x: report.block[1], y: report.block[2] };
                let found: buildings::Items = serde_json::from_value(json(items)?).map_err(|e| format!("{}: {e}", items.display()))?;
                held.insert(quarter, found);
                let roots: Vec<landmark::bridges::Node> = serde_json::from_value(json(nodes)?).map_err(|e| format!("{}: {e}", nodes.display()))?;
                for node in roots {
                    below.insert(node.id(), node);
                }
                reports.push(report);
            }
            if reports.len() != 4 {
                return Err(format!("{} quarters' reports, not four", reports.len()));
            }
            let made = buildings::top(block, &list, &held, &below, window_scale)?;
            // The block's report: its quarters' levels added up, and its own.
            let mut levels: Vec<building::tile::LevelReport> = Vec::new();
            for level in reports.iter().flat_map(|r| r.levels.iter()) {
                match levels.iter_mut().find(|l| l.level == level.level) {
                    Some(l) => {
                        l.tiles += level.tiles;
                        l.parts += level.parts;
                        l.inherited += level.inherited;
                        l.triangles += level.triangles;
                        l.bytes += level.bytes;
                        l.largest = l.largest.max(level.largest);
                    }
                    None => levels.push(level.clone()),
                }
            }
            let (files, roots) = match made {
                Some((files, node, level)) => {
                    levels.push(level);
                    (files, vec![node])
                }
                None => (Vec::new(), Vec::new()),
            };
            levels.sort_by_key(|l| l.level);
            write_tar(&out, &prefix, &files)?;
            write(&nodes, &roots)?;
            write(&report, &buildings::Report { block: [block.level as u32, block.x, block.y], buildings: list.len(), window_scale, land_light_lm: light.land, windows_lm: light.windows, levels })
        }
        #[cfg(tool_buildings)]
        Command::BuildingsRoot { nodes, reports, dir, block_level, out } => {
            let blocks = nodes
                .iter()
                .map(|path| serde_json::from_str::<Vec<landmark::bridges::Node>>(&read(path)?).map_err(|e| format!("{}: {e}", path.display())))
                .collect::<Result<Vec<_>, String>>()?;
            let attribution = vec![landmark::osm::ATTRIBUTION.to_string(), building::tile::MICROSOFT.to_string()];
            let window_scales = reports
                .iter()
                .map(|path| {
                    let report: buildings::Report = serde_json::from_str(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
                    Ok((report.block, report.window_scale))
                })
                .collect::<Result<Vec<_>, String>>()?;
            write(&out, &buildings::root(blocks, &dir, block_level, attribution, window_scales))
        }
        #[cfg(tool_airports)]
        Command::PaveLevel { pavement, terrain, leaf_level, tolerances, level, out, same } => {
            let paved = landmark::pavement::Pavement::from_json(&read(&pavement)?)?;
            let ground = landmark_ground::Ground::new(&landmark_ground::blocks(&terrain), leaf_level)?;
            let (paving, is_finer) = landmark_paving::pave_level(&paved, &ground, &tolerances, level)?;
            laps::lap("the level laid");
            fs::write(&out, paving.encode()).map_err(|e| format!("{}: {e}", out.display()))?;
            fs::write(&same, if is_finer { "true\n" } else { "false\n" }).map_err(|e| format!("{}: {e}", same.display()))?;
            laps::lap("the level written");
            Ok(())
        }
        #[cfg(tool_airports)]
        Command::PaveFar { pavement, terrain, leaf_level, tolerances, field, mesh } => {
            let paved = landmark::pavement::Pavement::from_json(&read(&pavement)?)?;
            let ground = landmark_ground::Ground::new(&landmark_ground::blocks(&terrain), leaf_level)?;
            let finest = landmark_paving::drawn(&paved, tolerances[0], true);
            let far = landmark_paving::far_field::far_field(&finest, paved.plan, paved.tone.as_ref(), landmark_paving::far_field::TEXEL);
            laps::lap("the far field");
            let laid = landmark_paving::far_field::far_mesh(&far, &paved, &ground, tolerances[0], landmark_paving::far_field::MESH_TOLERANCE)?;
            laps::lap("the far mesh");
            let [paved_area, _, white, yellow] = far.areas();
            eprintln!("far field: {} by {} texels of {} m, {} levels, {paved_area:.0} m² paved, {white:.0} m² white and {yellow:.0} m² yellow; its mesh {} triangles", far.width, far.height, far.texel, far.levels.len(), laid.triangles());
            fs::write(&field, far.encode()).map_err(|e| format!("{}: {e}", field.display()))?;
            fs::write(&mesh, laid.encode()).map_err(|e| format!("{}: {e}", mesh.display()))?;
            Ok(())
        }
        #[cfg(tool_airports)]
        Command::PaveJoin { entry, laid, same, out, pavement_out, pavement_path, far_field, far_mesh, far_field_path, far_mesh_path } => {
            let mut entry: Entry = serde_json::from_str(&read(&entry)?).map_err(|e| format!("{}: {e}", entry.display()))?;
            let n = entry.levels.len();
            if [laid.len(), same.len(), pavement_out.len(), pavement_path.len()].iter().any(|&l| l != n) {
                return Err(format!("{n} levels: as many --laid, --same, --pavement-out and --pavement-path"));
            }
            let bytes = |path: &PathBuf| fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
            let is_finer: Vec<bool> = same.iter().map(|p| read(p).map(|t| t.trim() == "true")).collect::<Result<_, _>>()?;
            // Each level's file: its own, or, where the next level is
            // this one itself, the next level's mesh with this level's
            // tolerance (`pave_with`), deflated anew on a thread of its own.
            let files: Vec<Vec<u8>> = std::thread::scope(|scope| {
                let made: Vec<_> = (0..n)
                    .map(|k| {
                        let (laid, tolerance, finer) = (&laid, entry.levels[k].tolerance, k + 1 < n && is_finer[k + 1]);
                        scope.spawn(move || -> Result<Vec<u8>, String> {
                            if !finer {
                                return bytes(&laid[k]);
                            }
                            let next = landmark_paving::Paving::decode(&bytes(&laid[k + 1])?)?;
                            Ok(landmark_paving::Paving { tolerance, ..next }.encode())
                        })
                    })
                    .collect();
                made.into_iter().map(|h| h.join().expect("a level's file")).collect::<Result<_, _>>()
            })?;
            laps::lap("the levels' files");
            let pavings: Vec<landmark_paving::Paving> = files.iter().map(|f| landmark_paving::Paving::decode(f)).collect::<Result<_, _>>()?;
            let mut written: Vec<Option<index::Paved>> = Vec::new();
            for (k, ((paving, file), (to, path))) in pavings.iter().zip(&files).zip(pavement_out.iter().zip(pavement_path)).enumerate() {
                fs::write(to, file).map_err(|e| format!("{}: {e}", to.display()))?;
                // As `lay`: a level whose mesh is the finer one's names the
                // finer one's file.
                if let Some(finer) = k.checked_sub(1).filter(|&m| pavings[m].chunks == paving.chunks && pavings[m].error == paving.error) {
                    eprintln!("pavement at {} m: the same as at {} m, which it shares", paving.tolerance, pavings[finer].tolerance);
                    written.push(written[finer].clone());
                    continue;
                }
                eprintln!("pavement at {} m: {} triangles in {} chunks, {:.3} m above the finest ground at most, {} bytes", paving.tolerance, paving.triangles(), paving.chunks.len(), paving.error, file.len());
                written.push(Some(index::Paved {
                    path,
                    bytes: file.len() as u64,
                    inflated: paving.inflated_size() as u64,
                    digest: index::digest(file),
                    triangles: paving.triangles() as u64,
                    far: None,
                }));
            }
            if let (Some(field), Some(mesh), Some(field_path), Some(mesh_path), Some(Some(finest))) = (far_field, far_mesh, far_field_path, far_mesh_path, written.first_mut()) {
                let (field, mesh_file) = (bytes(&field)?, bytes(&mesh)?);
                let laid = landmark_paving::Paving::decode(&mesh_file)?;
                finest.far = Some(index::Far {
                    field: field_path,
                    field_bytes: field.len() as u64,
                    field_digest: index::digest(&field),
                    mesh: mesh_path,
                    mesh_bytes: mesh_file.len() as u64,
                    mesh_digest: index::digest(&mesh_file),
                    mesh_triangles: laid.triangles() as u64,
                });
            }
            for (level, paving) in entry.levels.iter_mut().zip(written) {
                level.pavement = paving;
            }
            write(&out, &entry)
        }
        #[cfg(tool_airports)]
        Command::Pave { entry, pavement, terrain, leaf_level, out, pavement_out, pavement_path } => {
            let mut entry: Entry = serde_json::from_str(&read(&entry)?).map_err(|e| format!("{}: {e}", entry.display()))?;
            let paved = landmark::pavement::Pavement::from_json(&read(&pavement)?)?;
            let tolerances: Vec<f64> = entry.levels.iter().map(|l| l.tolerance).collect();
            let laid = lay(&paved, &terrain, leaf_level, &tolerances, &pavement_out, pavement_path)?;
            for (level, paving) in entry.levels.iter_mut().zip(laid) {
                level.pavement = paving;
            }
            // Its box holds what it lays down as well as what stands.
            let corners: Vec<glam::DVec3> = {
                let [w, s, e, n] = paved.bounds();
                [[w, s], [e, s], [w, n], [e, n]].iter().flat_map(|&[x, y]| [-50.0, 50.0].map(|dh| paved.plan.on_ellipsoid(glam::DVec2::new(x, y), paved.height + dh))).collect()
            };
            let centre = glam::DVec3::from_array(entry.centre);
            let half = entry.half.map(glam::DVec3::from_array);
            let (mut lo, mut hi) = ([-1.0f64; 3], [1.0f64; 3]);
            for p in &corners {
                for k in 0..3 {
                    let along = (*p - centre).dot(half[k]) / half[k].length_squared().max(1e-12);
                    lo[k] = lo[k].min(along);
                    hi[k] = hi[k].max(along);
                }
            }
            let middle: glam::DVec3 = centre + (0..3).map(|k| half[k] * ((lo[k] + hi[k]) / 2.0)).sum::<glam::DVec3>();
            let halves: [glam::DVec3; 3] = std::array::from_fn(|k| half[k] * ((hi[k] - lo[k]) / 2.0));
            entry.centre = middle.to_array();
            entry.half = halves.map(|v| v.to_array());
            entry.radius = halves.iter().map(|v| v.length_squared()).sum::<f64>().sqrt();
            let id = index::owner(middle, entry.radius);
            entry.tile = [id.level as u32, id.x, id.y];
            write(&out, &entry)
        }
        #[cfg(tool_spans)]
        Command::Spans { spans: path, out, dir, root, summaries, report, terrain, leaf_level, carve, clear } => {
            let ground = landmark_ground::Ground::new(&landmark_ground::blocks(&terrain), leaf_level)?;
            let made = spans::run(&path, &out, &root, &summaries, &dir, &ground, leaf_level, &carve, &clear)?;
            eprintln!("modeller spans: {} decks, {} planned, {} refused, {} pieces", made.decks, made.planned, made.refused.len(), made.pieces);
            write(&report, &made)
        }
        #[cfg(tool_index)]
        Command::Index { out, entries, lights, lights_path, light_cells, light_cells_path, root, pages, pages_path, pavement, pavement_path } => {
            let raw: Vec<serde_json::Value> = entries.iter().map(|path|
                serde_json::from_str(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))
            ).collect::<Result<_, String>>()?;
            let raw: Vec<_> = raw.into_iter().flat_map(|value| match value {
                serde_json::Value::Array(entries) => entries,
                entry => vec![entry],
            }).collect();
            let landmarks = raw.iter().map(|value| serde_json::from_value::<Entry>(value.clone()).map_err(|e| e.to_string()))
                .collect::<Result<Vec<_>, _>>()?;
            if lights.len() != lights_path.len() {
                return Err("as many --lights-path as --lights".into());
            }
            if pavement.len() != pavement_path.len() {
                return Err("as many --pavement-path as --pavement".into());
            }
            // Each landmark held to its budget, before anything is written.
            let paved: std::collections::HashMap<&str, &PathBuf> = pavement_path.iter().map(String::as_str).zip(&pavement).collect();
            landmark::budget::check(&landmarks, |served| {
                let file = paved.get(served).ok_or_else(|| format!("{served}: a pavement the list names and the build did not give (--pavement)"))?;
                let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
                landmark::paving::Paving::chunks(&bytes).map(u64::from).map_err(|e| format!("{}: {e}", file.display()))
            })?;
            // Each region's set cut into tiles, each written as a set of
            // its own under the directory of cells: `<set>/<level>/<x>/<y>.lights.json`.
            let mut cells = Vec::new();
            for (file, served) in lights.iter().zip(&lights_path) {
                let set = lights::Set::from_json(&read(file)?).map_err(|e| format!("{}: {e}", file.display()))?;
                let stem = served.rsplit('/').next().unwrap_or(served).trim_end_matches(".lights.json").to_string();
                for (tile, part) in index::cut(&set) {
                    let name = format!("{stem}/{}/{}/{}.lights.json", tile.level, tile.x, tile.y);
                    let at = light_cells.join(&name);
                    fs::create_dir_all(at.parent().unwrap()).map_err(|e| format!("{}: {e}", at.display()))?;
                    cells.push(write_lights(&part, &at, format!("{light_cells_path}/{name}"))?);
                }
            }
            let lights = cells;
            let mut index = Index::new(landmarks, lights);
            for (entry, raw) in index.landmarks.iter().zip(&raw) {
                let level: Option<usize> = serde_json::from_value(raw["shadow_level"].clone()).map_err(|e| e.to_string())?;
                if let Some(level) = level {
                    if level >= entry.levels.len() { return Err(format!("invalid shadow level for {}", entry.name)); }
                    index.shadow_levels.insert(entry.levels[0].path.clone(), level);
                }
                let texel: Option<f64> = serde_json::from_value(raw["shadow_max_texel"].clone()).map_err(|e| e.to_string())?;
                if let Some(texel) = texel {
                    if !texel.is_finite() || texel <= 0. { return Err(format!("invalid shadow texel for {}", entry.name)); }
                    index.shadow_max_texel.insert(entry.levels[0].path.clone(), texel);
                }
            }
            // The same list in pages, as the page reads it.
            let (paged_root, paged) = index.paged(&pages_path);
            for (name, json) in &paged {
                let at = pages.join(name.strip_prefix(&format!("{pages_path}/")).ok_or_else(|| format!("{name}: not under {pages_path}"))?);
                fs::create_dir_all(at.parent().expect("a page's directory")).map_err(|e| format!("{}: {e}", at.display()))?;
                fs::write(&at, json).map_err(|e| format!("{}: {e}", at.display()))?;
            }
            fs::create_dir_all(&pages).map_err(|e| format!("{}: {e}", pages.display()))?;
            fs::write(&root, serde_json::to_string(&paged_root).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", root.display()))?;
            eprintln!("modeller index: {} landmarks; a root of {} cells and {} pages", index.landmarks.len(), paged_root.cells.len(), paged.len());
            // Compact: the tests read the whole list, and spaces would add half again.
            fs::write(&out, serde_json::to_string(&index).map_err(|e| e.to_string())? + "\n").map_err(|e| format!("{}: {e}", out.display()))
        }
    }
}

fn main() {
    if let Err(message) = run(Cli::parse().command) {
        eprintln!("modeller: {message}");
        std::process::exit(1);
    }
}

/// Files into one tar, each at `<prefix>/<name>`, in the order given:
/// a block's thousands of tiles as one output, which the server serves
/// from where each is in it (server/src/main.rs, `tarred`). Every header
/// the same but for the path and size, so that the tar is the same for
/// the same tiles.
#[cfg(tool_buildings)]
fn write_tar(out: &std::path::Path, prefix: &str, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    let describe = |e: std::io::Error| format!("{}: {e}", out.display());
    let mut tar = tar::Builder::new(std::io::BufWriter::new(fs::File::create(out).map_err(describe)?));
    for (name, bytes) in files {
        let mut header = tar::Header::new_ustar();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_mtime(0);
        header.set_uid(0);
        header.set_gid(0);
        header.set_entry_type(tar::EntryType::Regular);
        tar.append_data(&mut header, format!("{prefix}/{name}"), bytes.as_slice()).map_err(describe)?;
    }
    tar.into_inner().map_err(describe)?.into_inner().map_err(|e| describe(e.into_error()))?;
    Ok(())
}

#[cfg(tool_buildings)]
fn tile_id(text: &str) -> Result<terrain::TileId, String> {
    let numbers: Vec<u32> = text.split(',').map(|p| p.trim().parse::<u32>().map_err(|_| format!("{text}: not level,x,y"))).collect::<Result<_, _>>()?;
    let &[level, x, y] = numbers.as_slice() else { return Err(format!("{text}: not level,x,y")) };
    Ok(terrain::TileId { level: level as u8, x, y })
}

/// A block's light: the land's for its buildings and their windows', lm,
/// and the scale of the one to the other (`Tile::window_scale`).
#[cfg(tool_buildings)]
struct BlockLight {
    scale: f32,
    land: f64,
    windows: f64,
}

/// A block, its buildings, and what its lit windows' luminances are
/// scaled by: the land's light of the block's buildings (the paver's
/// rule, by footprint), against what their lit windows send out at their
/// kinds' luminances, so that the block's windows send out what the
/// ground leaves out for them. README, "Buildings", "At night".
#[cfg(tool_buildings)]
fn block_buildings(block: &str, path: &PathBuf, road_light: &PathBuf) -> Result<(terrain::TileId, Vec<building::Building>, BlockLight), String> {
    let roads: serde_json::Value = serde_json::from_str(&read(road_light)?).map_err(|e| format!("{}: {e}", road_light.display()))?;
    let block = tile_id(block)?;
    #[derive(serde::Deserialize)]
    struct Rates {
        block: (u8, u32, u32),
        level: u8,
        rates: Vec<f64>,
    }
    let Rates { block: address, level, rates } = serde_json::from_value(roads).map_err(|e| e.to_string())?;
    if address != (block.level, block.x, block.y) {
        return Err(format!("lighting {address:?} does not belong to {block:?}"));
    }
    let levels = level.checked_sub(block.level).ok_or("light grid coarser than block")?;
    let side = 1usize.checked_shl(levels.into()).ok_or("invalid light grid")?;
    if side.checked_mul(side) != Some(rates.len()) {
        return Err("invalid block light grid length".into());
    }
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let list = building::record::decode_buildings(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    laps::lap("buildings: read");
    let area = |b: &building::Building| {
        let plane = building::shape::Plane::new(b.rings[0][0]);
        let flat: Vec<Vec<[f64; 2]>> = b.rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect();
        building::shape::area(&flat)
    };
    let (mut grid, mut windows) = (0.0, 0.0);
    for b in &list {
        let ring = &b.rings[0];
        let sum = ring.iter().fold([0., 0.], |s, p| [s[0] + p[0], s[1] + p[1]]);
        let centre = sum.map(|n| n / ring.len() as f64);
        let leaf = terrain::TileId::containing(level, centre[0], centre[1]);
        // A footprint spanning the boundary belongs to the block chosen by
        // the building survey. Use its nearest cell inside that block.
        let offset = |n: u32, root: u32| (i64::from(n) - i64::from(root) * side as i64).clamp(0, side as i64 - 1) as usize;
        let per_weight = rates[offset(leaf.y, block.y) * side + offset(leaf.x, block.x)];
        grid += per_weight * building::rules::light_weight(b.kind) as f64 * area(b);
        windows += building::rules::building_window_lumens(b);
    }
    // In the block's report (`buildings::Report`), not on the terminal: a
    // step that succeeds says nothing.
    let scale = if windows > 0.0 { (grid / windows) as f32 } else { 0.0 };
    Ok((block, list, BlockLight { scale, land: grid, windows }))
}
