//! The timing switches (README, "Timing switches"): each set in a page
//! drawn without it, at a night view in the city as the user flies it,
//! takes effect in what the page counts, and leaves the picture as the
//! switch says.

use std::path::Path;
use std::{env, io};

use browser::Chrome;

use crate::page;

/// San José by night from the scoreboard (gallery/scoreboard.json), at
/// a smaller canvas: thin buildings over the ground, roads, the landing
/// lights on.
fn view() -> String {
    format!("?paused&bare&still&overdraw&camera=chase&aircraft=pc21&lat=37.3306825&lon=-121.9038425&agl=99&heading=153&{}", page::NIGHT)
}

/// A draw's coverage, by its name and pass, if it was drawn.
fn coverage(picture: &gallery::Picture, pass: &str, name: &str) -> Option<f64> {
    picture.counts.draws.iter().find(|d| d.pass == pass && d.name == name).and_then(|d| d.coverage)
}

#[test]
fn each_switch_takes_effect() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(960, 540)?;
    page::fixed(&view());
    let off = gallery::draw(chrome, &server, &view())?;
    assert_eq!(coverage(&off, "scene solid", "thin mask"), None, "the mask is drawn without the switch");

    // The ground under what the thin pass covers whole not shaded, the
    // picture the same to the byte.
    let on = gallery::draw_next(chrome, &server, &format!("{}&buildings=depthfirst", view()))?;
    let (terrain_off, terrain_on) = (coverage(&off, "scene solid", "terrain").expect("terrain"), coverage(&on, "scene solid", "terrain").expect("terrain"));
    let masked = coverage(&on, "scene solid", "thin mask").expect("the mask drawn with the switch");
    println!("buildings=depthfirst: the terrain's coverage {terrain_off:.3} to {terrain_on:.3}, the mask's {masked:.3}");
    assert!(masked > 0.01 && terrain_on < terrain_off - 0.01, "the switch leaves out ground");
    assert_eq!(gallery::pixels(&off.png).map_err(io::Error::other)?, gallery::pixels(&on.png).map_err(io::Error::other)?, "the picture is the same");

    // The same over an airport, whose large bodies are drawn before the
    // ground in both orders. Only the GPU draws them.
    let airport = format!("?paused&bare&still&overdraw&camera=cockpit&hide-aircraft&lat=37.6095&lon=-122.3795&agl=60&heading=318&pitch=-4&{}", page::NIGHT);
    page::fixed(&airport);
    let plain = gallery::draw_next(chrome, &server, &airport)?;
    let first = gallery::draw_next(chrome, &server, &format!("{airport}&buildings=depthfirst"))?;
    for picture in [&plain, &first] {
        assert!(coverage(picture, "scene solid", "landmark large").is_some_and(|c| c > 0.001), "the terminals are drawn with one sample");
    }
    assert_eq!(gallery::pixels(&plain.png).map_err(io::Error::other)?, gallery::pixels(&first.png).map_err(io::Error::other)?, "the picture is the same");

    // The terrain's shader with the landing lights worked out once, the
    // light the same. What a fragment runs on average, every trip of its
    // loops counted (`work`), is printed: the count takes every
    // operation outside a loop as run, which most fragments, out of the
    // lights' reach, are not.
    let on = gallery::draw_next(chrome, &server, &format!("{}&spot=once", view()))?;
    let terrain = |picture: &gallery::Picture| picture.counts.draws.iter().find(|d| d.pass == "scene solid" && d.name == "terrain").map(|d| (d.operations, d.work.unwrap_or(0.0))).expect("terrain");
    println!("spot=once: the terrain's fragment {:?} to {:?} operations, in its size and run", terrain(&off), terrain(&on));
    assert_ne!(terrain(&on).0, terrain(&off).0, "the switch changes the terrain's shader");
    assert_eq!(gallery::pixels(&off.png).map_err(io::Error::other)?, gallery::pixels(&on.png).map_err(io::Error::other)?, "the picture is the same");

    // The roads' far field nearer: fewer walks of the segments, the
    // picture not the same.
    let on = gallery::draw_next(chrome, &server, &format!("{}&roadsfar=1.4", view()))?;
    println!("roadsfar=1.4: the terrain's fragment ran {:.0} to {:.0} operations; {}", terrain(&off).1, terrain(&on).1, gallery::difference(&off.png, &on.png).map_err(io::Error::other)?);
    assert!(terrain(&on).1 < terrain(&off).1, "the switch walks fewer segments");

    // The walk not made where the far field holds no road: the shader
    // changed, the picture the same.
    let on = gallery::draw_next(chrome, &server, &format!("{}&roads=skipempty", view()))?;
    println!("roads=skipempty: the terrain's fragment {:?} to {:?} operations, in its size and run", terrain(&off), terrain(&on));
    assert_ne!(terrain(&on).0, terrain(&off).0, "the switch changes the terrain's shader");
    assert_eq!(gallery::pixels(&off.png).map_err(io::Error::other)?, gallery::pixels(&on.png).map_err(io::Error::other)?, "the picture is the same");

    // The edges found once, in a pass of their own: the picture the same.
    let on = gallery::draw_next(chrome, &server, &format!("{}&edges=mask", view()))?;
    assert!(on.counts.passes.iter().any(|p| p.name == "scene jumps"), "the edges' own pass is drawn");
    assert!(!off.counts.passes.iter().any(|p| p.name == "scene jumps"), "and not without the switch");
    assert_eq!(gallery::pixels(&off.png).map_err(io::Error::other)?, gallery::pixels(&on.png).map_err(io::Error::other)?, "the picture is the same");
    Ok(())
}
