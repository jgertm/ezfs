//! What covers the ground of a use of the land, region by region:
//! `assets/ground/styles.json`.

use ground_ramp::Mix;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: u32,
    #[serde(rename = "about")]
    _about: String,
    regions: Vec<Region>,
}

/// The shares are `ground_ramp::Mix`es.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub name: String,
    #[serde(rename = "about")]
    _about: String,
    #[serde(rename = "sources")]
    _sources: Vec<String>,
    /// South, west, north and east, degrees.
    pub area: Option<[f64; 4]>,
    pub homes: Mix,
    pub shops: Mix,
    pub works: Mix,
    pub campus: Mix,
}

pub fn parse(json: &str) -> Result<Vec<Region>, String> {
    let file: File = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if file.format != 1 {
        return Err(format!("format {}, not 1", file.format));
    }
    if file.regions.last().is_none_or(|last| last.area.is_some()) {
        return Err("the last region must hold everywhere".into());
    }
    for region in &file.regions {
        for mix in [region.homes, region.shops, region.works, region.campus] {
            if mix.iter().any(|share| *share < 0.0) || (mix.iter().sum::<f32>() - 1.0).abs() > 1e-3 {
                return Err(format!("{}: shares {mix:?} do not add up to 1", region.name));
            }
        }
    }
    Ok(file.regions)
}

pub fn region_of(regions: &[Region], lat: f64, lon: f64) -> &Region {
    regions
        .iter()
        .find(|r| r.area.is_none_or(|[s, w, n, e]| (s..=n).contains(&lat) && (w..=e).contains(&lon)))
        .expect("the last region holds everywhere")
}
