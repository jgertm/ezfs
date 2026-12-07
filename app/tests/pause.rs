//! Drive the real GPU pause UI through keyboard, gamepad and canvas clicks.
mod page;
use browser::Chrome;
use serde_json::Value;
use std::io;
use std::time::Duration;
fn open() -> io::Result<(gallery::Server, Chrome)> {
    let server = gallery::serve(std::path::Path::new(&std::env::var("SERVER").unwrap()), &[])?;
    let mut c = Chrome::launch(640, 480, browser::Renderer::of_test()?)?;
    c.answer_within(Duration::from_secs(60))?;
    c.open(&format!(
        "http://localhost:{}/?{}&{}&still&wind=0,0&pixels=320x200",
        server.port,
        page::DAY,
        page::SCALE
    ))?;
    eprintln!("waiting for initial frame");
    c.wait_for("document.body?.dataset.settled === 'true' || document.querySelector('#status')?.textContent.includes('panicked')",Duration::from_secs(120))?;
    eprintln!("loaded: {:?}",c.evaluate("({settled:document.body.dataset.settled,status:document.querySelector('#status')?.textContent})")?);
    Ok((server, c))
}
fn state(c: &mut Chrome) -> io::Result<Value> {
    c.evaluate("JSON.parse(document.body.dataset.pause ?? 'null')")
}
fn choose(c: &mut Chrome, label: &str) -> io::Result<()> {
    eprintln!("choose {label}");
    let s = state(c)?;
    let rows = s["rows"].as_array().expect("pause rows");
    let target = rows
        .iter()
        .position(|r| r.as_str().unwrap_or("").starts_with(label))
        .unwrap_or_else(|| panic!("{label} absent: {s}"));
    let focus = s["focus"].as_u64().unwrap() as usize;
    let key = if target >= focus { "ArrowDown" } else { "ArrowUp" };
    for _ in 0..=rows.len() {
        if state(c)?["focus"].as_u64() == Some(target as u64) { break; }
        page::press(c, key)?;
    }
    assert_eq!(state(c)?["focus"].as_u64(), Some(target as u64));
    page::press(c, "Enter")?;
    c.evaluate(
        "new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done(true))))",
    )?;
    Ok(())
}
#[test]
fn changes_are_staged_across_screens_and_committed_on_resume() -> io::Result<()> {
    let (_server, mut c) = open()?;
    eprintln!("starting staging test");
    let address = c.evaluate("location.search")?;
    let before = c.evaluate("JSON.parse(document.body.dataset.weather)")?;
    page::press(&mut c, "Escape")?;
    c.wait_for(
        "document.body.dataset.menu === 'Paused'",
        Duration::from_secs(45),
    )?;
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(
            std::path::Path::new(&dir).join("pause.png"),
            c.screenshot()?,
        )?;
    }
    choose(&mut c, "Weather")?;
    page::press(&mut c, "ArrowDown")?;
    page::press(&mut c, "ArrowRight")?;
    c.wait_for(
        "JSON.parse(document.body.dataset.pause).fields['wind-speed'] === '1'",
        Duration::from_secs(45),
    )?;
    page::press(&mut c, "Escape")?;
    choose(&mut c, "Time of day")?;
    choose(&mut c, "Noon")?;
    page::press(&mut c, "Escape")?;
    choose(&mut c, "Weight & balance")?;
    page::press(&mut c, "ArrowRight")?;
    page::press(&mut c, "Escape")?;
    choose(&mut c, "Credits")?;
    page::press(&mut c, "ArrowDown")?;
    page::press(&mut c, "Escape")?;
    assert_eq!(
        c.evaluate("JSON.parse(document.body.dataset.weather)")?,
        before
    );
    let frozen = page::flight(&mut c)?["utc"].clone();
    c.evaluate("new Promise(done=>setTimeout(()=>done(true),300))")?;
    assert_eq!(page::flight(&mut c)?["utc"], frozen);
    choose(&mut c, "Weather")?;
    assert_eq!(state(&mut c)?["fields"]["wind-speed"], "1");
    page::pick(&mut c, "weather-preset", "Coastal marine layer")?;
    assert_eq!(state(&mut c)?["fields"]["marine"], "427,300");
    page::pick(&mut c, "weather-preset", "Scattered cumulus")?;
    assert_eq!(state(&mut c)?["fields"]["clouds"], "SCT035CU/065");
    assert_eq!(state(&mut c)?["fields"]["marine"], "none");
    page::pick(&mut c, "weather-preset", "High scattered cirrus")?;
    assert_eq!(state(&mut c)?["fields"]["clouds"], "SCT250CI/300");
    page::pick(&mut c, "weather-preset", "Clear and calm")?;
    assert_eq!(state(&mut c)?["fields"]["marine"], "none");
    assert_eq!(state(&mut c)?["fields"]["wind-speed"], "0");
    assert_eq!(c.evaluate("JSON.parse(document.body.dataset.weather)")?, before);
    page::press(&mut c, "Escape")?;
    // What is staged is counted on the first row: the weather, the
    // time and the loading.
    assert_eq!(state(&mut c)?["rows"][0], "Apply 3 and resume");
    choose(&mut c, "Apply 3 and resume")?;
    c.wait_for("!document.body.dataset.menu", Duration::from_secs(45))?;
    let after = c.evaluate("JSON.parse(document.body.dataset.weather)")?;
    // The address says what was applied (app/src/settings.rs), the
    // switches that are not settings kept as they were.
    let now = c.evaluate("location.search")?;
    let now = now.as_str().unwrap_or("");
    assert!(
        now.starts_with("?scale=off&still&pixels=320x200&date=")
            && now.contains("&wind=0,0&temperature=18&pressure=1013&visibility=80&aerosol=continental-clean&load="),
        "{address} became {now}"
    );
    assert_ne!(after, before);
    page::press(&mut c, "Escape")?;
    choose(&mut c, "Weather")?;
    page::press(&mut c, "ArrowRight")?;
    page::press(&mut c, "Escape")?;
    choose(&mut c, "Discard")?;
    assert_eq!(
        c.evaluate("JSON.parse(document.body.dataset.weather)")?,
        after
    );
    choose(&mut c, "Resume")?;
    c.wait_for("!document.body.dataset.menu", Duration::from_secs(45))?;
    assert_eq!(
        c.evaluate("JSON.parse(document.body.dataset.weather)")?,
        after
    );
    assert_eq!(c.evaluate("!!document.getElementById('menu')")?, false);
    let problems = gallery::problems(&mut c);
    assert!(problems.is_empty(), "{problems:#?}");
    Ok(())
}
#[test]
fn gamepad_edges_and_pointer_share_focus() -> io::Result<()> {
    let (_server, mut c) = open()?;
    c.evaluate("window.pad={id:'test',index:0,connected:true,mapping:'standard',timestamp:1,axes:[0,0,0,0],buttons:Array.from({length:17},()=>({value:0,pressed:false}))}; navigator.getGamepads=()=>[pad]; true")?;
    let button = |c: &mut Chrome, i: usize, on: bool| {
        c.evaluate(&format!("pad.buttons[{i}]={{value:{},pressed:{on}}}; pad.timestamp++; new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done(true))))",if on {1}else{0})).map(|_|())
    };
    button(&mut c, 9, true)?;
    c.wait_for(
        "document.body.dataset.menu === 'Paused'",
        Duration::from_secs(45),
    )?;
    button(&mut c, 9, true)?;
    assert_eq!(page::menu(&mut c)?, "Paused");
    button(&mut c, 9, false)?;
    // The d-pad steps over the empty rows that part the groups.
    let aircraft_row = state(&mut c)?["rows"].as_array().unwrap().iter().position(|r| r.as_str().unwrap().starts_with("Aircraft")).unwrap();
    button(&mut c, 13, true)?;
    button(&mut c, 13, false)?;
    assert_eq!(state(&mut c)?["focus"], aircraft_row);
    button(&mut c, 0, true)?;
    button(&mut c, 0, false)?;
    assert_eq!(page::menu(&mut c)?, "Aircraft");
    let aircraft = state(&mut c)?;
    let options: Vec<_> = aircraft["actions"].as_array().unwrap().iter().enumerate()
        .filter(|(_, a)| a["kind"] == "aircraft").map(|(i, _)| i).collect();
    // A row an aircraft: its speeds are beside the rows, not among them.
    assert_eq!(options[1], options[0] + 1, "a row an aircraft");
    button(&mut c, 13, true)?;
    button(&mut c, 13, false)?;
    assert_eq!(state(&mut c)?["focus"], options[1]);
    button(&mut c, 12, true)?;
    button(&mut c, 12, false)?;
    assert_eq!(state(&mut c)?["focus"], options[0]);
    button(&mut c, 1, true)?;
    button(&mut c, 1, false)?;
    assert_eq!(page::menu(&mut c)?, "Paused");
    assert_eq!(state(&mut c)?["focus"], aircraft_row);
    // Pointer activation uses the same row and remembered focus. The
    // 320 x 200 canvas is stretched to the 640 x 480 browser viewport.
    c.click(110.0, 240.0)?;
    c.wait_for(
        "document.body.dataset.menu === 'Aircraft'",
        Duration::from_secs(45),
    )?;
    // Upper-left breadcrumb is also the pointer/touch Back target.
    c.click(20.0, 20.0)?;
    assert_eq!(page::menu(&mut c)?, "Paused");
    button(&mut c, 9, true)?;
    c.wait_for("!document.body.dataset.menu", Duration::from_secs(45))?;
    button(&mut c, 9, false)?;
    // A calibrated layout maps physical buttons to the same menu actions.
    c.evaluate("(() => { const buttons=Array.from({length:17},(_,i)=>({Button:i})); buttons[9]={Button:8}; buttons[0]={Button:2}; buttons[1]={Button:3}; buttons[12]={Button:13}; buttons[13]={Button:12}; localStorage.setItem('ezfs.pad.v1:remapped',JSON.stringify({axes:[],buttons})); pad.id='remapped';pad.mapping='';pad.timestamp++; return true; })()")?;
    button(&mut c, 8, true)?;
    button(&mut c, 8, false)?;
    assert_eq!(page::menu(&mut c)?, "Paused");
    button(&mut c, 12, true)?;
    button(&mut c, 12, false)?;
    assert_eq!(state(&mut c)?["focus"], aircraft_row);
    button(&mut c, 2, true)?;
    button(&mut c, 2, false)?;
    assert_eq!(page::menu(&mut c)?, "Aircraft");
    button(&mut c, 3, true)?;
    button(&mut c, 3, false)?;
    assert_eq!(page::menu(&mut c)?, "Paused");
    button(&mut c, 8, true)?;
    button(&mut c, 8, false)?;
    c.wait_for("!document.body.dataset.menu", Duration::from_secs(45))?;
    let problems = gallery::problems(&mut c);
    assert!(problems.is_empty(), "{problems:#?}");
    Ok(())
}
/// The About row opens the About page in a tab of its own, the flight
/// staying in this one; the page names the build served, the repository's
/// issues (about/defs.bzl), the Deck's page and the Credits.
#[test]
fn about_opens_the_about_page() -> io::Result<()> {
    let (server, mut c) = open()?;
    c.evaluate("window.opened=[]; window.open=(url,target)=>{opened.push([url,target]); return null}; true")?;
    page::press(&mut c, "Escape")?;
    c.wait_for("document.body.dataset.menu === 'Paused'", Duration::from_secs(45))?;
    choose(&mut c, "About")?;
    assert_eq!(c.evaluate("opened")?, serde_json::json!([["/about/", "_blank"]]));
    assert_eq!(c.evaluate("document.body.dataset.menu")?, "Paused", "the flight is still here");
    let build = c.evaluate("fetch('/web/build.txt').then(r=>r.text()).then(t=>t.trim())")?;
    c.open(&format!("http://localhost:{}/about/", server.port))?;
    // Asked while the About page is still loading too: until it has a
    // body every part may be missing, which must read as not yet, not
    // throw (a wait whose expression throws fails at once).
    c.wait_for("document.body?.dataset.credits > 0 && (document.getElementById('build')?.textContent ?? '…') !== '…'", Duration::from_secs(30))?;
    assert_eq!(c.evaluate("document.getElementById('build').textContent")?, build);
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(std::path::Path::new(&dir).join("about.png"), c.screenshot()?)?;
    }
    let repository = std::env::var("REPOSITORY").unwrap();
    assert_eq!(c.evaluate("document.getElementById('issues').href")?, format!("{repository}/issues"));
    assert_eq!(c.evaluate("new URL(document.getElementById('deck').href).pathname")?, "/deck/");
    assert_eq!(c.evaluate("document.querySelector('#sources a')?.textContent")?, "Departure Mono / Helena Zhang / SIL OFL 1.1");
    Ok(())
}

/// A note belongs to the screen it was said on: an unknown airport code
/// is not still reported on Weather, nor the want of a gamepad on the
/// flight once the menu is closed.
#[test]
fn notes_belong_to_their_screen() -> io::Result<()> {
    let (_server, mut c) = open()?;
    c.evaluate("navigator.getGamepads = () => [null, null, null, null]; true")?;
    page::press(&mut c, "Escape")?;
    c.wait_for("document.body.dataset.menu === 'Paused'", Duration::from_secs(45))?;
    choose(&mut c, "Airport")?;
    c.wait_for("JSON.parse(document.body.dataset.pause).airports_ready", Duration::from_secs(45))?;
    page::fill(&mut c, "airport-code", "KXYZ")?;
    let said = state(&mut c)?["note"].as_str().unwrap_or("").to_string();
    assert!(!said.is_empty(), "an unknown code is reported");
    page::press(&mut c, "Escape")?;
    choose(&mut c, "Weather")?;
    assert_eq!(state(&mut c)?["note"], "", "the airport's note on Weather");
    // A value stepped keeps its decimals, and no more: 5.5 km stepped
    // down is 5.0, to the step's multiple (before 2026-12-07, 1.1 less
    // one was 0.10000000000000009).
    page::fill(&mut c, "visibility", "5.5")?;
    let before = state(&mut c)?["fields"]["visibility"].as_str().unwrap().to_string();
    assert_eq!(before, "5.5");
    page::focus_row(&mut c, "Visibility")?;
    page::press(&mut c, "ArrowLeft")?;
    let after = state(&mut c)?["fields"]["visibility"].as_str().unwrap().to_string();
    assert_eq!(after, "5.0", "{before} stepped");
    page::press(&mut c, "Escape")?;
    // Back to the code it had, so that the flight can resume.
    choose(&mut c, "Discard")?;
    choose(&mut c, "Controls")?;
    choose(&mut c, "Gamepad")?;
    c.wait_for("document.body.dataset.menu === 'Gamepad'", Duration::from_secs(45))?;
    choose(&mut c, "Set up gamepad")?;
    assert!(page::text(&mut c, "setup")?.contains("No gamepad"), "the want of a pad is said");
    page::press(&mut c, "Escape")?;
    c.wait_for("document.body.dataset.menu === 'Controls'", Duration::from_secs(45))?;
    page::press(&mut c, "Escape")?;
    c.wait_for("document.body.dataset.menu === 'Paused'", Duration::from_secs(45))?;
    choose(&mut c, "Resume")?;
    c.wait_for("!document.body.dataset.menu", Duration::from_secs(45))?;
    page::frames(&mut c, 3)?;
    assert_eq!(page::text(&mut c, "setup")?, "", "the want of a pad stays on the flight");
    Ok(())
}
