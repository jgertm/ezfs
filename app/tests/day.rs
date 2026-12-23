//! The scene's day shaders (`render::gpu::DAY_DRAWS`), which leave out
//! the windows' light and what is on below a photocell's switch, and its night
//! shaders (`NIGHT_DRAWS`), which leave out the sun, draw the picture the full
//! shaders draw wherever the renderer chooses them: over Palo Alto in a
//! clear evening, its streets, buildings and the airport's pavement in
//! view, at the last of `TIMES` the day's are chosen at, the sun a few
//! minutes above the bound (`render::DAY_ELEVATION` beyond the arc to
//! the horizon), the picture drawn with them is the one drawn with
//! `day=off` to within `LEVELS` at all but `PIXELS` of its pixels: the
//! same shader less code that adds nothing, rounded as a compiler
//! pleases; in a clear sky and under overcast. And at the next of
//! `TIMES` the full shaders draw, the
//! switch making no pipeline, which would hold the GPU up for a
//! fraction of a second each (`render::Renderer::pipelines_made`). The
//! same for the night's, before dawn (`DAWN`).

use crate::page;

use std::io;

/// The evening of `page::DAY`'s date, UTC, five minutes apart, the sun
/// setting at Palo Alto at about 02:50: the times about the bound, which
/// is between the second and the third. The first is the page's own
/// picture; each other is a scene set in it, and a scene under overcast
/// takes seconds.
const DATE: &str = "2026-04-21";
const TIMES: [&str; 4] = ["02:20", "02:25", "02:30", "02:35"];
/// The same under the overcast, whose bound comes sooner.
const OVERCAST_TIMES: [&str; 4] = ["02:05", "02:10", "02:15", "02:20"];

/// The dawn of `DATE` from the night's side: the sun is 7 degrees below
/// the horizon, the bound at 300 m (`render::gpu::sunless`), at about
/// 12:55 UTC.
const DAWN: [&str; 4] = ["12:45", "12:50", "12:55", "13:00"];

const LEVELS: u8 = 2;
const PIXELS: f64 = 0.0005;

#[test]
fn the_day_shaders_draw_what_the_full_ones_do_at_their_bound() -> io::Result<()> {
    at_the_bound("", "day", TIMES)
}

#[test]
fn the_night_shaders_draw_what_the_full_ones_do_at_their_bound() -> io::Result<()> {
    at_the_bound("", "night", DAWN)
}

/// The same under an overcast of stratus 210 m deep, which leaves the
/// ground some 30% of the clear sky's light: its bound is where that
/// comes to `render::gpu::WINDOWS_FIRST`, the sun some 6 degrees up.
#[test]
fn and_under_overcast() -> io::Result<()> {
    at_the_bound("&clouds=OVC009ST/016", "day", OVERCAST_TIMES)
}

/// And in the hybrid scene, whose tuning makes the pipelines again at
/// the start: the switch still makes none.
#[test]
fn and_in_the_hybrid_scene() -> io::Result<()> {
    at_the_bound("&samples=hybrid", "day", TIMES)
}

/// A still picture that waits for the day's shaders settles once they
/// are made. The start makes the full shaders where the sun is less
/// than a degree over the bound (app/src/lib.rs), and at 300 m the
/// renderer draws with the day's from half a degree over it: at 13:55
/// UTC over the Pacific the sun is between the two. `spare=late` asks
/// for the day's shaders only when the picture is complete, so the
/// first frame waits for them, as it does on a host that makes them
/// slowly.
#[test]
fn a_still_picture_that_waits_for_the_days_shaders_settles() -> io::Result<()> {
    let (_server, chrome) = &mut page::open("paused&bare&still&lat=37.4&lon=-123.3&agl=300&heading=100&pitch=15&camera=cockpit&hide-aircraft&date=2026-04-20&time=13:55&spare=late")?;
    assert_eq!(chrome.evaluate("document.body.dataset.daylight")?.as_str(), Some("day"), "the day's shaders did not draw the settled picture");
    assert_eq!(chrome.evaluate("document.body.dataset.spare")?.as_str(), Some("dusk made"), "the day's shaders were not made aside");
    Ok(())
}

fn at_the_bound(weather: &str, light: &str, times: [&str; 4]) -> io::Result<()> {
    let place = format!("paused&bare&still&lat=37.4470&lon=-122.1250&agl=300&heading=60&pitch=-20&camera=cockpit&hide-aircraft{weather}");
    let place = place.as_str();
    let first = format!("{place}&date={DATE}&time={}", times[0]);
    let (_server, chrome) = &mut page::open(&first)?;
    let shot = |chrome: &mut browser::Chrome| -> io::Result<(bool, Vec<[u8; 3]>)> {
        let png = chrome.screenshot()?;
        let its = chrome.evaluate("document.body.dataset.daylight")?.as_str() == Some(light);
        Ok((its, gallery::pixels(&png).map_err(io::Error::other)?.1))
    };
    let draw = |chrome: &mut browser::Chrome, query: &str| -> io::Result<(bool, Vec<[u8; 3]>)> {
        chrome.evaluate(&format!("window.ezfsScene('?{query}')"))?;
        chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
        shot(chrome)
    };
    // The last of the times the light's shaders draw at, and its picture.
    let mut last = None;
    for (n, time) in times.iter().enumerate() {
        let (its, picture) = if n == 0 { shot(chrome)? } else { draw(chrome, &format!("{place}&date={DATE}&time={time}"))? };
        println!("{time} UTC: the {} shaders", if its { light } else { "full" });
        if !its {
            assert!(n > 0, "at {time} UTC, the first time tried, the full shaders drew: the sun is past the bound already");
            break;
        }
        last = Some((*time, picture));
    }
    let made = chrome.evaluate("document.body.dataset.pipelinesMade")?;
    assert_eq!(made.as_str(), Some("0"), "pipelines were made across the switch between the {light} shaders and the full ones");
    let (time, with_light) = last.expect("a time the light's shaders draw at");
    assert_ne!(Some(time), times.last().copied(), "the {light} shaders drew at every time tried: the bound was not reached");
    let (its, full) = draw(chrome, &format!("{place}&date={DATE}&time={time}&day=off"))?;
    assert!(!its, "day=off drew with the {light} shaders");
    let off = with_light.iter().zip(&full).filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > LEVELS)).count() as f64 / full.len() as f64;
    println!("at {time} UTC, {:.4}% of the pixels more than {LEVELS} levels apart", off * 100.0);
    assert!(off <= PIXELS, "at {time} UTC the {light} shaders and the full ones differ by more than {LEVELS} levels at {:.4}% of the pixels", off * 100.0);
    Ok(())
}
