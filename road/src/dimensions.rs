//! Road dimensions shared by the ground tiles and surveyed bridge decks.
use geodesy::WGS84;
use terrain::TileId;

/// Which of a line's numbers its way's tags gave; the others are
/// rules (`rules`).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Basis {
    pub width: bool,
    pub lanes: bool,
    pub surface: bool,
}

/// Metres to a degree of longitude and of latitude at a latitude given
/// in degrees, on the ellipsoid.
pub fn metres_per_degree(lat: f64) -> [f64; 2] {
    let lat = lat.to_radians();
    [
        (WGS84.normal_radius(lat) * lat.cos()).to_radians(),
        WGS84.meridian_radius(lat).to_radians(),
    ]
}

/// Metres between a level's terrain samples, north to south: a 256th
/// of a tile's side, at the equator's length of a degree of latitude,
/// from which no latitude's differs by more than 1%.
pub fn spacing(level: u8) -> f64 {
    TileId::size_at(level) / 256.0 * metres_per_degree(0.0)[1]
}
