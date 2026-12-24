//! In which frames the terrain's depth is drawn before the terrain is
//! shaded (`Draw::TerrainDepth`).
//!
//! A GPU that shades triangles as they come shades ground that nearer
//! ground then covers. With the depth drawn first it shades only the
//! ground in sight, and works on each of the terrain's triangles twice.
//! The picture is the same.
//!
//! The tiles are drawn as the quadtree's walk reaches them: at each
//! level the south-west one, the south-east, the north-west and the
//! north-east (`terrain::TileId::children`), everywhere on the earth. A
//! camera that looks between north and north-east so has the near ground
//! drawn before the far, little is shaded and then covered, and the depth
//! is not worth its triangles. Measured on the Steam Deck over a town by
//! the shore, a city on hills and a town at the foot of a ridge: the depth
//! saves 3 to 7 % of a frame to the east, the south-east and the
//! south-west, 1 to 3 % to the north-west, and from nothing to a loss of
//! 1 % to the north-east.

use glam::Vec3;

/// AMD's PCI vendor id. The Steam Deck's GPU is the one measured where
/// the depth pays. A GPU that sorts out what is hidden by tiles, as
/// Apple's do, gains nothing from it, and on Apple's a few single pixels
/// come out differently with it. A browser does not say whose GPU it is
/// (0), and draws no depth first.
const AMD: u32 = 0x1002;

/// The heading along which the near tiles are drawn first, degrees: the
/// order goes north after it goes east.
const ORDER: f32 = 35.0;

/// How far from it, degrees, the camera looks along the order.
const ALONG: f32 = 20.0;

/// Whether to draw the terrain's depth first, for the GPU of a PCI
/// vendor and a camera that looks along `forward`, `up` the vertical
/// there, both ECEF unit vectors.
pub fn depth_first(vendor: u32, forward: Vec3, up: Vec3) -> bool {
    vendor == AMD && !along_the_order(forward, up)
}

fn along_the_order(forward: Vec3, up: Vec3) -> bool {
    let east = Vec3::Z.cross(up).normalize_or_zero();
    let north = up.cross(east);
    let level = (forward - up * forward.dot(up)).normalize_or_zero();
    let (sin, cos) = ORDER.to_radians().sin_cos();
    level.dot(north * cos + east * sin) > ALONG.to_radians().cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_view_along_the_tiles_order_goes_without() {
        for (lat, lon) in [(37.8f32, -122.2f32), (-33.9, 151.2), (64.1, -21.9), (0.0, 180.0)] {
            let (lat, lon) = (lat.to_radians(), lon.to_radians());
            let up = Vec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin());
            let east = Vec3::new(-lon.sin(), lon.cos(), 0.0);
            let looks = |heading: f32| {
                let level = up.cross(east) * heading.to_radians().cos() + east * heading.to_radians().sin();
                (level - up * 0.2).normalize()
            };
            for heading in [20.0, 45.0] {
                assert!(!depth_first(AMD, looks(heading), up), "{heading}");
            }
            for heading in [0.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0] {
                assert!(depth_first(AMD, looks(heading), up), "{heading}");
            }
            assert!(!depth_first(0x106b, looks(225.0), up), "Apple's");
        }
    }
}
