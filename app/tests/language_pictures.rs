//! Pictures of the page in another language (`LANGUAGE`) with a finger only,
//! as on an iPad, upright and on its side, and on a phone: the loading
//! screen, the prompt, the tutorial from its first step to the landing, the
//! menus, the list of actions, a lesson, Air Combat, warnings and crashes.
//!
//! The words are checked without a browser (`//app:headless_*_de_test`,
//! `//app:tutorial_words_test`, `//app:touch_labels_test`). The labels of the
//! touch controls are the page's own elements: here the browser's own measure
//! of each shows that it is inside the frame of its control.
//! The test is `manual`: a picture takes seconds on SwiftShader. The pictures
//! are in the outputs.

mod page;

use std::io;
use std::path::Path;

use browser::Chrome;
use serde_json::{Value, json};

/// CSS pixels, at two device pixels each: an iPad, the small one, the
/// largest, and a phone.
const SIZES: [(&str, u32, u32); 8] = [
    ("ipad", 1180, 820),
    ("ipad-upright", 820, 1180),
    ("ipad-9", 1024, 768),
    ("ipad-9-upright", 768, 1024),
    ("ipad-13", 1366, 1024),
    ("ipad-13-upright", 1024, 1366),
    ("phone", 844, 390),
    ("phone-upright", 390, 844),
];

/// The most that a picture waits for. A page that needs longer has stopped.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(240);

/// A still picture is drawn once, small and without the meter, which waits for
/// many frames: the pictures are for the words, which are drawn whole.
fn query(rest: &str) -> String {
    format!("still&scale=0.25&detail=0.05&buildings=none&meter=off&lang={}&{rest}&{}", std::env::var("LANGUAGE").expect("LANGUAGE is set by the build"), page::DAY)
}

fn size(chrome: &mut Chrome, (_, w, h): (&str, u32, u32)) -> io::Result<()> {
    let turned = if w > h { json!({"type": "landscapePrimary", "angle": 90}) } else { json!({"type": "portraitPrimary", "angle": 0}) };
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({"width": w, "height": h, "deviceScaleFactor": 2, "mobile": true, "screenWidth": w, "screenHeight": h, "screenOrientation": turned}),
    )?;
    Ok(())
}

/// The labels that leave their controls or are cut.
const FAULTS: &str = "[...document.querySelectorAll('#touch .tc, #touch .tpad')]
    .filter(e => !e.hidden && !e.hasAttribute('data-unplaced') && getComputedStyle(e).display !== 'none')
    .flatMap(e => [...e.querySelectorAll('span, em')].filter(l => l.textContent.trim()).map(l => [e, l]))
    .filter(([e, l]) => {
        const range = document.createRange(); range.selectNodeContents(l);
        const r = range.getBoundingClientRect(), b = e.getBoundingClientRect();
        const outside = e.matches('.tpad') || l.matches('em') || e.matches('[data-control=throttle].down');
        return r.left < 0 || r.right > innerWidth || r.top < 0 || r.bottom > innerHeight
            || !outside && (r.left < b.left + 1 || r.right > b.right - 1 || r.top < b.top + 1 || r.bottom > b.bottom - 1);
    })
    .map(([e, l]) => `${e.dataset.control ?? 'stick'}: ${l.textContent.replaceAll('\\n', ' ')}`)";

struct Pictures {
    chrome: Chrome,
    _server: gallery::Server,
    port: u16,
    faults: Vec<String>,
    since: std::time::Instant,
}

impl Pictures {
    fn new() -> io::Result<Pictures> {
        let server = gallery::serve(Path::new(&std::env::var("SERVER").expect("SERVER is set by the build")), &[])?;
        let mut chrome = Chrome::launch(SIZES[0].1, SIZES[0].2)?;
        size(&mut chrome, SIZES[0])?;
        // SwiftShader can take longer than the page's watchdog permits for a
        // frame. The watchdog starts at the first beat: this page has none.
        chrome.before_every_page("Object.defineProperty(window, 'ezfsBeat', { get() {}, set() {} })")?;
        chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
        Ok(Pictures { chrome, port: server.port, _server: server, faults: Vec::new(), since: std::time::Instant::now() })
    }

    fn wait(&mut self, what: &str) -> io::Result<Value> {
        let since = self.since.elapsed().as_secs_f64();
        let found = self.chrome.wait_for(what, PATIENCE);
        println!("{:.0} s for {what}", self.since.elapsed().as_secs_f64() - since);
        found
    }

    fn open(&mut self, rest: &str) -> io::Result<()> {
        let q = query(rest);
        page::fixed(&q);
        self.chrome.open(&format!("http://localhost:{}/?{q}", self.port))
    }

    /// The page open with its first picture, and the touch controls shown.
    fn load(&mut self, rest: &str) -> io::Result<()> {
        self.open(rest)?;
        self.wait("document.body?.dataset.settled === 'true'")?;
        self.tap(400.0, 300.0)?;
        self.wait("JSON.parse(document.body.dataset.touch ?? '{}').shown === true")?;
        Ok(())
    }

    fn scene(&mut self, rest: &str) -> io::Result<()> {
        self.chrome.evaluate(&format!("window.ezfsScene('?{}')", query(rest)))?;
        page::frames(&mut self.chrome, 3)?;
        self.wait("document.body.dataset.settled === 'true'").map(|_| ())
    }

    fn tap(&mut self, x: f64, y: f64) -> io::Result<()> {
        self.chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchStart", "touchPoints": [{"id": 3, "x": x, "y": y}]}))?;
        self.chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchEnd", "touchPoints": []}))?;
        page::frames(&mut self.chrome, 2)
    }

    fn control(&mut self, name: &str) -> io::Result<()> {
        let at = self.wait(&format!(
            "(e => e && !e.hidden && (r => [r.x + r.width / 2, r.y + r.height / 2])(e.getBoundingClientRect()))(document.querySelector('#touch .tc[data-side=right][data-control={name}]'))"
        ))?;
        self.tap(at[0].as_f64().unwrap_or(0.0), at[1].as_f64().unwrap_or(0.0))
    }

    /// A tap on the first row of the menu whose action is `action`'s.
    fn row(&mut self, action: &str) -> io::Result<()> {
        let at = self.wait(&format!(
            "(() => {{ const p = JSON.parse(document.body.dataset.pause ?? '{{}}'), d = JSON.parse(document.body.dataset.touch).drawn;
               const i = (p.actions ?? []).findIndex(a => {action}), r = d.rows[i - d.first]; return r && [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]; }})()"
        ))?;
        self.tap(at[0].as_f64().unwrap_or(0.0), at[1].as_f64().unwrap_or(0.0))
    }

    fn save(&mut self, name: &str) -> io::Result<()> {
        page::present_ui(&mut self.chrome)?;
        for fault in self.chrome.evaluate(FAULTS)?.as_array().into_iter().flatten() {
            self.faults.push(format!("{name}: {fault}"));
        }
        self.keep(name)
    }

    fn keep(&mut self, name: &str) -> io::Result<()> {
        let picture = self.chrome.screenshot()?;
        let dir = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR").expect("run by bazel");
        println!("{name} at {:.0} s", self.since.elapsed().as_secs_f64());
        std::fs::write(Path::new(&dir).join(format!("{name}.png")), picture)
    }

    /// What is on the screen, at each of `sizes`, and then at the first.
    fn sizes(&mut self, name: &str, sizes: &[(&str, u32, u32)]) -> io::Result<()> {
        for &s in sizes {
            self.turn(s)?;
            // A menu is drawn at once; the flight when the new size has its ground.
            self.wait("document.body.dataset.menu || document.body.dataset.settled === 'true'")?;
            self.save(&format!("{name}-{}", s.0))?;
        }
        self.turn(SIZES[0])
    }

    /// The page at `s`, once its controls are in their places there.
    fn turn(&mut self, s: (&str, u32, u32)) -> io::Result<()> {
        size(&mut self.chrome, s)?;
        self.wait(&format!("innerWidth === {} && innerHeight === {}", s.1, s.2))?;
        page::frames(&mut self.chrome, 3)
    }

    /// The message of an aircraft that flew into the ground.
    fn crashed(mut self, name: &str) -> io::Result<()> {
        self.wait("JSON.parse(document.body.dataset.flight ?? '{}').crashed === true")?;
        self.chrome.evaluate("new Promise(done => setTimeout(() => done(true), 5000))")?;
        self.sizes(name, &SIZES)?;
        self.end();
        Ok(())
    }

    fn end(self) {
        assert!(self.faults.is_empty(), "labels leave their controls:\n{}", self.faults.join("\n"));
    }
}

/// The first minute: the loading screen, the prompt, and the actions.
#[test]
fn start() -> io::Result<()> {
    let mut p = Pictures::new()?;
    p.open("offer")?;
    p.wait("document.body?.classList.contains('loading') && document.fonts.status === 'loaded'")?;
    for s in SIZES {
        size(&mut p.chrome, s)?;
        p.keep(&format!("00-loading-{}", s.0))?;
    }
    p.load("offer")?;
    p.sizes("01-prompt", &SIZES)?;
    p.control("actions")?;
    p.sizes("02-actions", &SIZES)?;
    p.end();
    Ok(())
}

#[test]
fn menus() -> io::Result<()> {
    let mut p = Pictures::new()?;
    p.load("offer")?;
    p.control("pause")?;
    p.wait("document.body.dataset.menu === 'Paused'")?;
    p.sizes("03-menu", &SIZES)?;
    for (n, screen) in ["Aircraft", "Airport", "Weather", "Time", "Weight & balance", "Controls", "Credits"].into_iter().enumerate() {
        // The last row of the menu is on the screen only when it is upright.
        if screen == "Credits" {
            p.turn(SIZES[1])?;
        }
        p.row(&format!("a.screen === '{screen}'"))?;
        p.wait(&format!("document.body.dataset.menu === '{screen}'"))?;
        p.sizes(&format!("04-menu-{n}"), &SIZES[..2])?;
        p.control("back")?;
        p.wait("document.body.dataset.menu === 'Paused'")?;
    }
    p.end();
    Ok(())
}

const STEPS: [&str; 23] = ["intro", "pitch", "roll", "yaw", "brake", "power", "roll-out", "rotate", "climb", "turn", "level", "trim", "trade", "slow", "stall", "recover", "flaps", "hold", "menu", "join", "approach", "final", "land"];

/// A browser without WebGPU, and a stop of the program.
#[test]
fn failures() -> io::Result<()> {
    for (name, gpu) in [
        ("30-no-webgpu", "undefined"),
        ("31-stopped", "({ requestAdapter() { throw new RangeError('Length out of range of buffer'); } })"),
    ] {
        let mut p = Pictures::new()?;
        p.chrome.before_every_page(&format!("Object.defineProperty(Navigator.prototype, 'gpu', {{ get: () => {gpu} }});"))?;
        p.open("still")?;
        p.wait("document.querySelector('#status.fatal')?.textContent")?;
        for s in SIZES {
            size(&mut p.chrome, s)?;
            p.keep(&format!("{name}-{}", s.0))?;
        }
    }
    Ok(())
}

/// The steps of the tutorial from `from`, `STEPS_EACH` of them.
fn tutorial(from: usize) -> io::Result<()> {
    let mut p = Pictures::new()?;
    p.load(&format!("tutorial={}", STEPS[from]))?;
    for (n, step) in STEPS.into_iter().enumerate().skip(from).take(STEPS_EACH) {
        p.scene(&format!("tutorial={step}"))?;
        p.wait(&format!("JSON.parse(document.body.dataset.tutorial ?? '{{}}').name === '{step}'"))?;
        let sizes = if ["intro", "yaw", "join", "land"].contains(&step) { &SIZES[..] } else { &SIZES[..2] };
        p.sizes(&format!("10-tutorial-{n:02}-{step}"), sizes)?;
    }
    p.end();
    Ok(())
}

const STEPS_EACH: usize = 8;

#[test]
fn tutorial_on_the_ground_and_up() -> io::Result<()> {
    tutorial(0)
}

#[test]
fn tutorial_in_the_air() -> io::Result<()> {
    tutorial(STEPS_EACH)
}

#[test]
fn tutorial_to_the_landing() -> io::Result<()> {
    tutorial(2 * STEPS_EACH)
}

#[test]
fn air_combat() -> io::Result<()> {
    let mut p = Pictures::new()?;
    p.load("mode=combat&aircraft=f4u")?;
    p.wait("JSON.parse(document.body.dataset.combat ?? '{}').ready === true")?;
    p.sizes("20-combat", &SIZES)?;
    // A round starts high: a finger holds the stick forward until the ground.
    let stick = "(r => [r.x + r.width / 2, r.y + r.height / 2])(document.querySelector('#touch .tpad').getBoundingClientRect())";
    let at = p.wait(stick)?;
    let (x, y) = (at[0].as_f64().unwrap_or(0.0), at[1].as_f64().unwrap_or(0.0));
    for (kind, y) in [("touchStart", y), ("touchMove", y - 60.0)] {
        p.chrome.devtools("Input.dispatchTouchEvent", json!({"type": kind, "touchPoints": [{"id": 3, "x": x, "y": y}]}))?;
    }
    p.wait("JSON.parse(document.body.dataset.flight ?? '{}').crashed === true")?;
    p.chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchEnd", "touchPoints": []}))?;
    p.crashed("23-combat-crash")
}

#[test]
fn lessons() -> io::Result<()> {
    let mut p = Pictures::new()?;
    p.load("aircraft=f4u&mode=combat&lesson=guns")?;
    for (n, lesson) in ["guns", "break"].into_iter().enumerate() {
        p.scene(&format!("aircraft=f4u&mode=combat&lesson={lesson}"))?;
        p.wait(&format!("JSON.parse(document.body.dataset.lesson ?? '{{}}').lesson === '{lesson}'"))?;
        p.sizes(&format!("2{}-lesson-{lesson}", n + 1), &SIZES)?;
    }
    p.end();
    Ok(())
}

/// What warns, and a crash.
#[test]
fn warnings() -> io::Result<()> {
    let mut p = Pictures::new()?;
    p.load("aircraft=f4u&agl=600&speed=140&flaps=50")?;
    p.sizes("24-warning", &SIZES)?;
    // A still flight does not move: this one does.
    let q = query("aircraft=f4u&agl=40&speed=90&pitch=-20").replace("still&", "");
    p.chrome.evaluate(&format!("window.ezfsScene('?{q}')"))?;
    p.crashed("25-crash")
}
