//! Replay of a session record (record/README.md, "Replay"): the
//! program starts the simulator where the last key item before the
//! window has it, gives it the recorded inputs and levels, and flies
//! each recorded frame at its recorded time. With no window it writes
//! stills and a clip; in a window it shows the frames at their recorded
//! pace and measures its own frame times. Either way it writes
//! `frames.csv`, each replayed frame's times beside the recorded ones,
//! and `replay.json`, how far the replayed flight came from the
//! recorded one.
//!
//! `fly` is the other half of the picture test: a flight with no window
//! at a fixed 60 Hz, recorded, with pictures at chosen frames.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use app::native::{Options, Sim};
use record::files::{self, Session};
use record::{Frame, Header, Item, Key};

use crate::Cli;

/// The longest a replay waits for the ground or the picture before a
/// frame, s: past it the frame flies with what is there, and the
/// replay says so.
const WAIT_MOST: f64 = 120.0;

/// How long a replay flies before its window, at least, s: the caches
/// the picture is drawn from (shadow cascades, the terrain's heights for
/// its shadows, kept clouds) fill over the first seconds after a start,
/// and a still before then is not the recorded picture.
pub const WARM: f64 = 5.0;

/// One replayed frame: the recorded frame, and what the replay took.
struct Row {
    recorded: Frame,
    /// The replay's interval since the frame before, its page's time and
    /// the GPU's time, ms; and how far its aircraft was from the
    /// recorded one, m, and its attitude, rad.
    interval_ms: f64,
    cpu_ms: f64,
    gpu_ms: Option<f64>,
    distance: f64,
    angle: f64,
    waited: u32,
    /// The share of the window's size that the frame was drawn at.
    scale: f32,
}

/// What a step of a replay did.
pub enum Step {
    /// Waited for the ground or the picture: a frame that flies nothing.
    Waited,
    /// Flew a recorded frame.
    Flew,
    Done,
}

pub struct Replayer {
    items: Vec<Item>,
    at: usize,
    pub key: Key,
    pub header: Header,
    from: f64,
    to: f64,
    stills: Vec<f64>,
    clip_every: Option<u32>,
    /// The video of the window (`--video`), and how many frames it has.
    video: Option<(crate::film::Reel, u64)>,
    out: PathBuf,
    rows: Vec<Row>,
    /// Frames replayed in the window, waits before the next one, and
    /// when the last frame ended.
    flown: u32,
    waits: u32,
    waiting_since: Option<Instant>,
    last: Option<Instant>,
    /// The replay draws its frames for pictures: every one is drawn.
    pictures: bool,
    /// A level held in place of the recorded ones (`--replay-level`),
    /// and words added to the address (`--replay-query`).
    level: Option<record::Level>,
    extra: String,
    /// The size is `--size`'s, not the record's.
    sized: bool,
    /// The terrain tiles of the last second item passed, and when.
    second: Option<(u32, u64, f64)>,
    /// Each still: its name, and the terrain tiles drawn with it against
    /// the recorded ones.
    stills_tiles: Vec<serde_json::Value>,
    /// The UTC time of the last frame flown.
    last_utc: f64,
    notes: Vec<String>,
}

/// The session in `path` (a session's directory, or a directory of
/// sessions with `--from` picking the one that covers it).
fn find_session(path: &Path, from: Option<f64>) -> Result<Session, String> {
    let sessions = files::sessions(path);
    if sessions.is_empty() {
        return Err(format!("{}: no session record", path.display()));
    }
    match from {
        None if sessions.len() == 1 => Ok(sessions.into_iter().next().unwrap()),
        None => Err(format!("{}: {} sessions; say which with --from", path.display(), sessions.len())),
        Some(t) => sessions.into_iter().rev().find(|s| s.started() <= t).ok_or(format!("no session before {}", record::iso(t))),
    }
}

impl Replayer {
    /// Reads the session and the items of the window `from..to` (the
    /// whole session where not given), from the last key item at or
    /// before `from`.
    pub fn load(cli: &Cli, path: &Path, out: &Path) -> Result<Replayer, String> {
        let local = 0;
        let time = |t: &Option<String>| t.as_deref().map(|t| record::parse_time(t, local).ok_or(format!("{t}: not a time as 2026-12-13T10:15:00Z"))).transpose();
        let (from, to) = (time(&cli.from)?, time(&cli.to)?);
        let session = find_session(path, from)?;
        let (from, to) = (from.unwrap_or(f64::NEG_INFINITY), to.unwrap_or(f64::INFINITY));
        let mut items = Vec::new();
        let mut header = None;
        for chunk in files::covering(&session, from - WARM * 1000.0 - record::KEY_EVERY, to) {
            let read = files::read_chunk_file(&chunk.path)?;
            header.get_or_insert(read.header);
            items.extend(read.items);
        }
        let header = header.ok_or("no chunk covers the window")?;
        // The last key item `WARM` or more before the window's start, or
        // the first.
        let at = items
            .iter()
            .enumerate()
            .filter_map(|(n, item)| match item {
                Item::Key(key) if key.utc <= from - WARM * 1000.0 => Some(n),
                _ => None,
            })
            .next_back()
            .or_else(|| items.iter().position(|i| matches!(i, Item::Key(_))))
            .ok_or("no key item to start from")?;
        let Item::Key(key) = items[at].clone() else { unreachable!() };
        let mut stills = cli.stills.iter().map(|t| record::parse_time(t, local).ok_or(format!("{t}: not a time"))).collect::<Result<Vec<_>, _>>()?;
        stills.sort_by(f64::total_cmp);
        std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
        let pictures = !stills.is_empty() || cli.clip_every.is_some() || cli.video.is_some();
        let size = cli.size.unwrap_or((header.size[0], header.size[1]));
        let video = cli.video.as_deref().map(|path| crate::film::reel(path, size, crate::film::RATE)).transpose()?.map(|reel| (reel, 0));
        let level = cli.replay_level.as_deref().map(parse_level).transpose()?;
        let extra = cli.replay_query.clone().unwrap_or_default();
        Ok(Replayer { items, at: at + 1, key, header, from, to, stills, clip_every: cli.clip_every, video, out: out.to_path_buf(), rows: Vec::new(), flown: 0, waits: 0, waiting_since: None, last: None, pictures, level, extra, sized: cli.size.is_some(), second: None, stills_tiles: Vec::new(), last_utc: f64::NAN, notes: Vec::new() })
    }

    /// The items after the key item, up to the end of the window, for a
    /// flight at this machine's own pace (`live::Live`), and its address.
    pub fn into_live(self) -> (Key, Vec<Item>, String) {
        let extra = self.extra.trim_start_matches(['?', '&']);
        let address = format!("{}&sound=off{}{extra}", self.key.address, if extra.is_empty() { "" } else { "&" });
        let to = self.to;
        let items = self.items.into_iter().skip(self.at).take_while(|i| !matches!(i, Item::Frame(f) if f.utc > to)).collect();
        (self.key, items, address)
    }

    /// The recorded clock time of the next frame to fly, and of the
    /// last flown.
    pub fn next_now(&self) -> Option<f64> {
        self.items[self.at..].iter().find_map(|i| if let Item::Frame(f) = i { Some(f.now) } else { None })
    }

    pub fn last_now(&self) -> Option<f64> {
        self.items[..self.at].iter().rev().find_map(|i| if let Item::Frame(f) = i { Some(f.now) } else { None })
    }

    /// Whether the replay writes pictures.
    pub fn pictures(&self) -> bool {
        self.pictures
    }

    /// The address the simulator starts with: the key item's, with the
    /// level held by the record and no sound.
    pub fn query(&self) -> String {
        let extra = self.extra.trim_start_matches(['?', '&']);
        let extra = if extra.is_empty() { String::new() } else { format!("&{extra}") };
        format!("{}&fidelity=fed&sound=off{extra}", self.key.address)
    }

    /// Puts the simulator at the key item.
    pub fn begin(&mut self, sim: &mut Sim) -> Result<(), String> {
        if self.pictures {
            sim.draw_every_frame();
            sim.replay_draws();
        }
        sim.replay_key(&self.key)?;
        if let Some(level) = &self.level {
            sim.hold_level(level);
        }
        Ok(())
    }

    /// One step: a wait for what the next frame needs, or the inputs up
    /// to it and the frame.
    pub fn step(&mut self, sim: &mut Sim) -> Step {
        // The next frame, with the inputs before it.
        let Some(next) = self.items[self.at..].iter().position(|i| matches!(i, Item::Frame(_))).map(|n| self.at + n) else { return Step::Done };
        let Item::Frame(frame) = self.items[next] else { unreachable!() };
        if frame.utc > self.to {
            return Step::Done;
        }
        let complete = frame.flags & record::flags::COMPLETE != 0;
        let since = *self.waiting_since.get_or_insert_with(Instant::now);
        let ready = sim.ground_ready() && (!complete || sim.completed());
        if !ready && since.elapsed().as_secs_f64() < WAIT_MOST {
            sim.replay_wait();
            self.waits += 1;
            return Step::Waited;
        }
        if !ready {
            self.notes.push(format!("{}: flown after {WAIT_MOST} s without the ground or the picture complete", record::iso(frame.utc)));
        }
        self.waiting_since = None;
        for item in &self.items[self.at..next] {
            if let Item::Second(s) = item {
                self.second = Some((s.tiles, s.tiles_hash, self.last_utc));
            }
            match (item, &self.level) {
                (Item::Level(_), Some(_)) => {}
                (Item::Resize { .. }, _) if self.sized => {}
                _ => sim.replay_item(item),
            }
        }
        self.at = next + 1;
        self.last_utc = frame.utc;
        let began = Instant::now();
        let (distance, angle) = sim.replay_frame(&frame);
        // The page's time by the machine's clock: the page's own clock
        // is held at the recorded time, and measures nothing.
        let cpu_ms = began.elapsed().as_secs_f64() * 1000.0;
        let interval_ms = self.last.map_or(0.0, |last| (began - last).as_secs_f64() * 1000.0);
        self.last = Some(began);
        if frame.utc >= self.from {
            let (_, gpu_ms) = sim.frame_ms();
            self.rows.push(Row { recorded: frame, interval_ms, cpu_ms, gpu_ms, distance, angle, waited: std::mem::take(&mut self.waits), scale: sim.renderer().scale() });
            self.capture(sim, &frame);
            self.flown += 1;
        }
        Step::Flew
    }

    /// Writes a still where the frame is the first at or after one asked
    /// for, and each `clip_every`th frame of the window.
    fn capture(&mut self, sim: &mut Sim, frame: &Frame) {
        let mut names = Vec::new();
        while let Some(&t) = self.stills.first().filter(|&&t| frame.utc >= t) {
            self.stills.remove(0);
            let name = format!("still-{}.png", t as i64);
            // The tiles the still is drawn with, against those the
            // record had at its last second item: where they differ, the
            // picture can (record/README.md, "Limits").
            let (tiles, hash) = sim.terrain_tiles();
            self.stills_tiles.push(serde_json::json!({
                "still": name,
                "tiles": tiles,
                "tiles_hash": format!("{hash:016x}"),
                "recorded_tiles": self.second.map(|s| s.0),
                "recorded_tiles_hash": self.second.map(|s| format!("{:016x}", s.1)),
                "recorded_at": self.second.map(|s| record::iso(s.2)),
                "same_tiles": self.second.is_some_and(|s| s.1 == hash),
            }));
            names.push(name);
        }
        if let Some(every) = self.clip_every
            && self.flown.is_multiple_of(every.max(1))
        {
            names.push(format!("clip/{:05}.png", self.flown / every.max(1)));
        }
        // The video has a steady rate, and the flight had not: each frame
        // stays until the next one's time.
        let first = self.rows.first().map_or(frame.utc, |row| row.recorded.utc);
        let due = ((frame.utc - first) / 1000.0 * f64::from(crate::film::RATE)).round() as u64 + 1;
        let more = self.video.as_ref().map_or(0, |(_, made)| due.saturating_sub(*made));
        if names.is_empty() && more == 0 {
            return;
        }
        sim.renderer().poll(true);
        let Some((width, height, bgra)) = sim.renderer().read_picture() else {
            self.notes.push("no picture to read: stills need --headless".into());
            return;
        };
        if let Some((reel, made)) = self.video.as_mut() {
            for _ in 0..more {
                if let Err(e) = reel.frame(width, bgra.clone()) {
                    self.notes.push(e);
                }
            }
            *made += more;
        }
        for name in names {
            let path = self.out.join(&name);
            if let Err(e) = write_png(&path, width, height, &bgra) {
                self.notes.push(e);
            }
        }
    }

    /// Writes `frames.csv` and `replay.json`; returns the summary line.
    pub fn finish(mut self, sim: &Sim) -> Result<String, String> {
        if let Some((reel, _)) = self.video.take() {
            reel.finish()?;
        }
        let path = self.out.join("frames.csv");
        let mut csv = std::io::BufWriter::new(std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?);
        let _ = writeln!(csv, "utc,recorded_flags,recorded_interval_ms,recorded_cpu_ms,recorded_gpu_ms,replay_interval_ms,replay_cpu_ms,replay_gpu_ms,distance_m,angle_rad,waits,scale");
        let mut last_now = None;
        for r in &self.rows {
            let recorded_interval = last_now.map_or(0.0, |n| r.recorded.now - n);
            last_now = Some(r.recorded.now);
            let _ = writeln!(
                csv,
                "{},{},{:.3},{:.3},{},{:.3},{:.3},{},{:e},{:e},{},{}",
                record::iso(r.recorded.utc),
                r.recorded.flags,
                recorded_interval,
                r.recorded.cpu_ms,
                if r.recorded.gpu_ms.is_finite() { format!("{:.3}", r.recorded.gpu_ms) } else { String::new() },
                r.interval_ms,
                r.cpu_ms,
                r.gpu_ms.map_or(String::new(), |g| format!("{g:.3}")),
                r.distance,
                r.angle,
                r.waited,
                r.scale
            );
        }
        csv.flush().map_err(|e| e.to_string())?;
        let distance = self.rows.iter().map(|r| r.distance).fold(0.0, f64::max);
        let angle = self.rows.iter().map(|r| r.angle).fold(0.0, f64::max);
        let info = sim.renderer().adapter_info().clone();
        let report = serde_json::json!({
            "session": self.header.session,
            "build": self.header.build,
            "release": self.header.release,
            "key": record::iso(self.key.utc),
            "frames": self.rows.len(),
            "most_distance_m": distance,
            "most_angle_rad": angle,
            "gpu": format!("{} {}", info.name, info.driver),
            "recorded_gpu": self.header.gpu,
            "flight": serde_json::from_str::<serde_json::Value>(&sim.flight_json()).unwrap_or_default(),
            "stills": self.stills_tiles,
            "notes": self.notes,
        });
        let path = self.out.join("replay.json");
        std::fs::write(&path, serde_json::to_vec_pretty(&report).unwrap_or_default()).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(format!("replay: {} frames from the key item at {}; the aircraft at most {distance:e} m and {angle:e} rad from the record; {}", self.rows.len(), record::iso(self.key.utc), self.out.display()))
    }
}

/// A level as `--replay-level` gives it: scale, rung, rate and reach,
/// separated by commas, as `0.75,2,60,3`.
fn parse_level(text: &str) -> Result<record::Level, String> {
    let parts: Vec<&str> = text.split(',').map(str::trim).collect();
    let bad = || format!("{text}: not a level as SCALE,RUNG,RATE,REACH (0.75,2,60,3)");
    let [scale, rung, rate, reach] = parts[..] else { return Err(bad()) };
    let rate: f64 = rate.parse().map_err(|_| bad())?;
    Ok(record::Level { scale: scale.parse().map_err(|_| bad())?, rung: rung.parse().map_err(|_| bad())?, rate, reach: reach.parse().map_err(|_| bad())?, display: rate, why: "pinned".into() })
}

fn write_png(path: &Path, width: u32, height: u32, bgra: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let rgba: Vec<u8> = bgra.chunks(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().and_then(|mut w| w.write_image_data(&rgba)).map_err(|e| format!("{}: {e}", path.display()))
}

/// Replays with no window, as fast as the frames are drawn.
pub fn headless(cli: &Cli, root: &Path, path: &Path) -> Result<(), String> {
    let out = cli.out.clone().unwrap_or_else(|| PathBuf::from("replay"));
    let mut replayer = Replayer::load(cli, path, &out)?;
    let size = cli.size.unwrap_or((replayer.header.size[0], replayer.header.size[1]));
    let options = Options { target: render::NativeTarget::Offscreen, present: wgpu::PresentMode::Fifo, size, live: false, site: crate::open_site(root)? };
    let mut sim = Sim::start(options, &replayer.query())?;
    app::native::hold_clock();
    replayer.begin(&mut sim)?;
    while !matches!(replayer.step(&mut sim), Step::Done) {}
    println!("{}", replayer.finish(&sim)?);
    Ok(())
}

/// Flies `--fly-frames` frames with no window at 60 Hz on a held
/// clock, recording into `--record-dir`, and writes a picture at each
/// frame of `--pictures-at`, named by its frame's time as a replay's
/// stills are.
pub fn fly(cli: &Cli, root: &Path, query: &str, frames: u32) -> Result<(), String> {
    let size = cli.size.unwrap_or((1280, 720));
    let options = Options { target: render::NativeTarget::Offscreen, present: wgpu::PresentMode::Fifo, size, live: false, site: crate::open_site(root)? };
    let mut sim = Sim::start(options, query)?;
    let records = cli.record_dir.clone().unwrap_or_else(crate::record::root);
    let out = cli.out.clone().unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    // The scene loaded first, as a pilot's flight starts.
    let began = Instant::now();
    while !sim.completed() {
        if began.elapsed() > Duration::from_secs(cli.timeout) {
            return Err(format!("not loaded after {} s", cli.timeout));
        }
        sim.fly();
        std::thread::sleep(Duration::from_millis(5));
    }
    sim.draw_every_frame();
    app::native::hold_clock();
    let header = crate::window::header(&sim, cli, query, size);
    let mut recorder = crate::record::Recorder::start(&mut sim, &records, header)?;
    let mut taken = Vec::new();
    // At the pace of a flight: the files the picture needs come in the
    // flight's time, as they come to a pilot, and not all at once after
    // frames drawn faster than they can come.
    let paced = Instant::now();
    for n in 0..frames {
        let due = Duration::from_secs_f64(f64::from(n) / 60.0);
        if let Some(wait) = due.checked_sub(paced.elapsed()) {
            std::thread::sleep(wait);
        }
        app::native::skip_clock(1000.0 / 60.0);
        let now = app::native::now();
        sim.fly();
        recorder.after_frame(&mut sim);
        if cli.pictures_at.contains(&n) {
            sim.renderer().poll(true);
            let (width, height, bgra) = sim.renderer().read_picture().ok_or("no picture to read")?;
            taken.push((n, now));
            write_png(&out.join(format!("frame-{n}.png")), width, height, &bgra)?;
        }
    }
    recorder.finish(&mut sim);
    // Each picture's frame's time as the record has it: a replay's still
    // at that time is of the same frame.
    let session = files::sessions(&records).into_iter().max_by(|a, b| a.started().total_cmp(&b.started())).ok_or("no record written")?;
    let mut utc = std::collections::BTreeMap::new();
    for chunk in &session.chunks {
        for item in files::read_chunk_file(&chunk.path)?.items {
            if let Item::Frame(frame) = item {
                utc.insert(frame.now.to_bits(), frame.utc);
            }
        }
    }
    let pictures: serde_json::Map<String, serde_json::Value> = taken.iter().filter_map(|(n, now)| Some((format!("frame-{n}.png"), serde_json::json!(*utc.get(&now.to_bits())? as i64)))).collect();
    std::fs::write(out.join("pictures.json"), serde_json::to_vec_pretty(&serde_json::json!({"session": session.name, "pictures": pictures})).unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok(())
}
