//! The world's seed, and the streams drawn from it.

use crate::hash::xxh32;

/// Shared world seed. A different seed changes every generated field.
pub const WORLD_SEED: u32 = 0x2026_1126;

/// An independent use of randomness with its own identifier and version.
/// Assign the next free identifier to each new stream. Never reuse an identifier.
/// Increase the version when a change requires different values for this stream.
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
    /// Cloud shapes for the Perlin-Worley and Worley textures in `clouds::tables`.
    CLOUD_SHAPE = 2, version 2;
    /// Gusts: the air's velocity about the mean wind.
    TURBULENCE = 3, version 1;
    /// Wave phases for the tiles and sample regions in `waves::tiles`.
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
    /// How unevenly a scripted learner in a test presses a key: how long
    /// and how far apart, keyed by the press's number. Not in the world.
    LEARNER = 16, version 1;
    /// The heights of mapped storage tanks and chimneys that the map
    /// gives no height for, and where an industrial site's lamps stand
    /// (`landmark/refinery`).
    INDUSTRIAL_SITE = 17, version 1;
    /// Which places along a lane of a road hold a vehicle, and what
    /// vehicle: keyed by the road's route, the lane and the place's
    /// number (`road::traffic`).
    TRAFFIC = 18, version 1;
    /// Which kind of lamp a light of the land is, by the light and by the
    /// ground about it (roads.wgsl, `land_lamp`).
    LIGHT_COLOUR = 19, version 1;
    /// Where the targets of Air Combat float, by the place the round
    /// starts at, the target and the value (`combat::field`).
    COMBAT_FIELD = 20, version 1;
    /// How far a gun's round goes from its bore, by the place the round
    /// of combat starts at, the gun and the number of the shot
    /// (`combat::round`).
    GUN_DISPERSION = 21, version 1;
    /// The billows of smoke and fire and the marks on a target in Air
    /// Combat (effects.wgsl, targets.wgsl), by the place on it.
    COMBAT_LOOK = 22, version 1;
    /// What covers the ground between buildings at a sample of the
    /// terrain, and how green the streets about it are (`//ground`).
    GROUND_COVER = 23, version 1;
    /// How fast each of an aircraft's guns fires, and how unevenly, by
    /// the place the round of combat starts at, the gun and the number
    /// of the shot (`combat::round`).
    GUN_RATE = 24, version 1;
    /// Which stands of an airport hold an airliner, of which type and
    /// paint, by the stand's place (`landmark/airliners`).
    PARKED_AIRCRAFT = 25, version 1;
    /// When a damaged engine misses, by the flight's time
    /// (`sim::damage`).
    ENGINE_MISSES = 26, version 1;
    /// What an enemy's pilot in Air Combat chooses, by the place the
    /// round starts at, the enemy and the time (`combat::enemy`).
    COMBAT_PILOT = 27, version 1;
    /// The drops of rain about the camera and on the canopy, by the drop's
    /// number and how many went before it (`render::rain`).
    RAIN_DROPS = 28, version 1;
    /// How a repetition of a fighter lesson differs from the others, by
    /// the place it starts at, the lesson and the repetition
    /// (`lessons::run`).
    LESSON_START = 29, version 1;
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
