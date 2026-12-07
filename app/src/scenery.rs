//! Game elements: landmarks that are not true to the world, each drawn
//! in place of a real one while its setting is on (`settings`). With the
//! setting off, the real landmark is drawn and the element is not.
//! README, "What is still simplified", lists each element.

use landmark::index::Entry;

pub struct Element {
    /// The setting's key in the address.
    pub key: &'static str,
    /// The start of the paths of the element's levels.
    pub drawn: &'static str,
    /// The start of the paths of the levels of the landmark it replaces.
    pub replaced: &'static str,
    /// Its collision volume, `sim::obstacle::Tube` as JSON.
    pub solid: &'static str,
}

/// The fly-through tunnel along SLAC's Klystron Gallery
/// (landmark/tunnel/README.md).
pub const SLAC_TUNNEL: Element = Element {
    key: "slac-tunnel",
    drawn: "assets/landmarks/slac_tunnel.",
    replaced: "assets/landmarks/klystron_gallery.",
    solid: "assets/landmarks/slac_tunnel.solid.json",
};

/// Whether a landmark is left out with the element `on` or off.
pub fn hidden(entry: &Entry, element: &Element, on: bool) -> bool {
    let path = entry.levels.first().map_or("", |l| l.path.as_str());
    path.starts_with(if on { element.replaced } else { element.drawn })
}
