//! Finds a bridge in a state's file of the National Bridge Inventory.

use std::collections::BTreeMap;
use std::path::Path;

use landmark::nbi::{self, Record, Structure};

/// The record of `structure` (item 8, compared without its blanks) in a
/// state's delimited file of `year`. The file is comma-separated, with
/// text in single quotes and a first line of column names.
pub fn record(path: &Path, year: u32, structure: &str) -> Result<Record, String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let squeeze = |s: &str| s.split_whitespace().collect::<String>();
    let mut reader = csv::ReaderBuilder::new()
        .quote(b'\'')
        .flexible(true)
        .from_path(path)
        .map_err(|e| describe(&e))?;
    let headers = reader.headers().map_err(|e| describe(&e))?.clone();
    let mut found = Vec::new();
    for row in reader.records() {
        let row = row.map_err(|e| describe(&e))?;
        let items: BTreeMap<String, String> = headers
            .iter()
            .zip(row.iter())
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        // Item 5A: 1 is the record of the route on the structure; a
        // route under it has a record of its own, with a 2 or a letter.
        let on = items.get("RECORD_TYPE_005A").is_some_and(|v| v.trim() == "1");
        if on && items.get("STRUCTURE_NUMBER_008").is_some_and(|n| squeeze(n) == squeeze(structure)) {
            found.push(items);
        }
    }
    let items = match found.len() {
        1 => found.remove(0),
        n => return Err(describe(&format!("{n} records of structure {structure}"))),
    };
    decode(year, items).map_err(|e| describe(&format!("structure {structure}: {e}")))
}

/// Every record of a route on a structure (item 5A coded 1) in a
/// state's file of `year` that decodes, with what item 54 says of what
/// passes under it: the least clearance, m, and the reference feature,
/// H a road, R a railway, N neither. Records that do not decode, a few
/// with items missing, are left out and counted.
pub fn records(path: &Path, year: u32) -> Result<(Vec<(Record, Option<f64>, String)>, usize), String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let mut reader = csv::ReaderBuilder::new()
        .quote(b'\'')
        .flexible(true)
        .from_path(path)
        .map_err(|e| describe(&e))?;
    let headers = reader.headers().map_err(|e| describe(&e))?.clone();
    let (mut out, mut refused) = (Vec::new(), 0);
    for row in reader.records() {
        let row = row.map_err(|e| describe(&e))?;
        let items: BTreeMap<String, String> = headers
            .iter()
            .zip(row.iter())
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        if !items.get("RECORD_TYPE_005A").is_some_and(|v| v.trim() == "1") {
            continue;
        }
        let reference = items.get("VERT_CLR_UND_REF_054A").map(|v| v.trim().to_string()).unwrap_or_default();
        let clearance = items.get("VERT_CLR_UND_054B").and_then(|v| v.trim().parse::<f64>().ok()).filter(|&c| c > 0.0 && reference != "N");
        match decode(year, items) {
            Ok(mut record) => {
                record.items.clear();
                out.push((record, clearance, reference));
            }
            Err(_) => refused += 1,
        }
    }
    Ok((out, refused))
}

fn decode(year: u32, items: BTreeMap<String, String>) -> Result<Record, String> {
    let text = |name: &str| -> Result<String, String> {
        items.get(name).map(|v| v.trim().to_string()).ok_or(format!("no column {name}"))
    };
    let number = |name: &str| -> Result<f64, String> {
        let value = text(name)?;
        value.parse().map_err(|_| format!("{name} is {value:?}"))
    };
    let whole = |name: &str| number(name).map(|v| v as u32);
    let structure = |kind: &str, design: &str| -> Result<Structure, String> {
        // The design is two digits; some states drop the leading zero.
        let (material_code, design_code) = (text(kind)?, format!("{:0>2}", text(design)?));
        Ok(Structure {
            material: nbi::material(&material_code).ok_or(format!("{kind} is {material_code}"))?.to_string(),
            design: nbi::design(&design_code).ok_or(format!("{design} is {design_code}"))?.to_string(),
            material_code,
            design_code,
        })
    };
    let approach_spans = whole("APPR_SPANS_046")?;
    // Item 38: 1 where the Coast Guard controls navigation under the bridge.
    let navigable = text("NAVIGATION_038")? == "1";
    let skew = number("DEGREES_SKEW_034")?;
    Ok(Record {
        year,
        state: text("STATE_CODE_001")?,
        structure_number: items.get("STRUCTURE_NUMBER_008").cloned().unwrap_or_default(),
        features_intersected: text("FEATURES_DESC_006A")?,
        facility_carried: text("FACILITY_CARRIED_007")?,
        location: text("LOCATION_009")?,
        lat: nbi::degrees(&text("LAT_016")?).ok_or("no latitude")?,
        lon: -nbi::degrees(&text("LONG_017")?).ok_or("no longitude")?,
        year_built: whole("YEAR_BUILT_027")?,
        lanes_on: whole("TRAFFIC_LANES_ON_028A")?,
        lanes_under: whole("TRAFFIC_LANES_UND_028B")?,
        skew: (skew != 99.0).then_some(skew),
        navigation_vertical_clearance: navigable.then(|| number("NAV_VERT_CLR_MT_039")).transpose()?,
        navigation_horizontal_clearance: navigable.then(|| number("NAV_HORR_CLR_MT_040")).transpose()?,
        main: structure("STRUCTURE_KIND_043A", "STRUCTURE_TYPE_043B")?,
        approach: (approach_spans > 0)
            .then(|| structure("APPR_KIND_044A", "APPR_TYPE_044B"))
            .transpose()?,
        main_spans: whole("MAIN_UNIT_SPANS_045")?,
        approach_spans,
        max_span: number("MAX_SPAN_LEN_MT_048")?,
        structure_length: number("STRUCTURE_LEN_MT_049")?,
        left_sidewalk: number("LEFT_CURB_MT_050A")?,
        right_sidewalk: number("RIGHT_CURB_MT_050B")?,
        roadway_width: number("ROADWAY_WIDTH_MT_051")?,
        deck_width: number("DECK_WIDTH_MT_052")?,
        approach_roadway_width: number("APPR_WIDTH_MT_032")?,
        median_code: text("MEDIAN_CODE_033")?,
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_is_decoded_in_metres_and_degrees() {
        let items = [
            ("STATE_CODE_001", "06"),
            ("STRUCTURE_NUMBER_008", "      35 0038  "),
            ("FEATURES_DESC_006A", "SAN FRANCISCO BAY-SOUTH"),
            ("FACILITY_CARRIED_007", "STATE ROUTE 84"),
            ("LOCATION_009", "04-SM-084-R29.25-MLP"),
            ("LAT_016", "37295694"),
            ("LONG_017", "122074218"),
            ("YEAR_BUILT_027", "1981"),
            ("TRAFFIC_LANES_ON_028A", "6"),
            ("TRAFFIC_LANES_UND_028B", "0"),
            ("DEGREES_SKEW_034", "0"),
            ("NAVIGATION_038", "1"),
            ("NAV_VERT_CLR_MT_039", "25.9"),
            ("NAV_HORR_CLR_MT_040", "61"),
            ("STRUCTURE_KIND_043A", "4"),
            ("STRUCTURE_TYPE_043B", "05"),
            ("APPR_KIND_044A", "1"),
            ("APPR_TYPE_044B", "5"),
            ("MAIN_UNIT_SPANS_045", "15"),
            ("APPR_SPANS_046", "70"),
            ("MAX_SPAN_LEN_MT_048", "103.6"),
            ("STRUCTURE_LEN_MT_049", "2621.3"),
            ("LEFT_CURB_MT_050A", "0"),
            ("RIGHT_CURB_MT_050B", "2.4"),
            ("ROADWAY_WIDTH_MT_051", "21.3"),
            ("DECK_WIDTH_MT_052", "25.9"),
            ("APPR_WIDTH_MT_032", "21.9"),
            ("MEDIAN_CODE_033", "3"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let record = decode(2025, items).unwrap();
        assert_eq!(record.spans(), 85);
        assert_eq!(record.main.material, "steel continuous");
        assert_eq!(record.approach.as_ref().unwrap().design, "box beam or girders, multiple");
        assert_eq!(record.navigation_vertical_clearance, Some(25.9));
        assert!((record.lon + 122.128_383).abs() < 1e-6, "{}", record.lon);
        assert_eq!(record.skew, Some(0.0));
    }
}
