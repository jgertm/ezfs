//! The smallest thing on the Mac worker: a program built here for
//! aarch64-apple-darwin, run there by NativeLink's worker for the
//! keeper's `mac` pool (`bazelisk test //tools/mac_worker:hello_test
//! --config=mac`; README, "The Mac worker").

#[test]
fn it_runs_on_the_mac() {
    println!("{} {} on pool {:?}", std::env::consts::OS, std::env::consts::ARCH, std::env::var("FLIGHTSIM_POOL"));
    assert_eq!((std::env::consts::OS, std::env::consts::ARCH), ("macos", "aarch64"));
    assert_eq!(std::env::var("FLIGHTSIM_POOL").as_deref(), Ok("mac"));
}
