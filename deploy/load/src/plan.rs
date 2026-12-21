//! What each virtual player asks for, and when: the fetches a real
//! page made (`//deploy:fetches_test`'s recording, `fetches.json`),
//! addressed as the public site serves them, plus what the recording
//! cannot see (the page itself, its manifest, the sound's worklet and
//! wasm) and, optionally, telemetry in the page's own format and
//! cadence. Pure: a recording and a few numbers in, requests out.
//!
//! The recording is of `//server:opt` over loopback, where every file
//! arrives at once: a fetch's `responseEnd` there is when the page asked
//! for it, near enough, and is what a virtual player waits for before
//! asking (its "think time"). Its format, written by tests/fetches.rs:
//!
//!     {"settled": <fetches of the first load>,
//!      "entries": [[path, responseEnd s, transferSize, decodedBodySize], ...]}

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A fetch of the recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Fetch {
    /// As the page asked `//server` for it: `/assets/x.ter?v=<label>`.
    pub path: String,
    /// When it came, s after the page opened.
    pub at: f64,
    /// Bytes on the wire, and the file's own size.
    pub wire: u64,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    /// The first load: `entries[..settled]`.
    pub settled: usize,
    pub entries: Vec<Fetch>,
}

pub fn recording(json: &Value) -> Result<Recording, String> {
    let settled = json["settled"].as_u64().ok_or("the recording has no `settled`")? as usize;
    let entries = json["entries"]
        .as_array()
        .ok_or("the recording has no `entries`")?
        .iter()
        .map(|e| {
            Some(Fetch { path: e[0].as_str()?.to_string(), at: e[1].as_f64()?, wire: e[2].as_f64()? as u64, size: e[3].as_f64()? as u64 })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("an entry is not [path, s, wire, size]")?;
    if settled > entries.len() {
        return Err(format!("settled after {settled} of {} fetches", entries.len()));
    }
    Ok(Recording { settled, entries })
}

impl Recording {
    /// When the first load ended, s after the page opened.
    pub fn settled_at(&self) -> f64 {
        self.entries[..self.settled].iter().map(|f| f.at).fold(0.0, f64::max)
    }
}

/// Which of the site's two origins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// `https://ezfs.fly`: the Worker's static assets, and its script
    /// for what it runs first for.
    Site,
    /// `https://data.ezfs.fly`: the bucket behind the cache.
    Data,
}

/// What a request is, for the report: each kind costs differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// `/`: a static asset.
    Page,
    /// What the Worker's script answers: the code asked for by build.
    Code,
    /// Every other file asked for by name: a static asset, free.
    Named,
    /// A file asked for by digest: the data origin, the cache, R2 on a miss.
    Object,
    /// `POST /telemetry`: the Worker, and R2 writes.
    Telemetry,
    /// The hostile cases (`cases`).
    Abuse,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Page, Kind::Code, Kind::Named, Kind::Object, Kind::Telemetry, Kind::Abuse];
}

/// A request's body.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    None,
    /// Sent with its length.
    Bytes(Arc<Vec<u8>>),
    /// Sent in pieces with no length given (chunked; a stream in HTTP/2),
    /// as a client hiding its size would.
    Streamed(Arc<Vec<u8>>),
}

impl Body {
    pub fn len(&self) -> usize {
        match self {
            Body::None => 0,
            Body::Bytes(b) | Body::Streamed(b) => b.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// One request of a player.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub method: &'static str,
    pub origin: Origin,
    /// Path and query.
    pub path: String,
    /// When the player asks, s after it opened the page.
    pub at: f64,
    pub kind: Kind,
    pub body: Body,
    pub headers: Vec<(String, String)>,
    /// Part of the first load: what the player waits for before the
    /// first picture.
    pub first_load: bool,
    /// Bytes on the wire in the recording, 0 where it is not recorded.
    pub expected_wire: u64,
    /// For a hostile case, its name; for telemetry, the session.
    pub label: String,
}

/// Whether the Worker's script runs for a request to the site: the
/// patterns it runs first for (`deploy::publish::RUN_FIRST`), as
/// Cloudflare matches them (a path, `*` at the end for anything below).
pub fn runs_worker(path: &str) -> bool {
    let path = path.split('?').next().unwrap_or(path);
    deploy::publish::RUN_FIRST.iter().any(|pattern| match pattern.strip_suffix('*') {
        Some(prefix) => path.starts_with(prefix),
        None => path == *pattern,
    })
}

/// Where the public site serves what the page asked `//server:opt` for
/// (`app::assets::address`): by digest from the data origin, at
/// `/<label>/<path>`; the -c opt code at `/app/app/` (`release.rs`);
/// anything asked for by build with the build served.
pub fn address(path: &str, build: &str) -> (Origin, String) {
    let (file, query) = path.split_once('?').unwrap_or((path, ""));
    if let Some(label) = query.split('&').find_map(|p| p.strip_prefix("v=")) {
        return (Origin::Data, format!("/{label}{file}"));
    }
    let file = match file.strip_prefix("/app/opt/") {
        Some(rest) => format!("/app/app/{rest}"),
        None => file.to_string(),
    };
    let query: Vec<String> = query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| if p.starts_with("build=") { format!("build={build}") } else { p.to_string() })
        .collect();
    (Origin::Site, if query.is_empty() { file } else { format!("{file}?{}", query.join("&")) })
}

fn kind(origin: Origin, path: &str) -> Kind {
    match origin {
        Origin::Data => Kind::Object,
        Origin::Site if path == "/" => Kind::Page,
        Origin::Site if runs_worker(path) => Kind::Code,
        Origin::Site => Kind::Named,
    }
}

/// The page's headers for a fetch: the data origin is cross-origin, so
/// the browser sends `Origin` (CORS); both take what a browser takes.
pub fn headers(origin: Origin, site: &str) -> Vec<(String, String)> {
    let mut headers = vec![("accept-encoding".to_string(), "gzip, deflate, br, zstd".to_string())];
    if origin == Origin::Data {
        headers.push(("origin".to_string(), site.to_string()));
    }
    headers
}

fn get(origin: Origin, path: String, at: f64, first_load: bool, wire: u64, site: &str) -> Request {
    let kind = kind(origin, &path);
    Request { method: "GET", origin, kind, headers: headers(origin, site), path, at, body: Body::None, first_load, expected_wire: wire, label: String::new() }
}

/// What a player of `build` asks for: the first load, then `minutes` of
/// the recorded flight after it settled (0 for the first load alone).
/// `sound`: the sound's worklet and wasm, which the page fetches when
/// the player first touches it, and the recording does not see.
pub fn player(recording: &Recording, build: &str, site: &str, minutes: f64, sound: bool) -> Vec<Request> {
    let settled = recording.settled_at();
    let mut requests = vec![
        // The page, and the manifest its <link> names, which a browser
        // asks for at once: neither is in the page's resource timings.
        get(Origin::Site, "/".into(), 0.0, true, 0, site),
        get(Origin::Site, format!("/web/manifest.webmanifest?build={build}"), 0.05, true, 0, site),
    ];
    for (n, f) in recording.entries.iter().enumerate() {
        let first_load = n < recording.settled;
        if !first_load && f.at > settled + minutes * 60.0 {
            continue;
        }
        let (origin, path) = address(&f.path, build);
        requests.push(get(origin, path, f.at, first_load, f.wire, site));
    }
    if sound {
        for path in [format!("/web/sound-worklet.js?build={build}"), format!("/sound/sound.wasm?build={build}")] {
            requests.push(get(Origin::Site, path, settled, false, 0, site));
        }
    }
    requests.sort_by(|a, b| a.at.total_cmp(&b.at));
    requests
}

/// Asks for the current object where the recording's is gone: a file
/// whose bytes changed since the recording has a new key, the same path
/// under another label. `keys` are the bucket's (a build's manifest).
/// How many were replaced.
pub fn current(requests: &mut [Request], keys: &[String]) -> usize {
    use std::collections::{BTreeMap, BTreeSet};
    let have: BTreeSet<&str> = keys.iter().map(String::as_str).collect();
    let by_path: BTreeMap<&str, &str> = keys.iter().filter_map(|k| k.split_once('/').map(|(_, p)| (p, k.as_str()))).collect();
    let mut replaced = 0;
    for r in requests.iter_mut().filter(|r| r.origin == Origin::Data) {
        let key = r.path.trim_start_matches('/');
        if have.contains(key) {
            continue;
        }
        if let Some(now) = key.split_once('/').and_then(|(_, p)| by_path.get(p)) {
            r.path = format!("/{now}");
            replaced += 1;
        }
    }
    replaced
}

/// Spreads players over the world: each object a player asks for
/// replaced by another of the same family (`assets/terrain`,
/// `assets/buildings`, ...) from `keys`, the bucket's, player `p` of
/// `players` taking its own stretch of each family so that no two ask
/// for the same object. What a cold region costs: every object a miss.
/// Without randomness: the keys are named by their bytes' digests, so a
/// stretch of the sorted list is as good as a draw from it.
pub fn scatter(requests: &mut [Request], keys: &[String], p: usize, players: usize) {
    use std::collections::BTreeMap;
    let mut families: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for key in keys {
        families.entry(family(key)).or_default().push(key);
    }
    for list in families.values_mut() {
        list.sort_unstable();
    }
    let mut used: BTreeMap<String, usize> = BTreeMap::new();
    for r in requests.iter_mut().filter(|r| r.origin == Origin::Data) {
        let key = r.path.trim_start_matches('/');
        let family = family(key).to_string();
        let Some(list) = families.get(family.as_str()) else { continue };
        let i = used.entry(family).or_insert(0);
        let stretch = (list.len() / players.max(1)).max(1);
        r.path = format!("/{}", list[(p * stretch + *i) % list.len()]);
        *i += 1;
    }
}

/// An object's family: its path's first two directories, without the label.
pub fn family(key: &str) -> &str {
    let path = key.split_once('/').map_or(key, |(_, p)| p);
    let mut slashes = path.match_indices('/');
    match (slashes.next(), slashes.next()) {
        (Some(_), Some((i, _))) => &path[..i],
        _ => path,
    }
}

/// When each of `players` starts, s: evenly over `ramp`.
pub fn starts(players: usize, ramp: f64) -> Vec<f64> {
    (0..players).map(|p| if players > 1 { ramp * p as f64 / players as f64 } else { 0.0 }).collect()
}

/// Telemetry written by a load test is named so: `10adbeef`, then the
/// run and the player. Sessions are 16 hex digits (`telemetry::session_id`),
/// and a page's are a hash: one of a real player begins so once in 2^32.
pub const SESSION_PREFIX: &str = "10adbeef";

pub fn session(run: u16, player: u16) -> String {
    format!("{SESSION_PREFIX}{run:04x}{player:04x}")
}

/// A player's telemetry: the template session's records (a real page's,
/// as `pull-telemetry` wrote it: `<start>-<session>.jsonl`) under its own
/// session name, at the times the page sent them, and after them a
/// second's record every second to `until` s, as a flying page sends.
/// Each body is the record as the page posts it (JSON).
pub fn telemetry(template: &[Value], session: &str, started_ms: f64, until: f64, site: &str) -> Result<Vec<Request>, String> {
    let mut records: Vec<Value> = template.to_vec();
    records.sort_by_key(|r| r["n"].as_u64().unwrap_or(0));
    let second = records.iter().rev().find(|r| r["kind"] == "second").cloned().ok_or("the template has no second's record")?;
    let mut n = records.iter().filter_map(|r| r["n"].as_u64()).max().map_or(0, |n| n + 1);
    let mut time = records.iter().filter_map(|r| r["time"].as_f64()).fold(0.0, f64::max);
    while (time + 1000.0) / 1000.0 <= until {
        time += 1000.0;
        let mut r = second.clone();
        r["n"] = n.into();
        r["time"] = time.into();
        records.push(r);
        n += 1;
    }
    let mut out = vec![];
    for mut r in records {
        let at = r["time"].as_f64().ok_or("a record has no time")? / 1000.0;
        if at > until {
            continue;
        }
        r["session"] = session.into();
        r["started"] = started_ms.into();
        let body = serde_json::to_vec(&r).expect("plain data");
        out.push(Request {
            method: "POST",
            origin: Origin::Site,
            path: "/telemetry".into(),
            at,
            kind: Kind::Telemetry,
            body: Body::Bytes(Arc::new(body)),
            headers: vec![("content-type".into(), "text/plain;charset=UTF-8".into()), ("origin".into(), site.into())],
            first_load: false,
            expected_wire: 0,
            label: session.into(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rec() -> Recording {
        recording(&json!({"settled": 3, "entries": [
            ["/app/opt/app.js?build=old", 0.2, 100, 300],
            ["/assets/aircraft/aircraft.json", 0.7, 10, 20],
            ["/assets/terrain/1/2.ter?v=00112233aabbccdd", 1.5, 1000, 1000],
            ["/assets/terrain/1/3.ter?v=0011223344556677", 30.0, 2000, 2000],
            ["/assets/buildings/9/9.bld?v=ffffffffffffffff", 200.0, 3000, 3000],
        ]}))
        .unwrap()
    }

    #[test]
    fn the_page_is_addressed_as_the_public_site_serves_it() {
        assert_eq!(address("/assets/terrain/1/2.ter?v=00112233aabbccdd", "b"), (Origin::Data, "/00112233aabbccdd/assets/terrain/1/2.ter".into()));
        assert_eq!(address("/app/opt/app_bg.wasm?build=old", "new"), (Origin::Site, "/app/app/app_bg.wasm?build=new".into()));
        assert_eq!(address("/web/sound.js?build=old", "new"), (Origin::Site, "/web/sound.js?build=new".into()));
        assert_eq!(address("/assets/aircraft/aircraft.json", "new"), (Origin::Site, "/assets/aircraft/aircraft.json".into()));
    }

    #[test]
    fn the_worker_runs_for_what_it_runs_first_for_only() {
        assert!(runs_worker("/telemetry"));
        assert!(runs_worker("/app/app/app.js?build=x"));
        assert!(runs_worker("/web/manifest.webmanifest?build=x"));
        assert!(runs_worker("/sound/sound.wasm"));
        assert!(!runs_worker("/"));
        assert!(!runs_worker("/assets/landmarks/landmarks.json"));
        assert!(!runs_worker("/telemetry/x"));
    }

    #[test]
    fn a_player_loads_then_flies_for_as_long_as_asked() {
        let r = rec();
        let first = player(&r, "b", "https://s", 0.0, true);
        // The page, the manifest, three recorded, the sound's two.
        assert_eq!(first.len(), 7);
        assert_eq!(first.iter().filter(|q| q.first_load).count(), 5);
        assert_eq!(first[0].path, "/");
        assert_eq!(first.iter().filter(|q| q.kind == Kind::Code).count(), 4, "{first:#?}");
        let one = player(&r, "b", "https://s", 1.0, false);
        assert_eq!(one.len(), 6, "30 s after settling, not 200");
        let all = player(&r, "b", "https://s", 10.0, false);
        assert_eq!(all.len(), 7);
        assert!(all.windows(2).all(|w| w[0].at <= w[1].at));
        let object = all.iter().find(|q| q.origin == Origin::Data).unwrap();
        assert!(object.headers.contains(&("origin".into(), "https://s".into())), "CORS: the page's origin");
    }

    #[test]
    fn scattered_players_ask_for_objects_of_the_same_family_and_not_each_others() {
        let keys: Vec<String> = (0..10).map(|i| format!("{i:016x}/assets/terrain/{i}/0.ter")).chain(["aaaaaaaaaaaaaaaa/assets/buildings/1/1.bld".into()]).collect();
        let r = rec();
        let mut a = player(&r, "b", "s", 10.0, false);
        let mut b = a.clone();
        scatter(&mut a, &keys, 0, 2);
        scatter(&mut b, &keys, 1, 2);
        let objects = |q: &[Request]| q.iter().filter(|r| r.origin == Origin::Data).map(|r| r.path.clone()).collect::<Vec<_>>();
        let (oa, ob) = (objects(&a), objects(&b));
        assert_eq!(oa.len(), 3);
        assert!(oa[0].ends_with(".ter") && oa[2].ends_with(".bld"), "{oa:?}");
        assert!(oa[..2].iter().all(|k| !ob.contains(k)), "{oa:?} {ob:?}");
        assert_eq!(family("0011223344556677/assets/terrain/1/2.ter"), "assets/terrain");
    }

    #[test]
    fn an_object_gone_since_the_recording_is_asked_for_as_it_is_now() {
        let mut r = player(&rec(), "b", "s", 10.0, false);
        let keys = vec!["00112233aabbccdd/assets/terrain/1/2.ter".to_string(), "9999999999999999/assets/terrain/1/3.ter".to_string()];
        assert_eq!(current(&mut r, &keys), 1);
        let objects: Vec<&str> = r.iter().filter(|q| q.origin == Origin::Data).map(|q| q.path.as_str()).collect();
        assert_eq!(objects, ["/00112233aabbccdd/assets/terrain/1/2.ter", "/9999999999999999/assets/terrain/1/3.ter", "/ffffffffffffffff/assets/buildings/9/9.bld"]);
    }

    #[test]
    fn players_start_evenly_over_the_ramp() {
        assert_eq!(starts(4, 8.0), vec![0.0, 2.0, 4.0, 6.0]);
        assert_eq!(starts(1, 8.0), vec![0.0]);
    }

    #[test]
    fn telemetry_is_the_templates_then_a_second_a_second_under_our_name() {
        let template = vec![
            json!({"format": 1, "session": "aaaaaaaaaaaaaaaa", "started": 5.0, "n": 0, "time": 0.0, "kind": "boot"}),
            json!({"format": 1, "session": "aaaaaaaaaaaaaaaa", "started": 5.0, "n": 1, "time": 1500.0, "kind": "second", "x": 1}),
        ];
        let s = session(1, 2);
        assert_eq!(s, "10adbeef00010002");
        assert!(s.len() == 16 && s.chars().all(|c| c.is_ascii_hexdigit()));
        let t = telemetry(&template, &s, 7.0, 4.0, "https://s").unwrap();
        assert_eq!(t.len(), 4, "boot, the second at 1.5 s, and at 2.5 and 3.5");
        let last: Value = match &t[3].body {
            Body::Bytes(b) => serde_json::from_slice(b).unwrap(),
            _ => panic!(),
        };
        assert_eq!((last["n"].as_u64(), last["session"].as_str(), last["started"].as_f64(), last["x"].as_u64()), (Some(3), Some(s.as_str()), Some(7.0), Some(1)));
        assert_eq!(t[3].at, 3.5);
    }
}
