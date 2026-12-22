//! The program that draws and times the comparisons reads its shaders from a
//! site, and the game has them in it: they are the same.

use std::path::Path;

#[test]
fn the_shaders_of_a_comparison_are_those_of_the_game() {
    let site = || site::Site::open_indexed(Path::new("."), "").unwrap();
    let game = game::native::shaders(site()).unwrap();
    assert!(render::SHADERS.iter().all(|name| !game.get(name).unwrap().is_empty()));
    assert!(game == stage::native::shaders(site()).unwrap());
    // The one with no file has the shaders in it, and the other has not.
    let none = || site::Site::open_indexed(Path::new("none"), "").unwrap();
    assert!(game::native::shaders(none()).unwrap() == game);
    assert!(stage::native::shaders(none()).is_err());
}
