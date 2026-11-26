//! Finds an airport in the tables of the FAA's airport data.

use std::path::Path;

use landmark::faa::{End, FOOT, Facility, Items, Runway};

/// The rows of a table whose `ARPT_ID` is `ident`. The tables are
/// comma-separated with a first line of column names, in Latin-1.
fn rows(path: &Path, ident: &str) -> Result<Vec<Items>, String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let bytes = std::fs::read(path).map_err(|e| describe(&e))?;
    // Latin-1: every byte is the character of its number.
    let text: String = bytes.iter().map(|&b| b as char).collect();
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(text.as_bytes());
    let headers = reader.headers().map_err(|e| describe(&e))?.clone();
    let mut found = Vec::new();
    for row in reader.records() {
        let row = row.map_err(|e| describe(&e))?;
        let items: Items = headers.iter().zip(row.iter()).map(|(name, value)| (name.to_string(), value.trim().to_string())).collect();
        if items.get("ARPT_ID").is_some_and(|id| id == ident) {
            found.push(items);
        }
    }
    Ok(found)
}

fn text(items: &Items, name: &str) -> Result<String, String> {
    items.get(name).cloned().ok_or(format!("no column {name}"))
}

fn some(items: &Items, name: &str) -> Result<Option<String>, String> {
    Ok(Some(text(items, name)?).filter(|v| !v.is_empty()))
}

fn number(items: &Items, name: &str) -> Result<Option<f64>, String> {
    some(items, name)?.map(|v| v.parse().map_err(|_| format!("{name} is {v:?}"))).transpose()
}

fn needed(items: &Items, name: &str) -> Result<f64, String> {
    number(items, name)?.ok_or(format!("{name} is empty"))
}

/// The record of the airport the FAA calls `ident` (`PAO`), from the
/// three tables: `APT_BASE.csv`, `APT_RWY.csv` and `APT_RWY_END.csv`.
pub fn facility(base: &Path, runways: &Path, ends: &Path, ident: &str) -> Result<Facility, String> {
    let mut bases = rows(base, ident)?;
    let items = match bases.len() {
        1 => bases.remove(0),
        n => return Err(format!("{}: {n} airports called {ident}", base.display())),
    };
    let all_ends = rows(ends, ident)?;
    let end = |runway: &str, id: &str| -> Result<End, String> {
        let items = all_ends
            .iter()
            .find(|e| e.get("RWY_ID").is_some_and(|r| r == runway) && e.get("RWY_END_ID").is_some_and(|e| e == id))
            .ok_or(format!("{}: no end {id} of runway {runway}", ends.display()))?
            .clone();
        Ok(End {
            id: id.to_string(),
            lat: number(&items, "LAT_DECIMAL")?,
            lon: number(&items, "LONG_DECIMAL")?,
            elevation: number(&items, "RWY_END_ELEV")?.map(|feet| feet * FOOT),
            true_alignment: number(&items, "TRUE_ALIGNMENT")?,
            displaced: number(&items, "DISPLACED_THR_LEN")?.unwrap_or(0.0) * FOOT,
            markings: text(&items, "RWY_MARKING_TYPE_CODE")?,
            glide_slope_indicator: some(&items, "VGSI_CODE")?.filter(|code| code != "N"),
            glide_angle: number(&items, "VISUAL_GLIDE_PATH_ANGLE")?,
            threshold_crossing_height: number(&items, "THR_CROSSING_HGT")?.map(|feet| feet * FOOT),
            end_identifier_lights: text(&items, "RWY_END_LGTS_FLAG")? == "Y",
            approach_lights: some(&items, "APCH_LGT_SYSTEM_CODE")?,
            right_traffic: text(&items, "RIGHT_HAND_TRAFFIC_PAT_FLAG")? == "Y",
            items,
        })
    };
    let runways = rows(runways, ident)?
        .into_iter()
        .map(|items| {
            let id = text(&items, "RWY_ID")?;
            Ok(Runway {
                length: needed(&items, "RWY_LEN")? * FOOT,
                width: needed(&items, "RWY_WIDTH")? * FOOT,
                surface: text(&items, "SURFACE_TYPE_CODE")?,
                edge_lights: some(&items, "RWY_LGT_CODE")?.filter(|code| code != "NONE"),
                ends: id.split('/').map(|e| end(&id, e)).collect::<Result<_, String>>()?,
                id,
                items,
            })
        })
        .collect::<Result<Vec<_>, String>>()
        .map_err(|e| format!("{ident}: {e}"))?;
    (|| {
        Ok(Facility {
            cycle: text(&items, "EFF_DATE")?,
            ident: ident.to_string(),
            icao: some(&items, "ICAO_ID")?,
            name: text(&items, "ARPT_NAME")?,
            city: text(&items, "CITY")?,
            state: text(&items, "STATE_CODE")?,
            lat: needed(&items, "LAT_DECIMAL")?,
            lon: needed(&items, "LONG_DECIMAL")?,
            elevation: needed(&items, "ELEV")? * FOOT,
            beacon: some(&items, "BCN_LENS_COLOR")?,
            beacon_schedule: some(&items, "BCN_LGT_SKED")?,
            tower: some(&items, "TWR_TYPE_CODE")?.filter(|code| code.starts_with("ATCT")),
            segmented_circle: text(&items, "SEG_CIRCLE_MKR_FLAG")?.starts_with('Y'),
            wind_indicator: some(&items, "WIND_INDCR_FLAG")?.filter(|flag| flag.starts_with('Y')),
            runways,
            items,
        })
    })()
    .map_err(|e: String| format!("{}: {ident}: {e}", base.display()))
}
