//! Measures landmarks from source data. See `landmark/defs.bzl` for the
//! rules that run it, and `landmark` for what it writes.

mod axis;
mod datum;
mod lidar;
mod measure;
mod nbi;
mod osm;

use std::fs;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use geodesy::Geodetic;
use landmark::bridge::{Bridge, FORMAT, LidarSource, OsmSource, Sources};
use landmark::osm::{Bounds, Extract};
use landmark::profile::{MIN_RETURNS, Profile, Sample};
use serde::Serialize;

use axis::Axis;
use datum::Nad83;

#[derive(Parser)]
#[command(about = "Measures landmarks from OpenStreetMap, lidar and the National Bridge Inventory")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Cut everything mapped in a box out of an OpenStreetMap file.
    OsmExtract {
        /// South, west, north and east edges, degrees: --bounds=37,-123,38,-122.
        #[arg(long, value_delimiter = ',', allow_negative_numbers = true)]
        bounds: Vec<f64>,
        #[arg(long)]
        out: PathBuf,
        /// An OpenStreetMap file, .osm.pbf.
        osm: PathBuf,
    },
    /// Count what a region has mapped that could be a landmark.
    OsmCensus {
        /// South, west, north and east edges, degrees; the whole file without.
        #[arg(long, value_delimiter = ',', allow_negative_numbers = true)]
        bounds: Option<Vec<f64>>,
        #[arg(long)]
        out: PathBuf,
        osm: PathBuf,
    },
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

fn run(command: Command) -> Result<(), String> {
    match command {
        Command::OsmExtract { bounds: edges, out, osm } => write(&out, &osm::extract(&osm, bounds(&edges)?)?),
        Command::OsmCensus { bounds: edges, out, osm } => {
            let bounds = edges.as_deref().map(bounds).transpose()?;
            write(&out, &osm::census(&osm, bounds)?)
        }
        Command::NbiRecord { year, structure, out, inventory } => write(&out, &nbi::record(&inventory, year, &structure)?),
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
            let extract = Extract::from_json(&read(&osm)?)?;
            let inventory = inventory
                .map(|path| landmark::nbi::Record::from_json(&read(&path)?))
                .transpose()?;
            let mapped = measure::mapped_axis(&extract, &carriageways, step)?;
            // The map may be some metres off, along and across.
            let line = mapped.extended(approach + 100.0, step).points();
            let survey = lidar::near(&lidar, &line, measure::REACH + 15.0, &geoid18)?;
            if survey.adjustment != Nad83::Adjustment2011 {
                return Err(format!("{}: a bridge is placed only by a survey in NAD 83(2011)", survey.crs));
            }
            let (axis, length) = measure::surveyed_axis(&mapped, &survey.returns, step, approach)?;
            let locals = measure::locals(&axis, &survey.returns);
            let (sections, unsurveyed) = measure::sections(&locals, &axis, length, step)?;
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
                piers: measure::piers(&locals, &sections),
                poles: pole_class.map(|class| measure::poles(&locals, &sections, class)).unwrap_or_default(),
                barriers: measure::barriers(&locals, &sections, step),
                markings: measure::markings(&locals, &sections, step),
                sections,
                unsurveyed,
                ways,
                inventory,
            };
            write(&out, &bridge)
        }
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
