//! The PC-21's propeller in the real page, in the pinned headless Chrome:
//! drawn where the flight's state puts it, and as the average of its
//! blades over the frame's exposure when it turns (README, "The model
//! that is drawn"). One page, its scenes set in it: the propeller at
//! rest at two angles a half blade apart, and at its governed speed.
//!
//! The page says where it puts each blade's middle and each gap's, at
//! three quarters of the tip's radius (`data-flight`'s `propeller`,
//! `scene::blade_marks`), worked out from the state and the camera apart
//! from the renderer. At rest, turning the propeller by half a blade's
//! spacing makes a blade's place a gap: a point that is a blade's in the
//! one picture and the ground's in the other is darker in the first.
//! Turning at 1,995 rev/min, every such point is the same mix of the two,
//! a blade's place or a gap's: a disc, with no blade standing in it.

use std::io;
use std::path::Path;

use serde_json::Value;

use crate::page;

/// The scene, at a propeller's speed and angle: still, on the runway,
/// from the chase camera, at a fixed time and a fixed exposure.
fn query(rpm: f64, angle: f64) -> String {
    format!("?paused&bare&still&overdraw&aircraft=pc21&camera=chase&shutter=0.016667&rpm={rpm}&propeller-angle={angle}&{}", page::DAY)
}

struct Shot {
    width: usize,
    pixels: Vec<[u8; 3]>,
    marks: Value,
}

fn shot(picture: gallery::Picture, chrome: &mut browser::Chrome, name: &str) -> io::Result<Shot> {
    if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(Path::new(&out).join(format!("{name}.png")), &picture.png)?;
    }
    let (width, pixels) = gallery::pixels(&picture.png).map_err(io::Error::other)?;
    let marks = chrome.evaluate("JSON.stringify(JSON.parse(document.body.dataset.flight).propeller)")?;
    let marks: Value = serde_json::from_str(marks.as_str().unwrap_or("null")).map_err(io::Error::other)?;
    println!("{name}: {marks}");
    Ok(Shot { width, pixels, marks })
}

/// The linear luminance of the 3 by 3 pixels about a point.
fn luminance(shot: &Shot, at: &Value) -> f64 {
    let (x, y) = (at[0].as_f64().unwrap() as i64, at[1].as_f64().unwrap() as i64);
    let height = (shot.pixels.len() / shot.width) as i64;
    let mut sum = 0.0;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (px, py) = ((x + dx).clamp(0, shot.width as i64 - 1), (y + dy).clamp(0, height - 1));
            let [r, g, b] = shot.pixels[(py * shot.width as i64 + px) as usize];
            let lin = |c: u8| (c as f64 / 255.0).powf(2.2);
            sum += 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
        }
    }
    sum / 9.0
}

fn points(shot: &Shot, key: &str) -> Vec<Value> {
    shot.marks[key].as_array().cloned().unwrap_or_default()
}

#[test]
fn the_propeller_is_drawn_where_the_state_says_and_blurs_into_a_disc() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let (mut chrome, _) = gallery::launch(640, 480, browser::Renderer::of_test()?)?;
    let chrome = &mut chrome;
    let rest = shot(gallery::draw(chrome, &server, &query(0.0, 0.0))?, chrome, "rest")?;
    let turned = shot(gallery::draw_next(chrome, &server, &query(0.0, 36.0))?, chrome, "turned")?;
    let spinning = shot(gallery::draw_next(chrome, &server, &query(1995.0, 0.0))?, chrome, "spinning")?;

    // The page puts the blades where the state says: turned by half a
    // spacing of five blades, each blade is where a gap was.
    assert_eq!(rest.marks["sweep"].as_f64(), Some(0.0));
    for (blade, gap) in points(&turned, "blades").iter().zip(points(&rest, "gaps")) {
        for i in 0..2 {
            let apart = (blade[i].as_f64().unwrap() - gap[i].as_f64().unwrap()).abs();
            assert!(apart < 0.5, "a blade turned half a spacing is at {blade}, the gap was at {gap}");
        }
    }

    // And the renderer draws them there. Each place is a blade's at one
    // angle and a gap's at the other, so where it is in sight, not
    // behind the cowling, the blade's picture is the darker. Every place
    // is seen as both: the blades' places at rest and the gaps'.
    let pairs: Vec<(Value, &Shot, &Shot)> = points(&rest, "blades")
        .into_iter()
        .map(|p| (p, &rest, &turned))
        .chain(points(&rest, "gaps").into_iter().map(|p| (p, &turned, &rest)))
        .collect();
    let mut seen = Vec::new();
    for (place, blade, ground) in &pairs {
        let (dark, light) = (luminance(blade, place), luminance(ground, place));
        println!("{place}: {dark:.4} with a blade, {light:.4} without");
        assert!(dark <= light * 1.05, "{place} is brighter with a blade there, {dark} against {light}");
        if dark < 0.6 * light {
            seen.push((place.clone(), dark, light));
        }
    }
    assert!(seen.len() >= 4, "only {} of the blades' and gaps' places show a blade: {seen:?}", seen.len());

    // Turning at its governed speed: at each place in sight the same
    // share of a blade's darkness, whether a blade or a gap was there
    // when the frame was taken, and a little of it, as five blades of
    // that width cover a tenth or so of the circle there.
    assert!(spinning.marks["sweep"].as_f64().unwrap() > 72.0, "{}", spinning.marks);
    let shares: Vec<f64> = seen
        .iter()
        .map(|(place, dark, light)| {
            let share = (light - luminance(&spinning, place)) / (light - dark);
            println!("{place}: {share:.3} of a blade's darkness turning");
            share
        })
        .collect();
    let (low, high) = shares.iter().fold((f64::MAX, f64::MIN), |(l, h), &s| (l.min(s), h.max(s)));
    assert!(low > 0.02 && high < 0.4, "turning, the places take {low} to {high} of a blade's darkness");
    assert!(high - low < 0.12, "turning, the places differ: {shares:?}");

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
