//! A connection that drops in a browser, on the loading screen, which
//! draws nothing. A proxy before the server cuts one file halfway, then
//! gives no answer for it, then lets it through. What the rule does with
//! each is tested without a browser (`headless_connection.rs`). A browser
//! test: the errors of `fetch` and of a body that ends early, and the
//! `online` event, are the browser's.

mod page;

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread;
use std::time::Duration;

use browser::Chrome;
use serde_json::json;

const FILE: &str = "assets/terrain/terrain.json";
const HALF: u8 = 0;
const SILENT: u8 = 1;
const WHOLE: u8 = 2;

/// One request handed to the server on `server`, and its answer: `FILE`'s
/// as `fault` says.
fn pass(mut page: TcpStream, server: u16, fault: &AtomicU8) -> io::Result<()> {
    let mut head = Vec::new();
    let mut piece = [0; 4096];
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        match page.read(&mut piece)? {
            0 => return Ok(()),
            n => head.extend_from_slice(&piece[..n]),
        }
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    // Half of it once: the next request has no answer.
    let next = |fault| (fault == HALF).then_some(SILENT);
    let fault = match head.lines().next().is_some_and(|line| line.contains(FILE)) {
        true => fault.fetch_update(Ordering::SeqCst, Ordering::SeqCst, next).unwrap_or_else(|fault| fault),
        false => WHOLE,
    };
    if fault == SILENT {
        return Ok(());
    }
    let mut upstream = TcpStream::connect(("127.0.0.1", server))?;
    let kept = head.lines().filter(|line| !line.is_empty() && !line.to_ascii_lowercase().starts_with("connection:"));
    let asked = kept.map(|line| format!("{line}\r\n")).collect::<String>();
    upstream.write_all(format!("{asked}Connection: close\r\n\r\n").as_bytes())?;
    if fault == WHOLE {
        io::copy(&mut upstream, &mut page)?;
    } else {
        let mut answer = Vec::new();
        upstream.read_to_end(&mut answer)?;
        let body = answer.windows(4).position(|end| end == b"\r\n\r\n").expect("a head") + 4;
        page.write_all(&answer[..body + (answer.len() - body) / 2])?;
    }
    page.shutdown(Shutdown::Write)
}

/// The proxy's port.
fn proxy(server: u16, fault: Arc<AtomicU8>) -> io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || {
        for page in listener.incoming().flatten() {
            let fault = fault.clone();
            // A page that goes away ends its request.
            thread::spawn(move || pass(page, server, &fault));
        }
    });
    Ok(port)
}

#[test]
fn the_loading_screen_waits_for_a_connection_and_goes_on() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let fault = Arc::new(AtomicU8::new(HALF));
    let port = proxy(server.port, fault.clone())?;
    let c = &mut Chrome::launch(320, 240)?;
    let limit = Duration::from_secs(30);
    c.before_every_page(
        "window.said = []; const warn = console.warn; \
         console.warn = (...a) => { said.push([performance.now(), String(a[0])]); warn(...a); };",
    )?;
    c.devtools("Network.enable", json!({}))?;
    c.open(&format!("http://localhost:{port}/?still&{}&{}", page::COARSE, page::DAY))?;

    // Half a file, and then no answer: the screen says so, and each is one
    // line in the log.
    let stage = "document.getElementById('loading-stage')?.textContent";
    let drops = "said.filter(([, line]) => line.includes('no connection'))";
    c.wait_for(&format!("window.said && {drops}.length >= 4"), limit)?;
    assert_eq!(c.evaluate(stage)?, "No connection");
    let lines = c.evaluate(&format!("{drops}.map(([, line]) => line)"))?;
    eprintln!("{lines:#}");
    for (line, seconds) in lines.as_array().expect("lines").iter().zip([1, 2, 4, 8]) {
        let line = line.as_str().expect("a line");
        assert!(line.contains(FILE) && line.ends_with(&format!("): asked again in {seconds} s")) && !line.contains('\n'), "{line:?}");
    }

    // The browser is online again: the file is asked for at once, not
    // after the wait, and the start goes on to its next step.
    let network = |offline: bool| json!({"offline": offline, "latency": 0, "downloadThroughput": -1, "uploadThroughput": -1});
    c.devtools("Network.emulateNetworkConditions", network(true))?;
    fault.store(WHOLE, Ordering::SeqCst);
    c.devtools("Network.emulateNetworkConditions", network(false))?;
    c.wait_for(&format!("!['No connection', 'Downloading'].includes({stage})"), limit)?;
    let waited = c.evaluate(&format!(
        "Math.max(...performance.getEntriesByType('resource').filter(e => e.name.includes('{FILE}')).map(e => e.startTime)) - {drops}.at(-1)[0]"
    ))?;
    eprintln!("asked for again after {waited} ms");
    assert!(waited.as_f64().is_some_and(|ms| ms > 0.0 && ms < 8000.0), "asked for again after {waited} ms");
    Ok(())
}
