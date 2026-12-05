//! The world's seed, and the streams drawn from it.

use crate::hash::xxh32;

/// The seed of the one world everybody flies in. Changing it changes
/// every generated thing everywhere, so it does not change.
pub const WORLD_SEED: u32 = 0x2026_1126;

/// One use of randomness: a number of its own that is never given to
/// another use, and a version.
///
/// A new use takes the next free number, which leaves every other
/// stream as it was. Changing what a stream's values are used for, in a
/// way that should not look like the old world, is a new version: an
/// explicit edit of the table below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stream {
    pub name: &'static str,
    pub id: u32,
    pub version: u32,
}

/// What a hash is keyed with: a stream of the world, or a part of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key(pub u32);

impl Stream {
    /// The stream's key in this world.
    pub const fn key(self) -> Key {
        Key(xxh32(WORLD_SEED, &[self.id, self.version]))
    }
}

impl Key {
    /// The key of the stream's `index`th epoch: see `time::epochs`.
    pub const fn epoch(self, index: i64) -> Key {
        Key(xxh32(self.0, &[index as u32, (index >> 32) as u32]))
    }

    /// The key of the `octave`th term of a fractal sum.
    pub const fn octave(self, octave: u32) -> Key {
        Key(xxh32(self.0, &[octave]))
    }
}

macro_rules! streams {
    ($($(#[$doc:meta])* $name:ident = $id:literal, version $version:literal;)*) => {
        $($(#[$doc])* pub const $name: Stream = Stream { name: stringify!($name), id: $id, version: $version };)*

        /// Every stream there is.
        pub const STREAMS: &[Stream] = &[$($name),*];
    };
}

// The table. Numbers are never reused, not even a retired stream's.
streams! {
    /// How much of the sky clouds cover.
    CLOUD_COVER = 1, version 1;
    /// The shapes of clouds. Version 2: the Perlin-Worley and Worley
    /// textures of `clouds::tables`, where version 1 was value noise.
    CLOUD_SHAPE = 2, version 2;
    /// Gusts: the air's velocity about the mean wind.
    TURBULENCE = 3, version 1;
    /// The phases of the waves on water. Version 2: the waves of each
    /// band's tile and where its regions read it (`waves::tiles`), where
    /// version 1 was plane waves at the corners of each band's cells.
    WAVE_PHASE = 4, version 2;
    /// The mottling of bare ground.
    GROUND_DETAIL = 5, version 1;
    /// How built surfaces have weathered: the mottling of concrete and
    /// asphalt, the streaks rain leaves down a wall.
    WEATHERING = 6, version 1;
    /// Where in its cycle a flashing light is: the airport's REILs and
    /// beacon, obstruction lights (`lights::phase`).
    LIGHT_PHASE = 7, version 1;
    /// How a building's albedo varies from its kind's (`building::lod`).
    BUILDING_LOOK = 8, version 1;
    /// Which of a building's windows are lit at night (materials.wgsl).
    BUILDING_WINDOWS = 9, version 1;
    /// Which of the plausible materials a building's walls and roof are
    /// (`building::look`).
    BUILDING_MATERIALS = 10, version 1;
    /// The broadband parts of an engine's and an airframe's sound: white
    /// noise, a value a sample, keyed by the source and the sample's
    /// number on the synthesiser's clock (`sound::synth`). Not a place in
    /// the world: no one else hears it.
    ENGINE_SOUND = 11, version 1;
    /// Crown positions inside measured canopy and tree orientations.
    VEGETATION = 12, version 1;
    /// Fill, stack height and paint in mapped container storage yards.
    CONTAINER_STORAGE = 13, version 1;
    /// House family preferences and pitches, chosen during surveying.
    HOUSE_FORM = 14, version 1;
    /// Installed azimuthal phase of a wind turbine rotor.
    TURBINE_PHASE = 15, version 1;
}

/// The streams' keys as WGSL constants, `NOISE_<NAME>`: the text
/// `render/shaders/noise.wgsl` must contain, which a test holds it to.
pub fn wgsl() -> String {
    STREAMS
        .iter()
        .map(|stream| {
            format!(
                "const NOISE_{}: u32 = {:#010x}u; // stream {}, version {}\n",
                stream.name,
                stream.key().0,
                stream.id,
                stream.version
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{STREAMS, wgsl};
    use std::collections::HashSet;

    #[test]
    fn no_two_streams_share_a_number_a_name_or_a_key() {
        for unique in [
            STREAMS.iter().map(|s| s.id.to_string()).collect::<HashSet<_>>(),
            STREAMS.iter().map(|s| s.name.to_string()).collect(),
            STREAMS.iter().map(|s| s.key().0.to_string()).collect(),
        ] {
            assert_eq!(unique.len(), STREAMS.len());
        }
    }

    /// The shader's constants are the table's. When this fails, paste
    /// what it prints over the constants in noise.wgsl.
    #[test]
    fn the_shader_has_the_streams_keys() {
        let shader = include_str!("../../render/shaders/noise.wgsl");
        assert!(shader.contains(&wgsl()), "render/shaders/noise.wgsl should contain:\n{}", wgsl());
        assert_eq!(shader.matches("const NOISE_").count() - shader.matches("const NOISE_PRIME_").count(), STREAMS.len());
    }
}
