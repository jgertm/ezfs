//! Capture the surveyed corridor and verify regional woodland rendering in the East Bay.
use std::{env, fs, path::Path};
#[test]
fn crowns_from_above_and_below() {
    let out = env::var("TEST_UNDECLARED_OUTPUTS_DIR").unwrap();
    let server = gallery::serve(Path::new(&env::var("SERVER").unwrap()), &[]).unwrap();
    let mut chrome =
        browser::Chrome::launch(640, 400, browser::Renderer::of_test().unwrap()).unwrap();
    let scene = "?paused&bare&hide-aircraft&lat=37.795&lon=-122.4715&date=2026-09-18&time=02:00&heading=180&camera=cockpit&still&pixels=640x400";
    for (i, (name, view)) in [
        ("presidio", "&agl=60&pitch=-14"),
        ("overhead", "&agl=170&pitch=-85"),
    ]
    .into_iter()
    .enumerate()
    {
        let query = format!("{scene}{view}");
        let shot = if i == 0 {
            gallery::draw(&mut chrome, &server, &query)
        } else {
            gallery::draw_next(&mut chrome, &server, &query)
        }
        .unwrap();
        assert!(shot.counts.triangles() > 0);
        fs::write(Path::new(&out).join(format!("{name}.png")), shot.png).unwrap();
    }
    let east_bay = "?paused&bare&hide-aircraft&lat=37.831&lon=-122.183&date=2026-09-18&time=22:00&heading=20&camera=cockpit&still&pixels=640x400&agl=125&pitch=-32";
    let trees = gallery::draw_next(&mut chrome, &server, east_bay).unwrap();
    let close = gallery::draw_next(
        &mut chrome,
        &server,
        &east_bay.replace("agl=125&pitch=-32", "agl=45&pitch=-10"),
    )
    .unwrap();
    fs::write(Path::new(&out).join("east-bay-close.png"), close.png).unwrap();
    let cleared =
        gallery::draw(&mut chrome, &server, &format!("{east_bay}&vegetation=none")).unwrap();
    assert!(trees.counts.triangles() > cleared.counts.triangles());
    fs::write(Path::new(&out).join("east-bay.png"), trees.png).unwrap();
    eprintln!(
        "East Bay: {} triangles, {} draws",
        trees.counts.triangles(),
        trees.counts.draw_calls()
    );
}
