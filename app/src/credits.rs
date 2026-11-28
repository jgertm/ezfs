//! Whose work the simulator is made from: the credits the build gathers
//! (`//credits:credits`, credits/gather.py) from the credit record of
//! each source module under `third_party/` and from the crates linked
//! into this page. Nothing here names a source.
//!
//! The page shows them in two places. The Credits menu lists every
//! source with its provider, licence, what it is used for and, where
//! its licence asks, how the build changed it, and the crates. Beside the control that opens it, at all times, stand the
//! credits whose licence prescribes their words and wants them seen
//! without anyone having to look for them (`attribution`):
//! OpenStreetMap's. README, "Credits".

use serde::Deserialize;

use crate::menus::{escape, frame};

/// Where the build puts them.
pub const PATH: &str = "credits/credits.json";

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Credits {
    pub sources: Vec<Source>,
    pub crates: Vec<Crate>,
}

/// Something the build downloads and the simulator is made from.
#[derive(Clone, Debug, Deserialize)]
pub struct Source {
    /// The module under `third_party/` that pins it.
    pub module: String,
    pub name: String,
    pub provider: String,
    pub licence: String,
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
#[derive(Clone, Debug, Deserialize)]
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

/// The Credits menu.
pub fn menu(credits: &Credits) -> String {
    let sources: String = credits
        .sources
        .iter()
        .map(|s| {
            let licence = match &s.licence_url {
                Some(address) => link(address, &s.licence),
                None => escape(&s.licence),
            };
            let prescribed = prescribed(s).map(|credit| format!(r#"<div class="credit">{credit}</div>"#)).unwrap_or_default();
            let changes = s.changes.as_ref().map(|c| format!(r#"<div class="dim">{}</div>"#, escape(c))).unwrap_or_default();
            format!(
                r#"<li data-module="{}"><b>{}</b>{prescribed}<div>{}</div>{changes}<div class="dim">{} · {licence}</div><div class="dim">{}</div></li>"#,
                escape(&s.module),
                link(&s.url, &s.name),
                escape(&s.used_for),
                escape(&s.provider),
                // The address spelled out too: a picture of the page has no links.
                escape(s.url.trim_start_matches("https://")),
            )
        })
        .collect();
    let crates: String = credits
        .crates
        .iter()
        .map(|c| format!("<li>{} {} <span>{}</span></li>", escape(&c.name), escape(&c.version), escape(&c.licence)))
        .collect();
    let body = format!(
        r#"<p class="dim">The world is built from these. Each is credited as its licence asks.</p><ul class="credits">{sources}</ul><details><summary>{} Rust crates are linked into this page</summary><ul class="crates dim">{crates}</ul></details>"#,
        credits.crates.len(),
    );
    frame(crate::menus::title(input::Menu::Credits), "", &body, false)
}
