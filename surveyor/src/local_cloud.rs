//! Survey returns in a landmark's local tangent plane, with horizontal
//! NADCON5 adjustment for the 2010 Golden Gate survey.
use crate::{datum, lidar, nadcon};
use geodesy::Geodetic;
use glam::DVec3;
use landmark::plan::Plan;
use std::path::{Path, PathBuf};

pub fn measured(
    files: &[PathBuf],
    plan: &Plan,
    bounds: [f64; 4],
    geoid18: &Path,
    nadcon: &Path,
) -> Result<Vec<(u8, DVec3)>, String> {
    samples(files, plan, bounds, geoid18, nadcon, |class, p, _| {
        (class, p)
    })
}

pub fn samples<T>(
    files: &[PathBuf],
    plan: &Plan,
    bounds: [f64; 4],
    geoid18: &Path,
    nadcon: &Path,
    sample: impl Fn(u8, DVec3, u16) -> T,
) -> Result<Vec<T>, String> {
    let origin = geodesy::from_ecef(plan.origin());
    let survey = lidar::within(files, plan, bounds, geoid18)?;
    let mut adjustment = nadcon::Adjustment::open(nadcon)?;
    let geoid = source::load(
        geoid18,
        source::Bounds {
            south: origin.lat.to_degrees() - 0.1,
            north: origin.lat.to_degrees() + 0.1,
            west: origin.lon.to_degrees() - 0.1,
            east: origin.lon.to_degrees() + 0.1,
        },
    )?
    .ok_or("survey outside GEOID18")?;
    survey
        .returns
        .iter()
        .map(|r| {
            let mut g = Geodetic {
                lat: r.lat,
                lon: r.lon,
                height: r.height,
            };
            if survey.adjustment == datum::Nad83::Nsrs2007 {
                // The common reader has provisionally treated these coordinates as
                // 2011. Recover the survey latitude, longitude and NAVD88 height.
                let raw = geodesy::wgs84_to_nad83(g);
                let (lat, lon) = (raw.lat.to_degrees(), raw.lon.to_degrees());
                let navd88 = raw.height - geoid.at(lat, lon).ok_or("outside GEOID18")?;
                let (lat, lon) = adjustment.horizontal(lat, lon)?;
                // GEOID18 gives a 2011 ellipsoid height directly from NAVD88.
                g = geodesy::nad83_to_wgs84(Geodetic::from_degrees(
                    lat,
                    lon,
                    navd88 + geoid.at(lat, lon).ok_or("outside GEOID18")?,
                ));
            }
            Ok(sample(r.class, plan.of(geodesy::to_ecef(g)), r.intensity))
        })
        .collect()
}
