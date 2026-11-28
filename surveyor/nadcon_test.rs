//! Compare the published grid as read by the surveyor with PROJ gridshift.
#[path = "src/nadcon.rs"]
mod nadcon;

#[test]
fn matches_proj_at_the_arena() {
    let path = std::env::var_os("NADCON5").unwrap();
    let mut grid = nadcon::Adjustment::open(path.as_ref()).unwrap();
    let (lat, lon) = grid.horizontal(37.7066, -122.4187).unwrap();
    // cct +proj=pipeline +step +proj=unitconvert +xy_in=deg +xy_out=rad
    // +step +proj=gridshift +grids=us_noaa_nadcon5_nad83_2007_nad83_2011_conus.tif
    // +step +proj=unitconvert +xy_in=rad +xy_out=deg
    assert!((lat - 37.706600989223).abs() < 1e-11, "{lat}");
    assert!((lon + 122.418700411248).abs() < 1e-11, "{lon}");
}
