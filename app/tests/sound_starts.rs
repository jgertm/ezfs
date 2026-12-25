//! When the sound starts (web/sound.js), with Chrome's rule that a page
//! is silent until a user activation. The simulator does not start:
//! the test sends the words of each frame.
//!
//! Chrome gives no way to press a pad. Its press is an activation that
//! no event tells of, inside `getGamepads()` (`NavigatorGamepad::
//! Gamepads`, blink's modules/gamepad/navigator_gamepad.cc): here a
//! script run with DevTools' `userGesture`, which is the same call.

mod page;

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use serde_json::{Value, json};

const SOON: Duration = Duration::from_secs(20);

/// The page's own sound, fed at full volume each frame, and a pad.
const FLY: &str = "(() => {
    window.held = false;
    navigator.getGamepads = () => [{ index: 0, id: 'pad', connected: true, mapping: 'standard', axes: [0, 0, 0, 0], buttons: [{ pressed: held, value: +held }] }];
    const s = window.ezfsSound;
    const words = new Float64Array(INPUTS);
    words[words.length - 1] = 1;
    s.configure(true);
    s.aircraft(new Float64Array(AIRCRAFT));
    const frame = () => { s.inputs(words); requestAnimationFrame(frame); };
    frame();
})()";

const RUNNING: &str = "ezfsSound.state().context === 'running' && ezfsSound.state().heard?.received > 0";

/// A page of the site that is not the simulator, with its sound.
fn open(chrome: &mut Chrome, port: u16) -> io::Result<()> {
    chrome.open(&format!("http://localhost:{port}/web/manifest.webmanifest"))?;
    chrome.wait_for("location.protocol === 'http:' && document.readyState === 'complete' && !window.ezfsSound", SOON)?;
    chrome.evaluate(
        "(async () => {
            const build = (await fetch('/', { method: 'HEAD' })).headers.get('X-Ezfs-Build');
            const { Sound } = await import(`/web/sound.js?build=${build}`);
            window.ezfsSound = new Sound(build);
        })()",
    )?;
    Ok(())
}

fn fly(chrome: &mut Chrome) -> io::Result<()> {
    chrome.evaluate(&FLY.replace("INPUTS", &sound::INPUT_WORDS.to_string()).replace("AIRCRAFT", &sound::AIRCRAFT_WORDS.to_string()))?;
    Ok(())
}

fn context(chrome: &mut Chrome) -> io::Result<Value> {
    chrome.evaluate("ezfsSound.state().context")
}

#[test]
fn the_sound_starts_with_the_first_activation() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(640, 480)?;

    // A pad alone. It connects before any activation, and the context
    // made then is refused: Chrome's rule is on.
    open(chrome, server.port)?;
    fly(chrome)?;
    page::frames(chrome, 10)?;
    assert_eq!(context(chrome)?, Value::Null, "nothing is asked of audio before a gesture");
    chrome.evaluate("dispatchEvent(new Event('gamepadconnected'))")?;
    chrome.wait_for("ezfsSound.state().running", SOON)?;
    assert_eq!(context(chrome)?, "suspended");
    assert_eq!(chrome.evaluate("ezfsSound.refused()")?, false, "no button was pressed yet");
    // A browser that counts no pad, as Firefox: the page can say so.
    chrome.evaluate("window.held = true")?;
    chrome.wait_for("ezfsSound.refused()", SOON)?;
    assert_eq!(context(chrome)?, "suspended");
    // Chrome counts the button, and fires no event.
    chrome.devtools("Runtime.evaluate", json!({"expression": "0", "userGesture": true}))?;
    chrome.wait_for(RUNNING, SOON)?;
    assert_eq!(chrome.evaluate("ezfsSound.refused()")?, false);

    // The context stops by itself, as when an output device goes.
    chrome.evaluate("(window.held = false, ezfsSound.context.suspend())")?;
    chrome.wait_for(RUNNING, SOON)?;

    // A key before the app has turned the sound on, and none after.
    open(chrome, server.port)?;
    page::press(chrome, "KeyW")?;
    fly(chrome)?;
    chrome.wait_for(RUNNING, SOON)?;

    // A click.
    open(chrome, server.port)?;
    fly(chrome)?;
    chrome.click(100.0, 100.0)?;
    chrome.wait_for(RUNNING, SOON)?;
    Ok(())
}
