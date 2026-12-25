//! The rain under the clouds: how hard it falls at a place, mm/h, and how
//! much light it takes out.
//!
//! A cloud rains when it is deep. Rain first comes from cumulus over the
//! sea when their tops reach about 2 km, and from all of them by 3.5 km
//! (Rauber et al., "Rain in Shallow Cumulus over the Ocean: The RICO
//! Campaign", Bull. Amer. Meteor. Soc. 88, 1912, 2007, after Byers and Hall
//! 1955). It falls at about 1 mm/h from a top at 1 km and 4 mm/h from one
//! at 4 km, in proportion between (Snodgrass, Di Girolamo and Rauber,
//! "Precipitation Characteristics of Trade Wind Clouds during RICO Derived
//! from Radar, Satellite, and Aircraft Measurements", J. Appl. Meteor.
//! Climatol. 48, 464, 2009). The rate here is the mean over the clouds of
//! a depth: the share of them that rain times the rate of those that do.
//!
//! Every water cloud follows that rule, sheets too. The rain falls
//! straight down from the cloud's column to the ground.
//!
//! render/shaders/clouds.wgsl has the same function, `cloud_rain`, and
//! `//clouds:wgsl_test` holds the two together.

use glam::DVec3;

use crate::field::{CROWN, LayerSetup, Setup, blend_about, cover_at, sheet_edge, smoothstep, strength};
use crate::tables::{self, LOW};
use crate::{Kind, Layer, optics};

/// The bases of the clouds of the measurements, km above the sea: a little
/// over the 400 m at which RICO's aircraft flew below them.
const MEASURED_BASE: f64 = 0.5;
/// The depths of cloud from which some rain and from which all do, km.
const SOME: f64 = 2.0 - MEASURED_BASE;
const ALL: f64 = 3.5 - MEASURED_BASE;
/// The least rain that a gauge reports, mm/h.
const LEAST: f64 = 0.1;

/// How hard a cloud `depth` m deep rains, mm/h.
pub fn of_depth(depth: f64) -> f64 {
    let km = depth / 1000.0;
    ((km - SOME) / (ALL - SOME)).clamp(0.0, 1.0) * (km + MEASURED_BASE)
}

/// Whether any of a layer's clouds may rain.
pub fn may(layer: &Layer) -> bool {
    layer.kind != Kind::Cirrus && of_depth(layer.top - layer.base) > LEAST
}

/// How hard it rains at `offset` from the setup's camera (ECEF axes, m),
/// `height` m above mean sea level, mm/h.
pub fn rate(setup: &Setup, offset: DVec3, height: f64) -> f64 {
    setup.layers.iter().flatten().filter(|l| may(&l.layer)).map(|l| of_layer(setup, l, offset, height)).sum()
}

/// `field::column_at` with the linear filter, which the rain is read by:
/// its edges are softer than a texel.
fn column(setup: &Setup, l: &LayerSetup, offset: DVec3) -> f64 {
    let t = tables::installed();
    let red = l.shape.map(|e| tables::sample_red(&t.low, LOW, (DVec3::from_array(e.column) + e.carry.drifted(offset) / l.scales.texel).to_array()));
    blend_about(l.shape.map(|e| e.weight), red, setup.stats.red_mean as f64)
}

/// `rate` of one layer: as much inside its clouds as under them, none
/// above their tops.
fn of_layer(setup: &Setup, l: &LayerSetup, offset: DVec3, height: f64) -> f64 {
    let layer = &l.layer;
    let depth = layer.top - layer.base;
    let cover = cover_at(setup, l, offset);
    if cover <= 0.0 || height >= layer.top {
        return 0.0;
    }
    let s = if layer.kind != Kind::Cumulus && cover >= 1.0 {
        1.0
    } else {
        let below = offset - setup.up_at(offset) * (height - layer.base);
        strength(&setup.stats, column(setup, l, below), cover)
    };
    let (deep, share) = match layer.kind {
        Kind::Cumulus => (depth * s.clamp(0.0, 1.0).powf(CROWN), 1.0),
        kind => (depth, smoothstep(0.0, sheet_edge(kind), s)),
    };
    if height - layer.base >= deep { 0.0 } else { share * of_depth(deep) }
}

/// The extinction coefficient of rain of `rate` mm/h, per m: that of the
/// visibility in it, 11.6 R^-0.63 km (Atlas, "Optical Extinction by
/// Rainfall", J. Meteorology 10, 486, 1953).
pub fn extinction(rate: f64) -> f64 {
    if rate <= 0.0 { 0.0 } else { optics::extinction_of(11_600.0) * rate.powf(0.63) }
}

/// A METAR's rain, "" for none. Moderate rain is from 2.5 mm/h to 10, light
/// is less and heavy is more (WMO-No. 8, "Guide to Instruments and Methods
/// of Observation", volume I, annex to chapter 14).
pub fn code(rate: f64) -> &'static str {
    match rate {
        r if r < LEAST => "",
        r if r < 2.5 => "-RA",
        r if r < 10.0 => "RA",
        _ => "+RA",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Clouds;
    use crate::field::install_for_tests;

    /// The rain at sea level at places over 60 km under `clouds`.
    fn under(clouds: &str) -> Vec<f64> {
        install_for_tests();
        let clouds = Clouds { layers: Clouds::parse_layers(clouds).unwrap(), marine: None };
        let camera = geodesy::to_ecef(geodesy::Geodetic::from_degrees(-33.9, 151.2, 0.0));
        let frame = geodesy::ned_frame((-33.9f64).to_radians(), 151.2f64.to_radians());
        let setup = Setup::new(&clouds, DVec3::ZERO, 1.8e9, camera, 0.6);
        let at = |i: usize| (i as f64 - 29.5) * 1000.0;
        (0..3600).map(|k| rate(&setup, frame * DVec3::new(at(k / 60), at(k % 60), 0.0), 0.0)).collect()
    }

    #[test]
    fn deep_clouds_rain_and_shallow_ones_do_not() {
        // Tops at 2, 2.75 and 3.5 km: none, half and all of the clouds.
        assert_eq!([1500.0, 2250.0, 3000.0].map(of_depth), [0.0, 0.5 * 2.75, 3.5]);
        // Fair weather's cumulus, a METAR's without tops, the marine sheet.
        for dry in ["SCT035CU/065", "SCT030CU", "OVC010ST", "BKN020SC", "OVC200CI/300"] {
            assert!(under(dry).iter().all(|r| *r == 0.0), "{dry}");
        }
        // Showers: under some of the clouds, dry between them.
        let showers = under("BKN030CU/140");
        let wet = showers.iter().filter(|r| **r > 0.1).count() as f64 / showers.len() as f64;
        let most = showers.iter().fold(0.0f64, |a, b| a.max(*b));
        println!("showers wet {wet:.2} of the ground, at most {most:.1} mm/h");
        assert!((0.08..0.5).contains(&wet) && (2.5..5.0).contains(&most), "{wet} {most}");
        // A deep sheet over all the sky rains everywhere alike.
        let sheet = under("OVC030ST/130");
        assert!(sheet.iter().all(|r| (r - of_depth(10_000.0 * crate::FOOT)).abs() < 1e-9));
    }

    #[test]
    fn rain_hides_what_is_behind_it_as_measured() {
        // Atlas's visibilities: 11.6 km in 1 mm/h, 2.7 km in 10.
        assert!((optics::visibility(extinction(1.0)) - 11_600.0).abs() < 1.0);
        assert!((optics::visibility(extinction(10.0)) - 2_719.0).abs() < 1.0);
        assert_eq!(["", "-RA", "RA", "+RA"], [0.0, 1.0, 4.0, 20.0].map(code));
    }
}
