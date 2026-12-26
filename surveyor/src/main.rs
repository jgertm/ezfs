// One source for several tools (`BUILD.bazel`): each is built with the
// `tool_*` settings of the commands it has, and holds nothing of the
// others, so that a change to one command's code changes one tool and
// only what that tool makes is made again. What a tool leaves out is
// not dead code.
#![cfg_attr(not(all(tool_map, tool_records, tool_bridge, tool_airport, tool_obstacles, tool_spans, tool_buildings)), allow(dead_code, unused_imports))]

//! Measures landmarks from source data. See `landmark/defs.bzl` for the
//! rules that run it, and `landmark` for what it writes.

#[cfg(tool_airport)]
mod airport;
#[cfg(tool_buildings)]
mod buildings;
#[cfg(tool_buildings)]
mod remainder;
#[cfg(any(tool_airport, tool_buildings))]
mod rings;
#[cfg(tool_airport)]
mod stacked_roofs;
#[cfg(any(tool_bridge, tool_airport, tool_spans))]
mod axis;
#[cfg(any(tool_bridge, tool_airport, tool_spans, tool_masts, tool_buildings))]
mod datum;
#[cfg(any(tool_obstacles, tool_airport, tool_buildings))]
mod dof;
#[cfg(tool_records)]
mod faa;
#[cfg(tool_airport)]
mod grid;
#[cfg(tool_airport)]
mod pictures;
#[cfg(tool_masts)]
mod masts;
#[cfg(any(tool_bridge, tool_airport, tool_spans, tool_masts, tool_buildings))]
mod lidar;
#[cfg(any(tool_bridge, tool_airport))]
mod measure;
#[cfg(any(tool_records, tool_spans))]
mod nbi;
#[cfg(tool_map)]
mod osm;
#[cfg(tool_spans)]
mod spans;

use std::fs;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use geodesy::Geodetic;
#[cfg(any(tool_bridge, tool_spans))]
use landmark::bridge::{Bridge, FORMAT, LidarSource, OsmSource, Sources};
use landmark::osm::{Bounds, Extract};
#[cfg(tool_bridge)]
use landmark::profile::{MIN_RETURNS, Profile, Sample};
use serde::Serialize;

#[cfg(any(tool_bridge, tool_airport, tool_spans))]
use axis::Axis;
#[cfg(any(tool_bridge, tool_airport, tool_spans))]
use datum::Nad83;

#[derive(Parser)]
#[command(about = "Measures landmarks from OpenStreetMap, lidar and the National Bridge Inventory")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[cfg(tool_masts)]
    Masts {
        #[arg(long)]
        osm: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long, value_delimiter = ',')]
        nodes: Vec<i64>,
        #[arg(long, value_delimiter = ',')]
        obstacles: Vec<String>,
        #[arg(long)]
        geoid18: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(required = true)]
        lidar: Vec<PathBuf>,
    },
    #[cfg(tool_map)]
    /// Cut all requested boxes from the same OpenStreetMap snapshot.
    OsmExtracts {
        /// One south,west,north,east box per output.
        #[arg(long, required = true)]
        area: Vec<String>,
        #[arg(long, required = true)]
        out: Vec<PathBuf>,
        osm: PathBuf,
    },
    #[cfg(tool_map)]
    /// Cut one box for local inspection.
    OsmExtract {
        /// South, west, north and east edges, degrees: --bounds=37,-123,38,-122.
        #[arg(long, value_delimiter = ',', allow_negative_numbers = true)]
        bounds: Vec<f64>,
        #[arg(long)]
        out: PathBuf,
        /// An OpenStreetMap file, .osm.pbf.
        osm: PathBuf,
    },
    #[cfg(tool_map)]
    /// Cut the map about every airfield of a region: a list of extracts.
    OsmAirfields {
        /// South, west, north and east edges, degrees.
        #[arg(long, value_delimiter = ',', allow_negative_numbers = true)]
        bounds: Vec<f64>,
        #[arg(long)]
        out: PathBuf,
        osm: PathBuf,
    },
    #[cfg(tool_map)]
    /// Count what a region has mapped that could be a landmark.
    OsmCensus {
        /// South, west, north and east edges, degrees; the whole file without.
        #[arg(long, value_delimiter = ',', allow_negative_numbers = true)]
        bounds: Option<Vec<f64>>,
        #[arg(long)]
        out: PathBuf,
        osm: PathBuf,
    },
    #[cfg(tool_records)]
    /// Find a bridge's record in a state's file of the National Bridge Inventory.
    NbiRecord {
        /// The inventory's year.
        #[arg(long)]
        year: u32,
        /// The structure number, item 8; blanks do not count.
        #[arg(long)]
        structure: String,
        #[arg(long)]
        out: PathBuf,
        /// A state's delimited file.
        inventory: PathBuf,
    },
    #[cfg(tool_bridge)]
    /// Measure a girder bridge.
    Bridge {
        #[arg(long)]
        name: String,
        /// A piece of OpenStreetMap with the bridge in it, from osm-extract.
        #[arg(long)]
        osm: PathBuf,
        /// The ways of the bridge's carriageways, in any order but with
        /// one of the direction stations are to grow in first.
        #[arg(long, value_delimiter = ',', required = true)]
        carriageways: Vec<i64>,
        /// Other ways that run over the bridge, to be listed.
        #[arg(long, value_delimiter = ',')]
        paths: Vec<i64>,
        /// The bridge's inventory record, from nbi-record.
        #[arg(long)]
        inventory: Option<PathBuf>,
        /// GEOID18, the geoid model of the survey's NAVD 88 heights.
        #[arg(long)]
        geoid18: PathBuf,
        /// The survey's name.
        #[arg(long)]
        survey: String,
        /// The survey's own class for poles, if it has one.
        #[arg(long)]
        pole_class: Option<u8>,
        /// Metres between sections.
        #[arg(long, default_value_t = 5.0)]
        step: f64,
        /// Metres of road to describe before and after the deck.
        #[arg(long, default_value_t = 50.0)]
        approach: f64,
        #[arg(long)]
        out: PathBuf,
        /// The survey's files, LAS or LAZ.
        #[arg(required = true)]
        lidar: Vec<PathBuf>,
    },
    #[cfg(tool_obstacles)]
    /// The obstruction lights of a region, from a state's file of the
    /// FAA's Digital Obstacle File: a set of lights (`lights::Set`).
    Obstacles {
        #[arg(long)]
        masts: Vec<PathBuf>,
        /// JSON keyed by FAA obstacle number. An ECEF triple places the
        /// tower crown, {"on_cable":[x,y,z]} places one cable light, and
        /// {"retired":"source"} records removal of the original structure.
        #[arg(long)]
        positions: Vec<PathBuf>,
        /// South, west, north and east edges, degrees.
        #[arg(long, value_delimiter = ',', allow_negative_numbers = true)]
        bounds: Vec<f64>,
        /// The name the set goes by.
        #[arg(long)]
        name: String,
        #[arg(long)]
        out: PathBuf,
        /// A state's file, `06-CA.Dat`.
        dof: PathBuf,
    },
    #[cfg(tool_records)]
    /// Find an airport's record in the FAA's airport data.
    FaaAirport {
        /// The FAA's identifier for it: PAO.
        #[arg(long)]
        ident: String,
        /// The tables of one cycle: APT_BASE.csv, APT_RWY.csv and APT_RWY_END.csv.
        #[arg(long)]
        base: PathBuf,
        #[arg(long)]
        runways: PathBuf,
        #[arg(long)]
        ends: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    #[cfg(tool_airport)]
    /// Make an airport from its record alone, where there is no survey
    /// of it: its runways and their pavement as published.
    RecordAirport {
        /// The airport's record, from faa-airport.
        #[arg(long)]
        record: PathBuf,
        /// GEOID18, the geoid model of the record's elevations.
        #[arg(long)]
        geoid18: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    #[cfg(tool_airport)]
    /// Measure an airport.
    Airport {
        /// The airport's record, from faa-airport.
        #[arg(long)]
        record: PathBuf,
        /// A piece of OpenStreetMap with the airport in it, from osm-extract.
        #[arg(long)]
        osm: PathBuf,
        /// GEOID18, the geoid model of the record's elevations and of the survey's heights.
        #[arg(long)]
        geoid18: PathBuf,
        /// The survey's name.
        #[arg(long)]
        survey: String,
        #[arg(long)]
        out: PathBuf,
        /// For surveys without building labels: horizontal 95% error and vertical RMSE, metres.
        #[arg(long, num_args=2)]
        unclassified_roof_accuracy: Option<Vec<f64>>,
        /// Published width used with mapped taxiway centrelines and apron outlines.
        #[arg(long)]
        taxiway_width_ft: Option<f64>,
        #[arg(long, requires = "beacon_obstacle")]
        obstacles: Option<PathBuf>,
        #[arg(long, requires = "obstacles")]
        beacon_obstacle: Option<String>,
        /// Where to write the airport's pavement as a carve of the
        /// terrain (`airport::carve`), `<name>.carve.json`.
        #[arg(long)]
        carve_out: Option<PathBuf>,
        /// The terrain set's finest level: the carve is on its lattice or
        /// a finer one, as its runways need (`airport::fitting_carve`).
        #[arg(long, default_value_t = 13)]
        carve_level: u8,
        /// The survey's files, each as `airport-tile` made the airport's
        /// grid of it.
        #[arg(required = true)]
        cells: Vec<PathBuf>,
    },
    #[cfg(tool_airport)]
    /// One file of a survey sorted into an airport's grid (`grid::Partial`):
    /// a build step for each file, which `airport` adds together.
    AirportTile {
        /// The airport's record, from faa-airport, and the map around it:
        /// what its frame is made from, as `airport` makes it.
        #[arg(long)]
        record: PathBuf,
        #[arg(long)]
        osm: PathBuf,
        #[arg(long)]
        geoid18: PathBuf,
        #[arg(long)]
        out: PathBuf,
        /// One file of the survey, LAS or LAZ.
        lidar: PathBuf,
    },
    #[cfg(tool_airport)]
    /// The heights of a measured airport's runways in another survey.
    AirportHeights {
        /// The airport, from the airport command.
        #[arg(long)]
        airport: PathBuf,
        #[arg(long)]
        geoid18: PathBuf,
        #[arg(long)]
        survey: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(required = true)]
        lidar: Vec<PathBuf>,
    },
    #[cfg(tool_airport)]
    /// Pictures of what a lidar survey has of a place, to look at: how
    /// strongly the ground sends the pulse back, what stands on it and
    /// how each cell's returns are classified.
    LidarPictures {
        /// The middle of the pictures: latitude and longitude, degrees.
        #[arg(long, value_delimiter = ',', allow_negative_numbers = true, required = true)]
        centre: Vec<f64>,
        /// How far the pictures reach east and west, and north and south, of it, m.
        #[arg(long, value_delimiter = ',', required = true)]
        reach: Vec<f64>,
        /// A pixel's side, m.
        #[arg(long, default_value_t = 0.5)]
        cell: f64,
        #[arg(long)]
        geoid18: PathBuf,
        /// Where to write the three pictures, PNG.
        #[arg(long)]
        intensity: PathBuf,
        #[arg(long)]
        height: PathBuf,
        #[arg(long)]
        classes: PathBuf,
        #[arg(required = true)]
        lidar: Vec<PathBuf>,
    },
    #[cfg(tool_buildings)]
    /// Every block's building footprints from an OpenStreetMap file, and
    /// the runways near them (surveyor/src/buildings.rs).
    BuildingFootprints {
        /// An OpenStreetMap file, .osm.pbf.
        #[arg(long)]
        osm: PathBuf,
        /// The blocks, `level,x,y`, each with its `--out` in the same order.
        #[arg(long, required = true)]
        block: Vec<String>,
        #[arg(long, required = true)]
        out: Vec<PathBuf>,
        #[arg(long)]
        runways: PathBuf,
        /// Cities whose bounds to write to `--places`, by their names in the map.
        #[arg(long, value_delimiter = ',')]
        place: Vec<String>,
        #[arg(long)]
        places: Option<PathBuf>,
    },
    #[cfg(tool_buildings)]
    /// One of Microsoft's files of building footprints, gzipped GeoJSON
    /// lines, as footprints: those of each block, by the middle of
    /// their outline, to the block's `--out`. A block's heights then
    /// read only what is theirs of each file.
    MicrosoftBuildings {
        /// The file's number among those of the region, for the ids.
        #[arg(long)]
        number: u32,
        /// The blocks, `level,x,y`, each with its `--out` in the same order.
        #[arg(long, required = true)]
        block: Vec<String>,
        #[arg(long, required = true)]
        out: Vec<PathBuf>,
        input: PathBuf,
    },
    #[cfg(tool_buildings)]
    /// What of the landmarks is each block's: the ids among its
    /// footprints that they stand for, and their shapes' triangles that
    /// reach into it (`buildings::BlockLandmarks`). One file a block, so
    /// that a landmark added makes again only the blocks it is in.
    LandmarkBlocks {
        /// What the landmarks stand for: `osm_ways` and `osm_relations`, JSON.
        #[arg(long)]
        landmarks: Vec<PathBuf>,
        /// The list of landmarks, `landmarks.json`, and their meshes.
        #[arg(long)]
        landmark_index: Option<PathBuf>,
        #[arg(long)]
        landmark_mesh: Vec<PathBuf>,
        /// The blocks, `level,x,y`, each with its footprints from the map
        /// (`building-footprints`) and its `--out`, in the same order.
        #[arg(long, required = true)]
        block: Vec<String>,
        #[arg(long, required = true)]
        footprints: Vec<PathBuf>,
        #[arg(long, required = true)]
        out: Vec<PathBuf>,
    },
    #[cfg(tool_buildings)]
    /// A block's buildings with their heights and feet settled.
    BuildingHeights {
        /// The block, `level,x,y`.
        #[arg(long)]
        block: String,
        /// Its footprints from the map (`building-footprints`).
        #[arg(long)]
        osm: PathBuf,
        #[arg(long)]
        runways: PathBuf,
        /// Microsoft's footprints (`microsoft-buildings`).
        #[arg(long)]
        microsoft: Vec<PathBuf>,
        /// The FAA's Digital Obstacle File of the state.
        #[arg(long)]
        obstacles: PathBuf,
        /// Heights the map has wrong, each with its source, JSON
        /// (`buildings::Override`).
        #[arg(long)]
        overrides: Option<PathBuf>,
        /// What of the landmarks is the block's (`landmark-blocks`).
        #[arg(long)]
        landmarks: PathBuf,
        /// The block directories of the terrain set the page draws.
        #[arg(long, value_delimiter = ',', required = true)]
        terrain: Vec<PathBuf>,
        #[arg(long)]
        leaf_level: u8,
        #[arg(long)]
        geoid18: PathBuf,
        /// The class of a survey's returns from roofs.
        #[arg(long, default_value_t = 6)]
        roof_class: u8,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        report: PathBuf,
        /// Lidar files of one survey, LAS or LAZ.
        lidar: Vec<PathBuf>,
    },
    #[cfg(tool_spans)]
    /// Every bridge deck of a region, as the map has it and as the
    /// terrain, the inventory and lidar measure it.
    Spans {
        /// South, west, north and east edges, degrees.
        #[arg(long, value_delimiter = ',', allow_negative_numbers = true)]
        bounds: Vec<f64>,
        /// Whose standards the roads were built to: US, US-CA.
        #[arg(long)]
        jurisdiction: String,
        /// The block directories of the terrain set the page draws there.
        #[arg(long, value_delimiter = ',', required = true)]
        terrain: Vec<PathBuf>,
        /// The set's finest level.
        #[arg(long)]
        leaf_level: u8,
        /// A state's delimited file of the National Bridge Inventory, and its year.
        #[arg(long)]
        inventory: PathBuf,
        #[arg(long)]
        year: u32,
        #[arg(long)]
        geoid18: PathBuf,
        /// The lidar survey's name, if any files are given.
        #[arg(long)]
        survey: Option<String>,
        /// Metres between the samples along each deck.
        #[arg(long, default_value_t = 5.0)]
        step: f64,
        /// Measured bridges that are landmarks of their own: a deck that
        /// carries any of their ways is theirs.
        #[arg(long)]
        landmark: Vec<PathBuf>,
        /// Shared measured surfaces, identified by the ways on them.
        #[arg(long)]
        profile: Vec<PathBuf>,
        #[arg(long)]
        cable_spans: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        /// An OpenStreetMap file, .osm.pbf.
        #[arg(long)]
        osm: PathBuf,
        /// The survey's files, LAS or LAZ: they must classify bridge decks.
        lidar: Vec<PathBuf>,
    },
    #[cfg(tool_bridge)]
    /// The height of a measured bridge's deck in another survey.
    Profile {
        /// The bridge, from the bridge command.
        #[arg(long)]
        bridge: PathBuf,
        #[arg(long)]
        geoid18: PathBuf,
        #[arg(long)]
        survey: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(required = true)]
        lidar: Vec<PathBuf>,
    },
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let mut json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    json.push('\n');
    fs::write(path, json).map_err(|e| format!("{}: {e}", path.display()))
}

fn bounds(edges: &[f64]) -> Result<Bounds, String> {
    let &[south, west, north, east] = edges else {
        return Err("bounds are south, west, north, east".into());
    };
    if south >= north || west >= east {
        return Err(format!("bounds {south},{west},{north},{east} are empty"));
    }
    Ok(Bounds { south, west, north, east })
}

/// The strip of roadway either side of the axis that `profile` takes
/// the height of: clear of a median and inside the innermost lanes'
/// far edge on any deck with two lanes a side.
const STRIP: [f64; 2] = [2.0, 7.0];

/// `value`, its working out ended as the phase `name`.
fn lapped<T>(name: &str, value: T) -> T {
    laps::lap(name);
    value
}

fn run(command: Command) -> Result<(), String> {
    match command {
        #[cfg(tool_masts)]
        Command::Masts { osm, name, nodes, obstacles, geoid18, out, lidar } => {
            let map = Extract::from_json(&read(&osm)?)?;
            write(&out, &masts::measure(name, &map, &nodes, &obstacles, &lidar, &geoid18)?)
        }
        #[cfg(tool_map)]
        Command::OsmExtract { bounds: edges, out, osm } => write(&out, &osm::extracts(&osm, &[bounds(&edges)?])?[0]),
        #[cfg(tool_map)]
        Command::OsmExtracts { area,out,osm } => {
            if area.len()!=out.len(){return Err("one output per map box".into());}
            let boxes=area.iter().map(|a| {
                let coords=a.split(',').map(|s|s.parse::<f64>().map_err(|e|e.to_string())).collect::<Result<Vec<_>,_>>()?;
                bounds(&coords)
            }).collect::<Result<Vec<_>,_>>()?;
            let found=osm::extracts(&osm,&boxes)?;
            for result in laps::parallel::map(&found, |i,e| write(&out[i],e)) {result?;}
            laps::lap("write map extracts");
            Ok(())
        },
        #[cfg(tool_map)]
        Command::OsmAirfields { bounds: edges, out, osm } => write(&out, &osm::airfields(&osm, bounds(&edges)?)?),
        #[cfg(tool_map)]
        Command::OsmCensus { bounds: edges, out, osm } => {
            let bounds = edges.as_deref().map(bounds).transpose()?;
            write(&out, &osm::census(&osm, bounds)?)
        }
        #[cfg(tool_records)]
        Command::NbiRecord { year, structure, out, inventory } => write(&out, &nbi::record(&inventory, year, &structure)?),
        #[cfg(tool_bridge)]
        Command::Bridge {
            name,
            osm,
            carriageways,
            paths,
            inventory,
            geoid18,
            survey: survey_name,
            pole_class,
            step,
            approach,
            out,
            lidar,
        } => {
            laps::lap("start");
            let extract = Extract::from_json(&read(&osm)?)?;
            let inventory = inventory
                .map(|path| landmark::nbi::Record::from_json(&read(&path)?))
                .transpose()?;
            let mapped = measure::mapped_axis(&extract, &carriageways, step)?;
            laps::lap("the map");
            // The map may be some metres off, along and across.
            let line = mapped.extended(approach + 100.0, step).points();
            let survey = lidar::near(&lidar, &line, measure::REACH + 15.0, &geoid18)?;
            if survey.adjustment != Nad83::Adjustment2011 {
                return Err(format!("{}: a bridge is placed only by a survey in NAD 83(2011)", survey.crs));
            }
            laps::lap("reading the lidar");
            let (axis, length) = measure::surveyed_axis(&mapped, &survey.returns, step, approach)?;
            laps::lap("the surveyed axis");
            let locals = measure::locals(&axis, &survey.returns);
            laps::lap("the returns along the axis");
            let (sections, unsurveyed) = measure::sections(&locals, &axis, length, step)?;
            laps::lap("the sections");
            let ways = carriageways
                .iter()
                .chain(&paths)
                .map(|&id| measure::way(&extract, id, &axis, length))
                .collect::<Result<_, String>>()?;
            let bridge = Bridge {
                format: FORMAT,
                name,
                attribution: vec![extract.attribution.clone()],
                sources: Sources {
                    osm: OsmSource {
                        snapshot: extract.snapshot.clone(),
                        ways: carriageways.iter().chain(&paths).copied().collect(),
                    },
                    lidar: LidarSource {
                        survey: survey_name,
                        crs: survey.crs,
                        returns: locals.len() as u64,
                    },
                },
                length,
                step,
                piers: lapped("the piers", measure::piers(&locals, &sections)),
                poles: lapped("the poles", pole_class.map(|class| measure::poles(&locals, &sections, class)).unwrap_or_default()),
                barriers: lapped("the barriers", measure::barriers(&locals, &sections, step)),
                markings: lapped("the markings", measure::markings(&locals, &sections, step)),
                sections,
                unsurveyed,
                ways,
                inventory,
            };
            write(&out, &bridge)
        }
        #[cfg(tool_obstacles)]
        Command::Obstacles { bounds, name, out, dof, masts, positions } => {
            let bounds: [f64; 4] = bounds.try_into().map_err(|_| "--bounds is south, west, north, east")?;
            let bytes = fs::read(&dof).map_err(|e| format!("{}: {e}", dof.display()))?;
            // Latin-1: a byte is a character.
            let text: String = bytes.iter().map(|&b| b as char).collect();
            let obstacles = dof::within(&text, bounds)?;
            let mut fixtures = Vec::new();
            let mut surveyed = std::collections::HashMap::new();
            for file in &masts {
                let array: mast_description::Array = serde_json::from_str(&read(file)?).map_err(|e| e.to_string())?;
                for mast in array.masts {
                    if surveyed.insert(mast.obstacle.clone(), (array.plan, mast)).is_some() {
                        return Err("duplicate surveyed obstacle".into());
                    }
                }
            }
            // A tower keeps FAA's levels. A light on a suspension cable
            // has no shaft below it. A documented removal has no fixtures.
            #[derive(serde::Deserialize)]
            #[serde(untagged)]
            enum Position {
                Tower([f64; 3]),
                Installed { lighting: char, fixtures: Vec<(lights::Fixture, [f64; 3])> },
                Turbine { turbine_hub: [f64; 3], farm: lights::Farm, phase: f32 },
                Cable { on_cable: [f64; 3] },
                Retired { retired: String },
            }
            let mut tops = std::collections::BTreeMap::new();
            for file in positions {
                let points: std::collections::BTreeMap<String, Position> =
                    serde_json::from_str(&read(&file)?).map_err(|e| e.to_string())?;
                for (id, point) in points {
                    if tops.insert(id.clone(), point).is_some() || surveyed.contains_key(&id) {
                        return Err(format!("duplicate surveyed obstacle {id}"));
                    }
                }
            }
            let inventoried: std::collections::BTreeSet<String> = tops
                .iter()
                .filter(|(_, p)| matches!(p, Position::Turbine { .. }))
                .map(|(id, _)| id.clone())
                .collect();
            for obstacle in &obstacles {
                let mut levels = dof::lights(obstacle);
                if let Some((plan, mast)) = surveyed.remove(&obstacle.number) {
                    for light in &mut levels {
                        let z = mast.ground + (mast.top - mast.ground) * f64::from(light.mount) / obstacle.agl;
                        let centre = mast.legs(z).into_iter().sum::<glam::DVec3>() / 3.0;
                        light.at = plan.position(centre).to_array();
                        light.ground = false;
                        light.mount = 0.0;
                    }
                }
                if let Some(position) = tops.remove(&obstacle.number) {
                    let top = match position {
                        Position::Installed { lighting, fixtures: installed } => {
                            if lighting != obstacle.lighting || installed.is_empty() {
                                return Err(format!("installation does not match FAA lighting of {}", obstacle.number));
                            }
                            let phase = levels.first().ok_or("installation on unlit obstacle")?.phase;
                            fixtures.extend(installed.into_iter().map(|(fixture, at)| lights::Light {
                                what: format!("obstruction, {} {}", obstacle.number, obstacle.kind),
                                at, ground: false, mount: 0., facing: 0., phase, fixture,
                            }));
                            continue;
                        }
                        Position::Turbine { turbine_hub, farm, phase } => {
                            // FAA AC 70/7460-1L 13.5.1: an L-864 high on the
                            // nacelle, on the farm's controller (`lights::Farm`).
                            // Medium intensity white and red (`D`): white by
                            // day, the same red at night, on a farm whose
                            // lights flash together.
                            let fixture = match obstacle.lighting {
                                'W' | 'R' => Some(lights::Fixture::TurbineL864 { farm }),
                                'D' if farm.cycle() == 0.0 => Some(lights::Fixture::L864L865),
                                'N' | 'U' => None,
                                other => return Err(format!("unexpected turbine lighting {other} of {}", obstacle.number)),
                            };
                            fixtures.extend(fixture.map(|fixture| lights::Light {
                                what: format!("obstruction, {} WINDMILL", obstacle.number),
                                at: turbine_hub, ground: false, mount: 0., facing: 0., fixture, phase,
                            }));
                            continue;
                        }
                        Position::Tower(point) => point,
                        Position::Cable { on_cable } => {
                            levels.truncate(1);
                            on_cable
                        }
                        Position::Retired { retired } => {
                            if retired.is_empty() {
                                return Err(format!("missing removal source for {}", obstacle.number));
                            }
                            continue;
                        }
                    };
                    let g = geodesy::from_ecef(glam::DVec3::from_array(top));
                    for light in &mut levels {
                        let height = g.height - obstacle.agl + f64::from(light.mount);
                        light.at = geodesy::to_ecef(geodesy::Geodetic { height, ..g }).to_array();
                        light.ground = false;
                        light.mount = 0.;
                    }
                }
                // A windmill the turbine inventory, which is read from
                // aerial pictures, does not hold for its number is not
                // built, or no longer stands: the FAA lists what it was
                // told of, before and after (landmark/turbines).
                if obstacle.kind == "WINDMILL" && !inventoried.contains(&obstacle.number) {
                    continue;
                }
                fixtures.extend(levels);
            }
            // Future FAA snapshots can drop a retired record altogether.
            tops.retain(|_, position| !matches!(position, Position::Retired { .. }));
            if !tops.is_empty() {
                return Err(format!("missing FAA obstacles: {:?}", tops.keys()));
            }
            if !surveyed.is_empty() {
                return Err(format!("missing FAA obstacle(s): {:?}", surveyed.keys()));
            }
            let set = lights::Set {
                format: lights::FORMAT,
                name,
                attribution: Vec::new(),
                sources: vec![format!(
                    "obstruction: the FAA's Digital Obstacle File, {}, {} obstacles in the box, lit by the rules of FAA AC 70/7460-1N chapter 5 (surveyor/src/dof.rs)",
                    dof.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()),
                    obstacles.len()
                )],
                lights: fixtures,
            };
            let mut json = serde_json::to_string(&set).map_err(|e| e.to_string())?;
            json.push('\n');
            fs::write(&out, json).map_err(|e| format!("{}: {e}", out.display()))
        }
        #[cfg(tool_records)]
        Command::FaaAirport { ident, base, runways, ends, out } => write(&out, &faa::facility(&base, &runways, &ends, &ident)?),
        #[cfg(tool_airport)]
        Command::AirportTile { record, osm, geoid18, out, lidar } => {
            let facility = landmark::faa::Facility::from_json(&read(&record)?)?;
            let extract = Extract::from_json(&read(&osm)?)?;
            let around = source::Bounds { south: facility.lat, west: facility.lon, north: facility.lat, east: facility.lon }.grown(0.2);
            let geoid = source::load(&geoid18, around)?.ok_or(format!("{}: does not reach the airport", geoid18.display()))?;
            let (plan, bounds, _) = airport::frame(&facility, &extract, &geoid)?;
            laps::lap("the frame");
            let layout = grid::Grid::layout(bounds, airport::CELL);
            let returns = lidar::covering(&[lidar], &plan, bounds, &geoid18, &|point| layout.locate(&plan, bounds, point))?;
            laps::lap("reading the lidar");
            let partial = grid::Partial {
                crs: returns.crs.clone(),
                adjustment: u8::from(returns.adjustment == Nad83::Adjustment2011),
                located: returns.returns.len() as u64,
                columns: layout.columns as u32,
                rows: layout.rows as u32,
                cells: layout.partial(&returns.returns),
            };
            laps::lap("its cells");
            fs::write(&out, partial.encode()).map_err(|e| format!("{}: {e}", out.display()))
        }
        #[cfg(tool_airport)]
        Command::RecordAirport { record, geoid18, out } => {
            let facility = landmark::faa::Facility::from_json(&read(&record)?)?;
            let around = source::Bounds { south: facility.lat, west: facility.lon, north: facility.lat, east: facility.lon }.grown(0.2);
            let geoid = source::load(&geoid18, around)?.ok_or(format!("{}: does not reach the airport", geoid18.display()))?;
            write(&out, &airport::from_record(facility, &geoid)?)
        }
        #[cfg(tool_airport)]
        Command::Airport { record, osm, geoid18, survey, out, cells, taxiway_width_ft, obstacles, beacon_obstacle, unclassified_roof_accuracy, carve_out, carve_level } => {
            let facility = landmark::faa::Facility::from_json(&read(&record)?)?;
            let extract = Extract::from_json(&read(&osm)?)?;
            let around = source::Bounds { south: facility.lat, west: facility.lon, north: facility.lat, east: facility.lon }.grown(0.2);
            let geoid = source::load(&geoid18, around)?.ok_or(format!("{}: does not reach the airport", geoid18.display()))?;
            laps::lap("start");
            let (plan, bounds, reference) = airport::frame(&facility, &extract, &geoid)?;
            laps::lap("the frame");
            let layout = grid::Grid::layout(bounds, airport::CELL);
            // The survey's files, each sorted into the grid by a step of
            // its own (`airport-tile`), added together: exactly, in any
            // order (`grid::Cell`).
            let partials = laps::parallel::map(&cells, |_, path| {
                grid::Partial::decode(&fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?).map_err(|e| format!("{}: {e}", path.display()))
            })
            .into_iter()
            .collect::<Result<Vec<_>, String>>()?;
            laps::lap("the survey's cells read");
            let crs = partials.first().map(|p| p.crs.clone()).ok_or("no cells")?;
            for (partial, path) in partials.iter().zip(&cells) {
                if partial.crs != crs {
                    return Err(format!("{}: in {}, the others in {crs}", path.display(), partial.crs));
                }
                if partial.adjustment != 1 {
                    return Err(format!("{crs}: an airport is placed only by a survey in NAD 83(2011)"));
                }
                if (partial.columns as usize, partial.rows as usize) != (layout.columns, layout.rows) {
                    return Err(format!("{}: of another airport's grid", path.display()));
                }
            }
            let count = partials.iter().map(|p| p.located).sum::<u64>();
            let grid = layout.merged(&partials);
            drop(partials);
            let returns = lidar::Survey::<()> { crs, adjustment: Nad83::Adjustment2011, returns: Vec::new() };
            laps::lap("the grid");
            let beacon = if let (Some(file), Some(id)) = (obstacles, beacon_obstacle) {
                let text = read(&file)?;
                let line = text.lines().find(|line| line.starts_with(&id)).ok_or(format!("missing beacon obstacle {id}"))?;
                Some(
                    dof::parse(line)?
                        .filter(|o| o.verified && o.number == id)
                        .ok_or(format!("unverified beacon obstacle {id}"))?,
                )
            } else {
                None
            };
            let roof_accuracy = unclassified_roof_accuracy.map(|v| [v[0], v[1]]);
            if roof_accuracy.is_some_and(|v| v.iter().any(|n| !n.is_finite() || *n <= 0.0)) { return Err("roof accuracies must be positive finite metres".into()); }
            let given = airport::Given {
                roof_accuracy,
                facility,
                extract: &extract,
                geoid18: &geoid,
                survey,
                taxiway_width: taxiway_width_ft.map(|ft| ft * 0.3048),
                beacon,
            };
            let measured = airport::measure(given, plan, reference, &grid, returns.crs, count)?;
            laps::lap("measuring");
            if let Some(path) = carve_out {
                let carve = airport::fitting_carve(&measured, &grid, carve_level, &measured.attribution.join("; "));
                fs::write(&path, carve.to_json()).map_err(|e| format!("{}: {e}", path.display()))?;
                laps::lap("the carve");
            }
            write(&out, &measured)
        }
        #[cfg(tool_airport)]
        Command::AirportHeights { airport, geoid18, survey, out, lidar } => {
            use landmark::airport::{Airport, Heights, RunwayHeights};
            let airport = Airport::from_json(&read(&airport)?)?;
            let mut crs = String::new();
            let runways = airport
                .runways
                .iter()
                .map(|runway| {
                    let line = runway.line();
                    let stations: Vec<f64> = runway.surveyed.iter().flat_map(|s| &s.sections).map(|s| s.station).filter(|s| (0.0..=line.length).contains(s)).collect();
                    let points: Vec<Geodetic> = stations.iter().map(|&s| geodesy::from_ecef(airport.plan.on_ellipsoid(line.at(s, 0.0), 0.0))).collect();
                    let returns = lidar::near(&lidar, &points, 3.0, &geoid18)?;
                    crs = returns.crs.clone();
                    // Each ground return to the section it is nearest,
                    // if within 2 m of the line and of the station.
                    let mut heights: Vec<Vec<f64>> = vec![Vec::new(); stations.len()];
                    for r in returns.returns.iter().filter(|r| r.class == lidar::class::GROUND) {
                        let (station, offset) = line.of(airport.plan.of(geodesy::to_ecef(Geodetic { lat: r.lat, lon: r.lon, height: r.height })).truncate());
                        let nearest = stations.iter().enumerate().min_by(|a, b| (a.1 - station).abs().total_cmp(&(b.1 - station).abs()));
                        if let Some((n, at)) = nearest.filter(|(_, at)| (*at - station).abs() <= 2.0 && offset.abs() <= 2.0) {
                            let _ = at;
                            heights[n].push(r.height);
                        }
                    }
                    let sections = stations.iter().zip(heights).map(|(&station, h)| (station, if h.len() >= 5 { measure::median(h.clone()) } else { None }, h.len() as u32)).collect();
                    Ok(RunwayHeights { id: runway.id.clone(), sections })
                })
                .collect::<Result<Vec<_>, String>>()?;
            write(&out, &Heights { survey, crs, runways })
        }
        #[cfg(tool_airport)]
        Command::LidarPictures { centre, reach, cell, geoid18, intensity, height, classes, lidar } => {
            let (&[lat, lon], &[east, north]) = (&centre[..], &reach[..]) else {
                return Err("--centre is a latitude and a longitude, --reach metres east and north".into());
            };
            let plan = landmark::plan::Plan::at(Geodetic::from_degrees(lat, lon, 0.0));
            let survey = lidar::within(&lidar, &plan, [-east, -north, east, north], &geoid18)?;
            let grid = grid::Grid::new(plan, [-east, -north, east, north], cell, &survey.returns);
            pictures::write(&grid, &intensity, &height, &classes)
        }
        #[cfg(tool_buildings)]
        Command::BuildingFootprints { osm, block, out, runways, place, places } => {
            if block.len() != out.len() {
                return Err("a --out for each --block".into());
            }
            let blocks: Vec<terrain::TileId> = block.iter().map(|b| buildings::block(b)).collect::<Result<_, _>>()?;
            let (footprints, found, cities) = buildings::footprints(&osm, &blocks, &place)?;
            for (path, list) in out.iter().zip(&footprints) {
                fs::write(path, building::record::encode_footprints(list)).map_err(|e| format!("{}: {e}", path.display()))?;
            }
            if let Some(path) = places {
                write(&path, &cities)?;
            }
            write(&runways, &found)
        }
        #[cfg(tool_buildings)]
        Command::MicrosoftBuildings { number, block, out, input } => {
            if block.len() != out.len() {
                return Err("a --out for each --block".into());
            }
            let blocks: Vec<terrain::TileId> = block.iter().map(|b| buildings::block(b)).collect::<Result<_, _>>()?;
            let list = buildings::microsoft(&input, number)?;
            for (path, mine) in out.iter().zip(buildings::by_block(list, &blocks)) {
                fs::write(path, building::record::encode_footprints(&mine)).map_err(|e| format!("{}: {e}", path.display()))?;
            }
            Ok(())
        }
        #[cfg(tool_buildings)]
        Command::LandmarkBlocks { landmarks, landmark_index, landmark_mesh, block, footprints, out } => {
            if block.len() != footprints.len() || block.len() != out.len() {
                return Err("a --footprints and an --out for each --block".into());
            }
            let mut taken = buildings::Landmarks::default();
            for path in &landmarks {
                let more: buildings::Landmarks = serde_json::from_str(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
                taken.osm_ways.extend(more.osm_ways);
                taken.osm_relations.extend(more.osm_relations);
            }
            let plans = match &landmark_index {
                Some(path) => {
                    let index: landmark_format::index::Index = serde_json::from_str(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
                    buildings::Plans::new(&index, &landmark_mesh)?
                }
                None => buildings::Plans::default(),
            };
            laps::lap("landmarks: read");
            let (ways, relations): (std::collections::BTreeSet<i64>, std::collections::BTreeSet<i64>) = (taken.osm_ways.iter().copied().collect(), taken.osm_relations.iter().copied().collect());
            for ((block, path), out) in block.iter().zip(&footprints).zip(&out) {
                let block = buildings::block(block)?;
                let list = building::record::decode_footprints(&fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?).map_err(|e| format!("{}: {e}", path.display()))?;
                let mut mine = buildings::BlockLandmarks { triangles: plans.of_block(block), ..Default::default() };
                for f in &list {
                    match f.source {
                        building::Source::Way(id) if ways.contains(&id) => mine.osm_ways.push(id),
                        building::Source::Relation(id) if relations.contains(&id) => mine.osm_relations.push(id),
                        _ => {}
                    }
                }
                for ids in [&mut mine.osm_ways, &mut mine.osm_relations] {
                    ids.sort_unstable();
                    ids.dedup();
                }
                write(out, &mine)?;
            }
            laps::lap("landmarks: shared out");
            Ok(())
        }
        #[cfg(tool_buildings)]
        Command::BuildingHeights { block, osm, runways, microsoft, obstacles, overrides, landmarks, terrain, leaf_level, geoid18, roof_class, out, report, lidar } => {
            let bytes = |p: &Path| fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
            let block = buildings::block(&block)?;
            let theirs: buildings::BlockLandmarks = serde_json::from_str(&read(&landmarks)?).map_err(|e| format!("{}: {e}", landmarks.display()))?;
            let taken = buildings::Landmarks { osm_ways: theirs.osm_ways, osm_relations: theirs.osm_relations };
            let mut ms = Vec::new();
            for path in &microsoft {
                ms.extend(building::record::decode_footprints(&bytes(path)?).map_err(|e| format!("{}: {e}", path.display()))?);
            }
            let text = String::from_utf8_lossy(&bytes(&obstacles)?).into_owned();
            let obstacles: Vec<dof::Obstacle> = text.lines().map(dof::parse).collect::<Result<Vec<_>, _>>()?.into_iter().flatten().collect();
            let ground = landmark_ground::Ground::new(&terrain, leaf_level)?;
            laps::lap("buildings: read");
            let overrides: Vec<buildings::Override> = match &overrides {
                Some(path) => serde_json::from_str(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))?,
                None => Vec::new(),
            };
            let given = buildings::Given {
                block,
                overrides: overrides.iter().map(|o| (o.way, o.height)).collect(),
                osm: building::record::decode_footprints(&bytes(&osm)?).map_err(|e| format!("{}: {e}", osm.display()))?,
                microsoft: ms,
                runways: serde_json::from_str(&read(&runways)?).map_err(|e| format!("{}: {e}", runways.display()))?,
                obstacles,
                landmarks: taken,
                plans: buildings::Plans::from_triangles(theirs.triangles),
                ground: &ground,
                lidar: &lidar,
                geoid18: &geoid18,
                roof_class,
            };
            let (made, done) = buildings::heights(given)?;
            fs::write(&out, building::record::encode_buildings(&made)).map_err(|e| format!("{}: {e}", out.display()))?;
            write(&report, &done)
        }
        #[cfg(tool_spans)]
        Command::Spans { bounds: edges, jurisdiction, terrain, leaf_level, inventory, year, geoid18, survey, step, landmark, profile, cable_spans, out, osm: map, lidar } => {
            let taken: Vec<i64> = landmark.iter().map(|path| Ok(Bridge::from_json(&read(path)?)?.sources.osm.ways)).collect::<Result<Vec<_>, String>>()?.concat();
            let region = bounds(&edges)?;
            let ground = landmark_ground::Ground::new(&terrain, leaf_level)?;
            let given = spans::Given {
                osm: &map,
                snapshot: mapfile::snapshot_date(&map)?,
                attribution: landmark::osm::ATTRIBUTION.to_string(),
                jurisdiction: road::Jurisdiction::named(&jurisdiction)?,
                region: source::Bounds { south: region.south, west: region.west, north: region.north, east: region.east },
                ground: &ground,
                inventory: &inventory,
                year,
                lidar: &lidar,
                survey,
                geoid18: &geoid18,
                step,
                profiles: &profile,
                cable_spans: cable_spans.as_deref(),
                taken: &taken,
            };
            let (spans, notes) = spans::measure(given)?;
            for note in notes {
                eprintln!("surveyor spans: {note}");
            }
            write(&out, &spans)
        }
        #[cfg(tool_bridge)]
        Command::Profile { bridge, geoid18, survey: survey_name, out, lidar } => {
            let bridge = Bridge::from_json(&read(&bridge)?)?;
            let points: Vec<Geodetic> = bridge.sections.iter().map(|s| geodesy::from_ecef(s.position())).collect();
            let axis = Axis::new(&points, bridge.sections[0].station);
            let survey = lidar::near(&lidar, &points, STRIP[1] + 1.0, &geoid18)?;
            let noise = |class: u8| class == lidar::class::LOW_NOISE || class == lidar::class::HIGH_NOISE;
            let locals: Vec<measure::Local> = measure::locals(&axis, &survey.returns)
                .into_iter()
                .filter(|l| !noise(l.class) && l.offset.abs() >= STRIP[0] && l.offset.abs() <= STRIP[1])
                .collect();
            let samples = bridge
                .deck()
                .map(|section| {
                    let side = |sign: f64| {
                        let heights: Vec<f64> = locals
                            .iter()
                            .filter(|l| (l.station - section.station).abs() < bridge.step / 2.0 && l.offset * sign > 0.0)
                            .map(|l| l.height)
                            .collect();
                        let returns = heights.len() as u32;
                        (measure::median(heights).filter(|_| returns >= MIN_RETURNS), returns)
                    };
                    let ((left, left_returns), (right, right_returns)) = (side(-1.0), side(1.0));
                    Sample { station: section.station, left, left_returns, right, right_returns }
                })
                .collect();
            write(&out, &Profile { survey: survey_name, crs: survey.crs, strip: STRIP, samples })
        }
    }
}

fn main() {
    if let Err(message) = run(Cli::parse().command) {
        eprintln!("surveyor: {message}");
        std::process::exit(1);
    }
}
