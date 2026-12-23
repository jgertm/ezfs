//! The scale of ground covers: one number for what people have put over
//! the ground, which a terrain tile holds for each of its samples
//! (`terrain::Tile::ground`) and the terrain's shader turns into a
//! colour (`cover_color`, terrain.wgsl).
//!
//! 0 is the land as it is, whose colour the land's own tiles have by the
//! month (`//land`). From there the scale runs to a garden, to asphalt
//! and to concrete, a third of it for each. A mix of covers is held as
//! the place on the scale whose colour is nearest to the mix's.

use terrain::GROUND_STEPS;

/// Linear sRGB reflectances. ESTIMATE of watered lawn, shrubs, small
/// trees and the soil and shade between them.
pub const GARDEN: [f32; 3] = [0.058, 0.078, 0.036];
/// As light as the roads' asphalt (`roads.wgsl`), with the dust of a car
/// park in it. Asphalt reflects 5% when new, 15 to
/// 20% as it ages, over the whole solar spectrum (U.S. EPA, Reducing
/// Urban Heat Islands: Compendium of Strategies, Cool Pavements, 2012,
/// table 2), and less in the light that is seen.
pub const ASPHALT: [f32; 3] = [0.118, 0.115, 0.109];
/// Weathered and soiled, a little under the renderer's own concrete.
pub const CONCRETE: [f32; 3] = [0.28, 0.27, 0.25];
/// What the land as it is counts as in a mix. Only the choice of a place
/// on the scale depends on it. ESTIMATE: dry grass and bare soil.
const LAND: [f32; 3] = [0.14, 0.12, 0.07];

const SCALE: [[f32; 3]; 4] = [LAND, GARDEN, ASPHALT, CONCRETE];

/// Shares of the land as it is, of garden, of asphalt and of concrete.
/// Those of a whole add up to 1.
pub type Mix = [f32; 4];

/// The mix a place on the scale stands for.
pub fn mix_of(place: f32) -> Mix {
    let at = place.clamp(0.0, 1.0) * 3.0;
    std::array::from_fn(|n| (1.0 - (at - n as f32).abs()).max(0.0))
}

/// The place on the scale, from 0 to 1, with the colour nearest to a
/// mix's.
pub fn place_of(mix: Mix) -> f32 {
    let color: [f32; 3] = std::array::from_fn(|c| (0..4).map(|n| mix[n] * SCALE[n][c]).sum());
    let nearest = (0..3)
        .map(|n| {
            let (from, to) = (SCALE[n], SCALE[n + 1]);
            let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let less = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
            let along = less(to, from);
            let t = (dot(less(color, from), along) / dot(along, along)).clamp(0.0, 1.0);
            let miss = less(color, [0, 1, 2].map(|c| from[c] + t * along[c]));
            (dot(miss, miss), (n as f32 + t) / 3.0)
        })
        .fold((f32::INFINITY, 0.0), |best, next| if next.0 < best.0 { next } else { best });
    nearest.1
}

/// `place_of` in the steps a tile holds.
pub fn step_of(mix: Mix) -> u8 {
    (place_of(mix) * GROUND_STEPS as f32).round() as u8
}

/// A roof as a mix: the shares of asphalt and concrete as light as it.
pub fn roof(color: [f32; 3]) -> Mix {
    let light = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let concrete = ((light(color) - light(ASPHALT)) / (light(CONCRETE) - light(ASPHALT))).clamp(0.0, 1.0);
    [0.0, 0.0, 1.0 - concrete, concrete]
}

/// The covers' colours as the shader has them: `terrain.wgsl` must hold
/// this text, which a test holds it to.
pub fn wgsl() -> String {
    [("GARDEN", GARDEN), ("ASPHALT", ASPHALT), ("CONCRETE", CONCRETE)]
        .map(|(name, [r, g, b])| format!("const COVER_{name} = vec3f({r}, {g}, {b});\n"))
        .concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_on_the_scale_comes_back() {
        for step in 0..=GROUND_STEPS {
            assert_eq!(step_of(mix_of(step as f32 / GROUND_STEPS as f32)), step);
        }
    }

    #[test]
    fn a_mix_is_as_light_as_its_parts() {
        // Half garden and half concrete is a light grey, not a garden's
        // or concrete's colour.
        let place = place_of([0.0, 0.5, 0.0, 0.5]) * 3.0;
        assert!((2.2..2.6).contains(&place), "{place}");
        assert_eq!(roof([0.7, 0.7, 0.68]), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(roof([0.07; 3]), [0.0, 0.0, 1.0, 0.0]);
    }

    #[test]
    fn the_shader_has_the_colours() {
        let shader = include_str!("../render/shaders/terrain.wgsl");
        assert!(shader.contains(&wgsl()), "terrain.wgsl must hold:\n{}", wgsl());
    }
}
