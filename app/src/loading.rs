//! The loading screen: one bar from nothing to a flight that can begin
//! (`progress`), and a word for what the start is doing. The page's
//! script fills the bar while the code downloads (web/page.html); from
//! then on it is filled here, from the bytes the page's start files
//! have brought (`gate::tally`), the shaders made and the files the
//! first picture waits for, and it reaches the end with the first
//! complete picture, when the loading screen goes.
//!
//! Each step of the start goes to the telemetry too, where there is a
//! session (`beacon`), as before.

use std::cell::RefCell;

use web_sys::Window;

#[derive(Default)]
struct Loading {
    start: progress::Start,
    bar: progress::Bar,
    /// The files the start asks for by name, each as stored and about as
    /// sent (`<meta name="ezfs-start">`, web/stamp.py), and how much of
    /// each has come, as stored.
    sizes: std::collections::BTreeMap<String, (u64, u64)>,
    received: std::collections::BTreeMap<String, u64>,
    done: bool,
    /// Whether the start waits for a recorded flight (`recorded`).
    recording: bool,
    /// When the bar or the files last moved, and when the picture's
    /// work began (the `renderer` mark), ms (`progress::give_up`).
    moved: f64,
    picture: Option<f64>,
    /// What was last seen of it, to tell a move.
    last: (u64, u32, u32, u32),
}

thread_local! {
    static LOADING: RefCell<Loading> = RefCell::new(Loading::default());
}

/// The files the start asks for by name and their sizes, as the build
/// wrote them into the page.
fn sizes(window: &Window) -> std::collections::BTreeMap<String, (u64, u64)> {
    window
        .document()
        .and_then(|d| d.query_selector(r#"meta[name="ezfs-start"]"#).ok().flatten())
        .and_then(|meta| serde_json::from_str(&meta.get_attribute("content").unwrap_or_default()).ok())
        .unwrap_or_default()
}

impl Loading {
    /// The bytes on the wire that have come: of each file, its share
    /// come as stored. The page's code had come before this ran.
    fn count(&mut self) {
        self.start.bytes = self
            .sizes
            .iter()
            .map(|(path, &(stored, wire))| {
                // The code is under `app/`: the build's own, or the scene page's.
                let code = path.starts_with("app/") && (path.ends_with(".js") || path.ends_with("_bg.wasm"));
                let come = if code { stored } else { self.received.get(path).copied().unwrap_or(0).min(stored) };
                if stored == 0 { wire } else { (wire as f64 * come as f64 / stored as f64) as u64 }
            })
            .sum();
    }
}

/// Shows the bar and the word as they are now.
fn show(loading: &mut Loading) {
    let s = &loading.start;
    let now = (s.bytes, s.shaders, s.files, s.files_waiting);
    if now != loading.last {
        loading.last = now;
        loading.moved = crate::platform::now();
    }
    let Some(document) = web_sys::window().and_then(|w| w.document()) else { return };
    let shown = loading.bar.show(&loading.start);
    if let Some(bar) = document.get_element_by_id("loading-bar") {
        let _ = bar.set_attribute("style", &format!("width: {:.2}%", 100.0 * shown));
    }
    if let Some(stage) = document.get_element_by_id("loading-stage") {
        let word = if crate::platform::connection::lost() { "No connection" } else if loading.recording { "Recording" } else { loading.start.doing().word() };
        stage.set_text_content(Some(&lang::say(word)));
    }
    // How far the step is: megabytes come, pipelines made, files of the
    // first picture come.
    if let Some(count) = document.get_element_by_id("loading-count") {
        let mb = |b: u64| b as f64 / 1e6;
        let text = match s.doing() {
            progress::Doing::Downloading if s.bytes_wanted > 0 => format!("{:.0} / {:.0} MB", mb(s.bytes), mb(s.bytes_wanted)),
            progress::Doing::Compiling if s.shaders_wanted > 0 => format!("{} / {}", s.shaders, s.shaders_wanted),
            progress::Doing::Drawing if s.files + s.files_waiting > 0 => format!("{} / {}", s.files, s.files + s.files_waiting),
            _ => String::new(),
        };
        count.set_text_content(Some(&text));
    }
    if let Some(step) = document.get_element_by_id("loading-step") {
        step.set_text_content(Some(&lang::say(&format!("Step {} / {}", s.doing().step(), progress::STEPS))));
    }
    if let Some(element) = document.get_element_by_id("loading") {
        let _ = element.set_attribute("data-progress", &format!("{shown:.4}"));
        // The bytes' part of the bar, of their share. The shaders and
        // the picture add to the bar while the files come.
        let bytes = if s.bytes_wanted > 0 { (s.bytes as f64 / s.bytes_wanted as f64).min(1.0) } else { 0.0 };
        let _ = element.set_attribute("data-bytes-come", &format!("{bytes:.4}"));
    }
}

/// Counts what the gate has fetched (`gate::tally`) into the bar: the
/// files of the first picture.
pub fn progress() {
    LOADING.with(|loading| {
        let Ok(mut loading) = loading.try_borrow_mut() else { return };
        if loading.done {
            return;
        }
        // Every file but those the start asks for by name is the
        // picture's: tiles, pages of indexes, meshes, lights. They are
        // counted once the start's own files have come: the ground under
        // the flight is asked for beside those.
        if loading.start.bytes < loading.start.bytes_wanted {
            return;
        }
        let (ended, waiting) = crate::gate::tally();
        loading.start.files = ended;
        loading.start.files_waiting = waiting;
        show(&mut loading);
    });
}

/// The connection has dropped, or is back (`connection::lost`).
pub fn connection() {
    LOADING.with(|loading| {
        let Ok(mut loading) = loading.try_borrow_mut() else { return };
        if !loading.done {
            show(&mut loading);
        }
    });
}

/// The start does not ask for the file at `path`, one of those the
/// build wrote into the page: its bytes are not waited for.
pub fn skipped(path: &str) {
    LOADING.with(|loading| {
        let Ok(mut loading) = loading.try_borrow_mut() else { return };
        if loading.sizes.remove(path).is_some() {
            loading.start.bytes_wanted = loading.sizes.values().map(|&(_, wire)| wire).sum();
            loading.count();
            show(&mut loading);
        }
    });
}

/// `received` bytes of the file at `path` have come, as stored.
pub fn arriving(path: &str, received: usize) {
    LOADING.with(|loading| {
        let Ok(mut loading) = loading.try_borrow_mut() else { return };
        if loading.done || !loading.sizes.contains_key(path) {
            return;
        }
        loading.received.insert(path.to_string(), received as u64);
        loading.count();
        show(&mut loading);
    });
}

/// A step of the start begins.
pub fn began(window: &Window, step: &str, detail: &str) {
    LOADING.with(|loading| {
        let Ok(mut loading) = loading.try_borrow_mut() else { return };
        if step == "webgpu" {
            loading.sizes = sizes(window);
            loading.start.bytes_wanted = loading.sizes.values().map(|&(_, wire)| wire).sum();
            loading.count();
            // Where the page's script left the bar.
            let shown = window.document().and_then(|d| d.get_element_by_id("loading")).and_then(|e| e.get_attribute("data-progress"));
            loading.bar.shown = shown.and_then(|s| s.parse().ok()).unwrap_or(0.0);
        }
        if step == "recording" {
            loading.recording = true;
        }
        // "pipelines", "<wanted>": that many are asked for, none made.
        if step == "pipelines" {
            loading.start.shaders = 0;
            loading.start.shaders_wanted = detail.trim().parse().unwrap_or(0);
        }
        show(&mut loading);
    });
    // The pipelines are some fifty, made at once and said done each on
    // its own: one is said only when it ends, and only if it took a
    // while or was refused. A record each way of every one was more in
    // ten seconds than the site's rate limit lets through, and what was
    // dropped was the end of the start. Every few seconds while they
    // are made, "pipelines made" says how many are and which are not.
    if is_pipeline(step) {
        crate::beacon::began_quietly(step);
    } else {
        crate::beacon::began(step, detail);
    }
}

fn is_pipeline(step: &str) -> bool {
    step.starts_with("pipeline ")
}

/// A pipeline's making is said if it took this long, ms: on a phone
/// whose browser compiles them for a minute, some fifty records in that
/// minute, within the site's 300; on a desktop, none.
const SLOW_PIPELINE_MS: f64 = 2000.0;

/// A step of the start ends.
pub fn ended(step: &str, detail: &str) {
    if step == "recording" {
        LOADING.with(|loading| {
            let Ok(mut loading) = loading.try_borrow_mut() else { return };
            loading.recording = false;
            show(&mut loading);
        });
    }
    // "pipeline <name>", "<n> of <wanted>": n are made.
    if is_pipeline(step) {
        if let Some((n, of)) = detail.split_once(" of ") {
            if let (Ok(n), Ok(of)) = (n.trim().parse::<u32>(), of.trim().parse::<u32>()) {
                LOADING.with(|loading| {
                    let Ok(mut loading) = loading.try_borrow_mut() else { return };
                    loading.start.shaders = n.max(loading.start.shaders);
                    loading.start.shaders_wanted = of;
                    show(&mut loading);
                });
            }
        }
        // Its count is the bar's alone: sent, it would send them all.
        crate::beacon::ended_if_slow(step, if detail == "refused" { detail } else { "" }, SLOW_PIPELINE_MS);
    } else {
        crate::beacon::ended(step, detail);
    }
}

/// The page reaches one of its marks (`telemetry::MARKS`): that stage
/// ends, and the next begins. At `assets` every file the start asks
/// for by name has come, whatever their sizes said; at `renderer` every
/// shader is made, and the picture's files begin; at `complete` the
/// flight can begin, and the loading screen goes.
pub fn marked(window: &Window, mark: &str) {
    if !telemetry::MARKS.contains(&mark) {
        return;
    }
    LOADING.with(|loading| {
        let Ok(mut loading) = loading.try_borrow_mut() else { return };
        match mark {
            // Every file asked for by name has come, whichever of the
            // aircraft's it was.
            "assets" => {
                loading.start.bytes = loading.start.bytes_wanted;
                (loading.start.files, loading.start.files_waiting) = crate::gate::tally();
            }
            "renderer" => {
                loading.start.shaders = loading.start.shaders_wanted.max(1);
                loading.start.shaders_wanted = loading.start.shaders;
                loading.picture = Some(crate::platform::now());
            }
            "complete" => loading.start.complete = true,
            _ => {}
        }
        show(&mut loading);
        loading.done |= loading.start.complete;
    });
    ended(mark, "");
    if mark == "complete" {
        crate::platform::set_body_class(window, "loading", false);
    }
    if let Some(next) = telemetry::next_mark(mark) {
        began(window, next, "");
    }
}

/// Called every frame until the picture is complete: shows the flight
/// anyway once the picture has stalled or taken too long
/// (`progress::give_up`), and says so to the telemetry.
pub fn waiting(window: &Window) {
    let gave_up = LOADING.with(|loading| {
        let Ok(mut loading) = loading.try_borrow_mut() else { return None };
        let now = crate::platform::now();
        let picture = loading.picture.map(|began| now - began);
        if loading.done || !progress::give_up(now - loading.moved, picture) {
            return None;
        }
        loading.done = true;
        let s = loading.start;
        Some(format!("{} of {} files of the picture, {:.0} s still, {:.0} s since the shaders", s.files, s.files + s.files_waiting, (now - loading.moved) / 1000.0, picture.unwrap_or(0.0) / 1000.0))
    });
    if let Some(detail) = gave_up {
        crate::beacon::began("shown incomplete", &detail);
        crate::beacon::ended("shown incomplete", &detail);
        crate::platform::set_body_class(window, "loading", false);
    }
}

/// The flight is ready to begin (`READY_REACH` in lib.rs): the bar ends
/// and the loading screen goes; what is farther streams in under the
/// flight. Once.
pub fn ready(window: &Window) {
    let first = LOADING.with(|loading| {
        let Ok(mut loading) = loading.try_borrow_mut() else { return false };
        if loading.done {
            return false;
        }
        loading.start.complete = true;
        show(&mut loading);
        loading.done = true;
        true
    });
    if first {
        crate::beacon::began("ready", "");
        crate::beacon::ended("ready", "");
        crate::platform::set_body_class(window, "loading", false);
    }
}
