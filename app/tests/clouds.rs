//! Clouds in the real page, in the pinned headless Chrome: what the
//! instruments and the page's METAR say of them is what is drawn.
//!
//! Inside a stratus overcast the visibility the page reports is the
//! meteorological optical range of the cloud's extinction there, the
//! ceiling is its base over the ground, and the picture is an even
//! grey; the weather menu sets layers as a METAR's groups, and the page
//! reports them back as a METAR at the aircraft.

mod page;

use std::io;
use std::time::Duration;

use page::{fill, menu, open, text};
use serde_json::Value;

/// What the page says of the clouds at the aircraft: `data-clouds`.
fn clouds(chrome: &mut browser::Chrome) -> io::Result<Value> {
    let text = chrome.evaluate("document.body.dataset.clouds ?? '{}'")?;
    Ok(serde_json::from_str(text.as_str().unwrap_or("{}")).unwrap_or(Value::Null))
}

/// -ln 0.05: the contrast the visibility is reckoned at (WMO-No. 8).
const CONTRAST: f64 = 2.995_732_273_553_991;

#[test]
fn in_cloud_the_world_is_grey() -> io::Result<()> {
    // 1,380 ft over the bay shore at Palo Alto, in stratus based at 900
    // ft above sea level with its top at 1,600: 150 m into the cloud.
    let (_server, chrome) = &mut open(
        "paused&still&bare&camera=cockpit&hide-aircraft&lat=37.4485&lon=-122.0985&agl=420&heading=318&clouds=OVC009ST/016&date=2026-04-20&time=19:00&probe=320,60;320,420",
    )?;
    let c = clouds(chrome)?;
    let sigma = c["extinction"].as_f64().unwrap();
    let visibility = c["visibility"].as_f64().unwrap();
    // The stratus's water 150 m above its base, 0.15 g/m³ of 10 µm
    // droplets (clouds::optics): 0.022 per metre, about 135 m, and the
    // haze takes off a little.
    assert!((0.019..0.026).contains(&sigma), "{c}");
    assert!(
        visibility <= CONTRAST / sigma && visibility > 0.95 * CONTRAST / sigma,
        "{c}"
    );
    // The nonvisual probe says the same, to ten metres.
    let shown: f64 = text(chrome, "vis")?.parse().unwrap();
    assert!(
        (shown - visibility).abs() <= 5.0,
        "VIS {shown} against {visibility}"
    );
    // The base, 274 m above sea level, over the shore at about sea
    // level: 900 ft, as the readout and a METAR give it.
    let ceiling = c["ceiling"].as_f64().unwrap();
    assert!((270.0..280.0).contains(&ceiling), "{c}");
    assert_eq!(text(chrome, "ceiling")?, "900", "the ceiling's readout, ft");
    // And the visibility in the cloud, in metres to the 50 below.
    assert_eq!(
        c["metar"],
        format!("{:04} OVC009", (visibility / 50.0).floor() as u32 * 50),
        "{c}"
    );

    // The luminance the page probes is the picture's, clouds and all:
    // above the horizon and below it the same grey, where without the
    // clouds one is sky and the other ground.
    chrome.wait_for(
        "document.body.dataset.probe !== undefined",
        Duration::from_secs(300),
    )?;
    let probe =
        chrome.evaluate("JSON.parse(document.body.dataset.probe).points.map(p => p.luminance)")?;
    let (up, down) = (probe[0].as_f64().unwrap(), probe[1].as_f64().unwrap());
    assert!(
        up > 0.0 && (up / down - 1.0).abs() < 0.3,
        "probed {up} cd/m² above the horizon and {down} below"
    );

    // The picture: grey, and even. Every pixel near the picture's mean,
    // and no colour to speak of.
    let (_, pixels) = gallery::pixels(&chrome.screenshot()?).map_err(io::Error::other)?;
    let luminance =
        |p: &[u8; 3]| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
    let mean = pixels.iter().map(luminance).sum::<f64>() / pixels.len() as f64;
    let spread = (pixels
        .iter()
        .map(|p| (luminance(p) - mean).powi(2))
        .sum::<f64>()
        / pixels.len() as f64)
        .sqrt();
    let colour = pixels
        .iter()
        .map(|p| (p[0] as f64 - p[2] as f64).abs())
        .sum::<f64>()
        / pixels.len() as f64;
    assert!(mean > 60.0, "the cloud is lit: a mean of {mean}");
    assert!(
        spread < 20.0,
        "an even grey: the levels spread by {spread} about {mean}"
    );
    assert!(colour < 15.0, "grey: red and blue apart by {colour}");
    Ok(())
}

#[test]
fn layers_from_the_weather_menu() -> io::Result<()> {
    let (_server, chrome) = &mut open(&format!("still&{}", page::DAY))?;
    let c = clouds(chrome)?;
    assert_eq!(c["metar"], "9999 NSC", "{c}");
    assert!(c["ceiling"].is_null(), "{c}");
    assert_eq!(text(chrome, "ceiling")?, "");

    // Broken stratocumulus at 1,500 ft above sea level, and few cumulus
    // above it.
    page::press(chrome, "KeyO")?;
    assert_eq!(menu(chrome)?, "Weather");
    fill(chrome, "clouds", "BKN015SC/025 FEW040CU")?;
    page::pause_resume(chrome)?;
    chrome.wait_for(
        "JSON.parse(document.body.dataset.clouds).ceiling !== null",
        Duration::from_secs(300),
    )?;
    let c = clouds(chrome)?;
    // The airport is a metre or two above sea level: 1,493 ft above it,
    // which a METAR gives as 1,400.
    let ceiling = c["ceiling"].as_f64().unwrap();
    assert!((455.0..458.0).contains(&ceiling), "{c}");
    assert_eq!(c["metar"], "9999 BKN014 FEW039", "{c}");
    assert_eq!(text(chrome, "ceiling")?, "1400");
    // The menu shows them again, with their tops.
    page::press(chrome, "KeyO")?;
    let field = chrome.evaluate("JSON.parse(document.body.dataset.pause).fields.clouds")?;
    assert_eq!(field, serde_json::json!("BKN015SC/025 FEW040CU/090"));
    page::pause_discard(chrome)?;

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
