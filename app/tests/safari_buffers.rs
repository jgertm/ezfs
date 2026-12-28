//! The page starts in a browser that gives an empty range for each buffer
//! mapped at creation, as Safari sometimes does (`render::queue`), and then
//! shows Air Combat and the menu.
//!
//! A browser test: the fault is one of the browser's WebGPU. SwiftShader is
//! too slow for `bazelisk test //...`: `//render:render_test` checks there
//! that no code maps a buffer at creation. The picture is in the outputs.

mod page;

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;

/// The most that a picture waits for. A page that needs longer has stopped.
const PATIENCE: Duration = Duration::from_secs(240);

/// Safari's fault, for every buffer. The page's watchdog is off: SwiftShader
/// can take longer for a frame than it permits.
const FAULT: &str = "window.mapped = 0;
    const make = GPUDevice.prototype.createBuffer;
    GPUDevice.prototype.createBuffer = function (wanted) {
        const buffer = make.call(this, wanted);
        if (wanted.mappedAtCreation) { window.mapped++; buffer.getMappedRange = () => new ArrayBuffer(0); }
        return buffer;
    };
    Object.defineProperty(window, 'ezfsBeat', { get() {}, set() {} });";

fn query(rest: &str) -> String {
    let query = format!("still&scale=0.25&detail=0.05&buildings=none&meter=off&aircraft=f4u&{rest}{}", page::DAY);
    page::fixed(&query);
    query
}

/// Waits for `what`, or for the page's message that it stopped.
fn wait(chrome: &mut Chrome, what: &str) -> io::Result<()> {
    chrome.wait_for(&format!("({what}) || document.querySelector('#status.fatal') !== null"), PATIENCE)?;
    let fatal = chrome.evaluate("document.querySelector('#status.fatal')?.textContent ?? null")?;
    assert!(fatal.is_null(), "the page stopped: {fatal}");
    Ok(())
}

#[test]
fn the_page_starts_when_no_mapped_buffer_has_memory() -> io::Result<()> {
    let server = gallery::serve(Path::new(&std::env::var("SERVER").expect("SERVER is set by the build")), &[])?;
    let mut chrome = Chrome::launch(1180, 820)?;
    chrome.before_every_page(FAULT)?;
    chrome.open(&format!("http://localhost:{}/?{}", server.port, query("")))?;
    wait(&mut chrome, "document.body?.dataset.settled === 'true'")?;
    let dir = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR").expect("run by bazel");
    std::fs::write(Path::new(&dir).join("started.png"), chrome.screenshot()?)?;

    chrome.evaluate(&format!("window.ezfsScene('?{}')", query("mode=combat&")))?;
    wait(&mut chrome, "JSON.parse(document.body.dataset.combat ?? '{}').ready === true")?;
    page::press(&mut chrome, "Escape")?;
    wait(&mut chrome, "document.body.dataset.menu === 'Paused'")?;
    page::frames(&mut chrome, 3)?;
    wait(&mut chrome, "document.body.dataset.menu === 'Paused'")?;
    assert_eq!(page::number(&mut chrome, "window.mapped")?, 0.0, "buffers mapped at creation");
    Ok(())
}
