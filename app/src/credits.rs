//! Whose work the simulator is made from: the credits the build gathers
//! (`//credits:credits`, credits/gather.py) from the credit record of
//! each source module under `third_party/` and from the crates linked
//! into this page. Nothing here names a source.
//!
//! The shared GPU UI shows them in two places. The Credits menu lists every
//! source with its provider, licence, what it is used for and, where
//! its licence asks, how the build changed it, and the crates. Beside the control that opens it, at all times, stand the
//! credits whose licence prescribes their words and wants them seen
//! without anyone having to look for them (`attribution`):
//! OpenStreetMap's. README, "Credits".

use serde::Deserialize;

use crate::menus::escape;

/// Where the build puts them.
pub const PATH: &str = "credits/credits.json";

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize)]
pub struct Credits {
    pub sources: Vec<Source>,
    pub crates: Vec<Crate>,
}

/// Something the build downloads and the simulator is made from.
#[derive(Clone, Debug, Deserialize, serde::Serialize)]
pub struct Source {
    /// The module under `third_party/` that pins it.
    pub module: String,
    pub name: String,
    pub provider: String,
    pub licence: String,
    /// Its short name, for the Credits menu's column (`credits/gather.py`).
    pub licence_short: String,
    pub licence_url: Option<String>,
    pub url: String,
    /// What the simulator uses it for.
    #[serde(rename = "use")]
    pub used_for: String,
    /// How the build changes it, where its licence asks that be said.
    pub changes: Option<String>,
    /// The credit its licence prescribes, and where that must link.
    pub attribution: Option<String>,
    pub attribution_url: Option<String>,
}

/// A third-party crate linked into the page.
#[derive(Clone, Debug, Deserialize, serde::Serialize)]
pub struct Crate {
    pub name: String,
    pub version: String,
    pub licence: String,
}

fn link(address: &str, text: &str) -> String {
    format!(r#"<a href="{}" target="_blank" rel="noopener">{}</a>"#, escape(address), escape(text))
}

/// The prescribed credit of a source, linked as its licence asks.
fn prescribed(source: &Source) -> Option<String> {
    Some(link(source.attribution_url.as_ref()?, source.attribution.as_ref()?))
}

/// The credits that are always on the page, beside the control.
pub fn notices(credits: &Credits) -> String {
    credits.sources.iter().filter_map(prescribed).collect::<Vec<_>>().join(" · ")
}
