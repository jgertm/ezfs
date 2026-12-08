//! Writes the index of the airports a flight can start at
//! (`airfield::index`, which has the file's format) from the FAA's
//! airport data (third_party/faa_nasr): every airport with a
//! four-letter location indicator and a runway with both ends
//! surveyed, whose ends the build can take exactly to WGS 84 and has
//! terrain under.
//!
//! The record's positions are NAD 83 and its elevations feet above
//! NAVD 88 (third_party/faa_nasr/MODULE.bazel), which is so for the
//! airports of the United States: of the others it lists, in Canada,
//! the Caribbean and the Pacific, it does not say. So an airport is
//! taken from it only where both hold and the build has what converts
//! them: in the United States, inside GEOID18, which relates NAVD 88 to
//! NAD 83's ellipsoid, and whose NAD 83 is the 2011 adjustment that
//! `geodesy::nad83_to_wgs84` takes to WGS 84. That is the conterminous
//! states. Alaska (GEOID12B), Hawaii and the territories (NAD 83 PA11
//! and MA11, on plates of their own) wait for their own conversions:
//! README, World, "What is still simplified".
//!
//! An end's height is its published elevation, or the airport's where
//! the end has none, plus GEOID18 there, taken to WGS 84 with the
//! position. Water runways, and runways without both ends' positions
//! or a width, are left out; an airport left with none is too. A
//! runway is kept only if the terrain the build ships (its index's
//! root: the tile sets and their roots) holds both its ends.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use clap::Parser;
use geodesy::Geodetic;
use airfield::index::{End, Entry, Index, Runway};
use terrain_format::TileId;

/// A foot, m: the international foot, which the FAA's data is in.
const FOOT: f64 = 0.3048;

#[derive(Parser)]
#[command(about = "Writes the index of airports flights can start at, from the FAA's airport data")]
struct Args {
    /// The tables of one cycle of the FAA's airport data: APT_BASE.csv,
    /// APT_RWY.csv and APT_RWY_END.csv.
    #[arg(long)]
    base: PathBuf,
    #[arg(long)]
    runways: PathBuf,
    #[arg(long)]
    ends: PathBuf,
    /// GEOID18, as a GeoTIFF.
    #[arg(long)]
    geoid18: PathBuf,
    /// The root of the terrain's index, terrain.json.
    #[arg(long)]
    terrain: PathBuf,
    #[arg(long)]
    out: PathBuf,
}

/// A table: its column names, and its rows of trimmed values.
struct Table {
    path: PathBuf,
    columns: HashMap<String, usize>,
    rows: Vec<Vec<String>>,
}

impl Table {
    /// Reads a table of the airport data: comma-separated with a first
    /// line of column names, in Latin-1.
    fn read(path: &Path) -> Result<Table, String> {
        let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let bytes = std::fs::read(path).map_err(|e| describe(&e))?;
        // Latin-1: every byte is the character of its number.
        let text: String = bytes.iter().map(|&b| b as char).collect();
        let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(text.as_bytes());
        let columns = reader.headers().map_err(|e| describe(&e))?.iter().enumerate().map(|(n, name)| (name.to_string(), n)).collect();
        let rows = reader
            .records()
            .map(|row| row.map(|row| row.iter().map(|v| v.trim().to_string()).collect()).map_err(|e| describe(&e)))
            .collect::<Result<_, _>>()?;
        Ok(Table { path: path.to_owned(), columns, rows })
    }

    /// A column's place, or an error naming the table.
    fn column(&self, name: &str) -> Result<usize, String> {
        self.columns.get(name).copied().ok_or(format!("{}: no column {name}", self.path.display()))
    }
}

/// A row's value in a column, or "" where the row is short.
fn get<'a>(row: &'a [String], column: usize) -> &'a str {
    row.get(column).map_or("", String::as_str)
}

/// A number, or None for an empty value.
fn number(row: &[String], column: usize, name: &str) -> Result<Option<f64>, String> {
    match get(row, column) {
        "" => Ok(None),
        v => v.parse().map(Some).map_err(|_| format!("{name} is {v:?}")),
    }
}

/// `value` to `places` decimal places: the number nearest that
/// decimal, which JSON then writes with no more digits.
fn round(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale).round() / scale
}

/// Whether the terrain holds a point: whether a root tile of one of its
/// sets contains it.
fn in_terrain(terrain: &terrain_format::Index, lat: f64, lon: f64) -> bool {
    terrain.sets.iter().any(|set| {
        let tile = TileId::containing(set.root_level, lat, lon);
        set.roots.contains_key(&(tile.x, tile.y))
    })
}

fn run(args: &Args) -> Result<Index, String> {
    let text = std::fs::read_to_string(&args.terrain).map_err(|e| format!("{}: {e}", args.terrain.display()))?;
    let terrain = terrain_format::Index::from_json(&text).map_err(|e| format!("{}: {e:?}", args.terrain.display()))?;
    let geoid18 = source::load(&args.geoid18, source::Bounds::WORLD)?.ok_or(format!("{}: no grid", args.geoid18.display()))?;
    laps::lap("geoid and terrain");
    let (base, runways, ends) = std::thread::scope(|scope| {
        let [base, runways, ends] = [&args.base, &args.runways, &args.ends].map(|path| scope.spawn(move || Table::read(path)));
        let join = |t: std::thread::ScopedJoinHandle<'_, Result<Table, String>>| t.join().expect("reading a table");
        (join(base), join(runways), join(ends))
    });
    let (base, runways, ends) = (base?, runways?, ends?);
    laps::lap("tables");

    // The airports, by site number, that may be in the index.
    let [site, kind, status, country, ident, icao, name, elevation, cycle] =
        ["SITE_NO", "SITE_TYPE_CODE", "ARPT_STATUS", "COUNTRY_CODE", "ARPT_ID", "ICAO_ID", "ARPT_NAME", "ELEV", "EFF_DATE"].map(|c| base.column(c));
    let [site, kind, status, country, ident, icao, name, elevation, cycle] = [site?, kind?, status?, country?, ident?, icao?, name?, elevation?, cycle?];
    let mut airports: BTreeMap<&str, (Entry, f64)> = BTreeMap::new();
    let mut cycles = std::collections::BTreeSet::new();
    for row in &base.rows {
        cycles.insert(get(row, cycle));
        // An airport (not a heliport, seaplane base, gliderport,
        // ultralight park or balloonport), operational.
        if get(row, kind) != "A" || get(row, status) != "O" || get(row, country) != "US" {
            continue;
        }
        let Some(code) = airfield::index::code(get(row, icao)) else { continue };
        let feet = number(row, elevation, "ELEV")?.ok_or(format!("{}: no elevation", get(row, ident)))?;
        let entry = Entry { icao: code, ident: get(row, ident).into(), name: get(row, name).into(), runways: Vec::new() };
        airports.insert(get(row, site), (entry, feet * FOOT));
    }
    let source = match cycles.into_iter().collect::<Vec<_>>().as_slice() {
        [one] => format!("FAA NASR {one}"),
        many => return Err(format!("{}: of {} cycles", args.base.display(), many.len())),
    };

    // Each end, by site, runway and end.
    let [e_site, e_runway, e_end, e_lat, e_lon, e_elevation, e_displaced] =
        ["SITE_NO", "RWY_ID", "RWY_END_ID", "LAT_DECIMAL", "LONG_DECIMAL", "RWY_END_ELEV", "DISPLACED_THR_LEN"].map(|c| ends.column(c));
    let [e_site, e_runway, e_end, e_lat, e_lon, e_elevation, e_displaced] = [e_site?, e_runway?, e_end?, e_lat?, e_lon?, e_elevation?, e_displaced?];
    let by_end: HashMap<(&str, &str, &str), &Vec<String>> =
        ends.rows.iter().filter(|row| airports.contains_key(get(row, e_site))).map(|row| ((get(row, e_site), get(row, e_runway), get(row, e_end)), row)).collect();

    let [r_site, r_id, r_width, r_surface] = ["SITE_NO", "RWY_ID", "RWY_WIDTH", "SURFACE_TYPE_CODE"].map(|c| runways.column(c));
    let [r_site, r_id, r_width, r_surface] = [r_site?, r_id?, r_width?, r_surface?];
    let mut outside = 0;
    for row in &runways.rows {
        let Some((airport, field)) = airports.get_mut(get(row, r_site)) else { continue };
        let id = get(row, r_id);
        let Some((a, b)) = id.split_once('/') else { continue };
        let Some(width) = number(row, r_width, "RWY_WIDTH")? else { continue };
        if get(row, r_surface).split('-').any(|s| s == "WATER") {
            continue;
        }
        let mut placed = Vec::new();
        for end_id in [a, b] {
            let Some(end) = by_end.get(&(get(row, r_site), id, end_id)) else { break };
            let (Some(lat), Some(lon)) = (number(end, e_lat, "LAT_DECIMAL")?, number(end, e_lon, "LONG_DECIMAL")?) else { break };
            let elevation = number(end, e_elevation, "RWY_END_ELEV")?.map_or(*field, |feet| feet * FOOT);
            // Where GEOID18 does not reach, NAVD 88 is not what the
            // heights are in, nor NAD 83(2011) what the positions are.
            let Some(geoid) = geoid18.at(lat, lon) else { break };
            let at = geodesy::nad83_to_wgs84(Geodetic::from_degrees(lat, lon, elevation + geoid));
            let (lat, lon) = (at.lat.to_degrees(), at.lon.to_degrees());
            if !in_terrain(&terrain, lat, lon) {
                outside += 1;
                break;
            }
            placed.push(End {
                id: end_id.into(),
                lat: round(lat, 7),
                lon: round(lon, 7),
                height: round(at.height, 2),
                displaced: round(number(end, e_displaced, "DISPLACED_THR_LEN")?.unwrap_or(0.0) * FOOT, 2),
            });
        }
        if let Ok(ends) = <[End; 2]>::try_from(placed) {
            airport.runways.push(Runway { width: round(width * FOOT, 2), ends });
        }
    }
    laps::lap("runways");

    let mut entries: Vec<Entry> = airports.into_values().map(|(entry, _)| entry).filter(|entry| !entry.runways.is_empty()).collect();
    entries.sort_by(|a, b| a.icao.cmp(&b.icao));
    if let Some(pair) = entries.windows(2).find(|pair| pair[0].icao == pair[1].icao) {
        return Err(format!("{} is both {} and {}", pair[0].icao, pair[0].ident, pair[1].ident));
    }
    eprintln!(
        "{} airports, {} runways; {outside} runway ends outside the terrain",
        entries.len(),
        entries.iter().map(|e| e.runways.len()).sum::<usize>()
    );
    Ok(Index { source, airports: entries })
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let index = run(&args)?;
    let json = serde_json::to_string(&index).map_err(|e| e.to_string())?;
    std::fs::write(&args.out, json + "\n").map_err(|e| format!("{}: {e}", args.out.display()))?;
    laps::lap("written");
    Ok(())
}
