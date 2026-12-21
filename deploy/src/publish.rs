//! Publishing a release: the data bucket given what it lacks, the
//! Worker deployed, the live site checked against the release, the
//! deployment recorded; a roll back to the deployment before; and the
//! telemetry pulled down. Every remote call is through a `Bucket` or a
//! `Host`, which `--dry-run` makes directories (store.rs, host.rs).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::host::{DirHost, Host, Version};
use crate::release::{Entry, Release, Source, sha256_hex};
use crate::store::{Bucket, DirBucket, Meta, Put};

/// What the Worker runs first for, before the static assets: telemetry,
/// and what the page asks for by its build (worker/worker.js).
pub const RUN_FIRST: [&str; 4] = ["/telemetry", "/app/*", "/web/*", "/sound/*"];
/// Where the bucket keeps each deployed build's list of objects.
pub const MANIFESTS: &str = "_manifests/";
/// Where the bucket keeps the record of each deployment, so that every
/// machine that publishes, verifies or rolls back reads the same ones.
pub const DEPLOYMENTS: &str = "_deployments/";
/// An object is the same bytes for good: it is named by them.
pub const IMMUTABLE: &str = "public, max-age=31536000, immutable";

/// An object larger than this is put and checked alone, bytes.
pub const LARGE: u64 = 8 << 20;

/// Telemetry: the bucket's rate limits by the client's address.
pub const RECORDS_A_MINUTE: u32 = 300;
pub const SESSIONS_A_MINUTE: u32 = 6;

/// How a release goes up: the Worker's bindings and the assets' settings.
pub fn version<'a>(release: &'a Release, apex: &'a Path, script: &'a str, telemetry_bucket: &str) -> Version<'a> {
    let bindings = json!([
        {"type": "assets", "name": "ASSETS"},
        {"type": "plain_text", "name": "BUILD", "text": release.build},
        {"type": "plain_text", "name": "HEADERS", "text": serde_json::to_string(&release.headers).expect("plain data")},
        {"type": "r2_bucket", "name": "TELEMETRY", "bucket_name": telemetry_bucket},
        {"type": "ratelimit", "name": "RECORDS", "namespace_id": "1001", "simple": {"limit": RECORDS_A_MINUTE, "period": 60}},
        {"type": "ratelimit", "name": "SESSIONS", "namespace_id": "1002", "simple": {"limit": SESSIONS_A_MINUTE, "period": 60}},
    ]);
    let assets_config = json!({
        "html_handling": "auto-trailing-slash",
        "not_found_handling": "none",
        "run_worker_first": RUN_FIRST,
        "_headers": release.headers_file,
    });
    Version { release, apex, script, bindings, assets_config }
}

/// The bytes of a file of the release, from the runfiles (`site`) or
/// the release's `apex/`.
pub fn bytes(entry: &Entry, site: &Path, apex: &Path) -> Result<Vec<u8>, String> {
    let read = |path: PathBuf| fs::read(&path).map_err(|e| format!("{}: {e}", path.display()));
    match &entry.source {
        Source::Apex(path) => read(apex.join(path)),
        Source::File(path) => read(site.join(path)),
        Source::Tar(tar, offset, length) => {
            site::read_at(&(std::sync::Arc::new(site.join(tar)), *offset, *length as usize)).map_err(|e| format!("{tar} at {offset}: {e}"))
        }
    }
}

/// One deployment, as recorded in the bucket (`DEPLOYMENTS`) and named
/// by the tag `web-deployed`.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Deployment {
    pub build: String,
    /// The commit it was built from, and whether the tree had changes.
    pub commit: String,
    pub dirty: bool,
    /// When, seconds since 1970.
    pub time: u64,
    /// The Worker's version.
    pub version: String,
    /// The version live before this one.
    pub previous: Option<String>,
    /// For a roll back, the deployment it went back to.
    pub rolled_back_to: Option<String>,
    /// The bucket's list of this build's objects.
    pub manifest: String,
    pub assets: Vec<(String, String)>,
    pub objects: usize,
    /// The parts of the check the site was not reached for: none for a
    /// deployment that is verified.
    #[serde(default)]
    pub unverified: Vec<String>,
    /// What its check looked at: the files no deployment before was
    /// verified serving (`Fresh`). None: every file, as records from
    /// before this field have it.
    #[serde(default)]
    pub fresh: Option<Fresh>,
    /// Its check looked at a sample of the objects (`--check-objects`),
    /// so it does not vouch for those it did not look at.
    #[serde(default)]
    pub sampled: bool,
}

/// The files of a release that a check looks at: those that no verified
/// deployment has been checked serving. An object is named by its bytes
/// and does not change in the bucket. One that a verified deployment's
/// kept list names was checked on the live site then, and is still
/// there: a manifest is written once its objects are all put, and an
/// object goes only once no kept list names it (`collect`). An asset the
/// version before served with the same bytes, Cloudflare serves from
/// the same upload. Anything put again is looked at again.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Fresh {
    /// Asset paths and object keys.
    pub assets: Vec<String>,
    pub objects: Vec<String>,
}

impl Fresh {
    /// The release with only these files.
    pub fn of(&self, release: &Release) -> Release {
        let only = |entries: &[Entry], paths: &[String]| {
            let paths: BTreeSet<&str> = paths.iter().map(String::as_str).collect();
            entries.iter().filter(|e| paths.contains(e.path.as_str())).cloned().collect()
        };
        Release { assets: only(&release.assets, &self.assets), objects: only(&release.objects, &self.objects), ..release.clone() }
    }
}

/// The files of `release` that a check after this publish looks at:
/// those not served by a verified deployment, as `Fresh` says, and
/// those this publish `put`. `kept` are the bucket's kept lists, and
/// `previous` the Worker version live before.
fn fresh(state: &Path, bucket: &dyn Bucket, kept: &[String], put: &BTreeSet<&str>, previous: Option<&str>, release: &Release) -> Result<Fresh, String> {
    let recorded = deployments(bucket)?;
    let vouches = |d: &Deployment| d.unverified.is_empty() && !d.sampled;
    let lists: Vec<String> = kept.iter().filter(|m| recorded.iter().any(|(_, d)| &d.manifest == *m && vouches(d))).cloned().collect();
    let checked: BTreeSet<String> = named_by(bucket, state, &lists)?.into_iter().flatten().collect();
    let served: BTreeSet<(&str, &str)> = recorded
        .iter()
        .rev()
        .find(|(_, d)| previous == Some(d.version.as_str()) && vouches(d))
        .map(|(_, d)| d.assets.iter().map(|(path, sha)| (path.as_str(), sha.as_str())).collect())
        .unwrap_or_default();
    Ok(Fresh {
        assets: release.assets.iter().filter(|a| !served.contains(&(a.path.as_str(), a.sha256.as_str()))).map(|a| a.path.clone()).collect(),
        objects: release.objects.iter().filter(|o| put.contains(o.path.as_str()) || !checked.contains(&o.path)).map(|o| o.path.clone()).collect(),
    })
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).expect("after 1970").as_secs()
}

/// What `publish` does besides the remote calls: where it records, and
/// what it is told.
pub struct Publishing<'a> {
    pub release: &'a Release,
    pub site: &'a Path,
    pub apex: &'a Path,
    pub script: &'a str,
    pub telemetry_bucket: &'a str,
    pub commit: String,
    pub dirty: bool,
    /// Builds whose objects are kept, this one among them.
    pub keep: usize,
    /// Every object's bytes checked, or this many of them.
    pub check_objects: Option<usize>,
    /// Every file checked, not only those no verified deployment served
    /// (`Fresh`).
    pub check_all: bool,
    /// What the bucket has is taken from a listing of it, not from the
    /// kept builds' lists: for a bucket that has lost objects they name
    /// (`sweep` says so).
    pub list: bool,
    pub settle: Settle,
    /// Where this machine keeps copies of the manifests it read.
    pub state: &'a Path,
}

/// How long a deployment is given to be what every edge serves.
#[derive(Clone, Copy)]
pub struct Settle {
    /// The longest the site is waited for to say the build and serve its
    /// assets, and the longest what differs after that is looked at again.
    pub wait: Duration,
    /// Between two looks at whether it says the build.
    pub poll: Duration,
    /// Between two checks of a site that differs.
    pub again: Duration,
}

impl Default for Settle {
    fn default() -> Settle {
        Settle { wait: Duration::from_secs(60), poll: Duration::from_secs(2), again: Duration::from_secs(15) }
    }
}

/// The header that names the build a site serves, and the one releases
/// made before the project was renamed ezfs (2026-12-05) send: a
/// rollback to one of those must still find its build.
pub const BUILD_HEADERS: [&str; 2] = ["X-Ezfs-Build", "X-Flightsim-Build"];

/// Checks what is served: a file's bytes for each path, or none.
pub trait Served: Sync {
    fn describe(&self) -> String;
    /// The build the site says it serves (`X-Ezfs-Build` of `/`, or a
    /// release's from before the rename: `BUILD_HEADERS`).
    fn build(&self) -> Result<Option<String>, String>;
    fn assets(&self, paths: &[String]) -> Result<Vec<Option<Vec<u8>>>, String>;
    fn objects(&self, keys: &[String]) -> Result<Vec<Option<Vec<u8>>>, String>;
    /// What else a live site is checked for: its Worker's answers.
    fn smoke(&self, _release: &Release) -> Result<Vec<String>, String> {
        Ok(vec![])
    }
}

/// What the stand-in serves: the live version's assets and the bucket's
/// objects.
pub struct StandIn<'a> {
    pub host: &'a DirHost,
    pub bucket: &'a DirBucket,
}

impl Served for StandIn<'_> {
    fn describe(&self) -> String {
        format!("the stand-in {}", self.host.root.parent().unwrap_or(Path::new("")).display())
    }

    fn build(&self) -> Result<Option<String>, String> {
        let headers = fs::read_to_string(DirHost::live_assets(&self.host.root)?.join("_headers")).map_err(|e| e.to_string())?;
        Ok(headers.lines().find_map(|l| BUILD_HEADERS.iter().find_map(|h| l.trim().strip_prefix(h)?.strip_prefix(": "))).map(str::to_string))
    }

    fn assets(&self, paths: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        let dir = DirHost::live_assets(&self.host.root)?;
        Ok(paths.iter().map(|p| fs::read(dir.join(p)).ok()).collect())
    }

    fn objects(&self, keys: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        self.bucket.get(keys)
    }
}

/// The release's assets that are not what is served.
fn assets_wrong(served: &dyn Served, release: &Release) -> Result<Vec<String>, String> {
    let mut wrong = vec![];
    for chunk in release.assets.chunks(200) {
        let got = served.assets(&chunk.iter().map(|e| e.path.clone()).collect::<Vec<_>>())?;
        for (entry, got) in chunk.iter().zip(got) {
            match got {
                None => wrong.push(format!("asset {}: missing", entry.path)),
                Some(bytes) if sha256_hex(&bytes) != entry.sha256 => wrong.push(format!("asset {}: other bytes", entry.path)),
                Some(_) => {}
            }
        }
    }
    Ok(wrong)
}

/// What a look at the site found.
#[derive(Default, Debug, PartialEq)]
pub struct Looked {
    /// What the site serves that is not the release.
    pub wrong: Vec<String>,
    /// What the site was not reached for. A request that fails says
    /// nothing of the release: not that it is served, not that it is not.
    pub unreached: Vec<String>,
}

/// One part of a check, asked of the site in one call.
enum Part<'a> {
    Build,
    Assets(&'a [Entry]),
    Objects(Vec<&'a Entry>),
    Smoke,
}

impl Part<'_> {
    fn what(&self) -> String {
        match self {
            Part::Build => "the build / says".into(),
            Part::Assets(entries) => format!("{} assets from {}", entries.len(), entries[0].path),
            Part::Objects(entries) => format!("{} objects from {}", entries.len(), entries[0].path),
            Part::Smoke => "the Worker's answers".into(),
        }
    }
}

/// The parts of a check of `release`: the build, every asset, every
/// object or `check_objects` of them chosen across the list, and the
/// Worker's answers.
fn parts(release: &Release, check_objects: Option<usize>) -> Vec<Part<'_>> {
    // A sample of the site's objects, or all; and every one of the Deck's
    // download, whose parts a Deck checks whole (`deck` in release.rs).
    let step = check_objects.map_or(1, |n| (release.objects.len() / n.max(1)).max(1));
    let deck = |o: &Entry| o.path.split_once('/').is_some_and(|(_, rest)| rest.starts_with(crate::release::DECK));
    let objects: Vec<&Entry> = release.objects.iter().enumerate().filter(|(n, o)| n % step == 0 || deck(o)).map(|(_, o)| o).collect();
    let (large, small): (Vec<&Entry>, Vec<&Entry>) = objects.iter().partition(|o| o.size > LARGE);
    let mut parts = vec![Part::Build];
    parts.extend(release.assets.chunks(200).map(Part::Assets));
    parts.extend(small.chunks(200).chain(large.chunks(2)).map(|chunk| Part::Objects(chunk.to_vec())));
    parts.push(Part::Smoke);
    parts
}

/// Each of `parts` as the site serves it now: its differences from the
/// release, or why the site was not reached for it.
fn look(served: &dyn Served, release: &Release, parts: &[&Part]) -> Vec<Result<Vec<String>, String>> {
    fn differ<'a>(what: &str, entries: impl Iterator<Item = &'a Entry>, got: Vec<Option<Vec<u8>>>) -> Vec<String> {
        let mut wrong = vec![];
        for (entry, got) in entries.zip(got) {
            match got {
                None => wrong.push(format!("{what} {}: missing", entry.path)),
                Some(bytes) if sha256_hex(&bytes) != entry.sha256 => wrong.push(format!("{what} {}: other bytes", entry.path)),
                Some(_) => {}
            }
        }
        wrong
    }
    let paths = |entries: &mut dyn Iterator<Item = &Entry>| entries.map(|e| e.path.clone()).collect::<Vec<_>>();
    let things = parts.iter().map(|p| if let Part::Objects(entries) = p { entries.len() } else { 0 }).sum();
    let progress = Progress::new("checked on the live site", things, 0);
    laps::parallel::map(parts, |_, part| match part {
        Part::Build => Ok(match served.build()? {
            Some(build) if build == release.build => vec![],
            other => vec![format!("/ says build {other:?}, the release is {}", release.build)],
        }),
        Part::Assets(entries) => Ok(differ("asset", entries.iter(), served.assets(&paths(&mut entries.iter()))?)),
        Part::Objects(entries) => {
            let got = served.objects(&paths(&mut entries.iter().copied()));
            progress.add(entries.len(), 0);
            Ok(differ("object", entries.iter().copied(), got?))
        }
        Part::Smoke => served.smoke(release),
    })
}

/// Looks at `parts`, and again at those that differ or were not
/// reached, until none is left or `settle.wait` after the first look.
/// The edges take a version one after another: `/` can say the build
/// before, an asset can be the version before's, and an object just put
/// can be absent, for some seconds. A request can fail between here
/// and the site. Neither is the release's fault until it lasts.
fn settled(served: &dyn Served, release: &Release, checked: &Release, check_objects: Option<usize>, settle: Settle) -> Looked {
    let parts = parts(checked, check_objects);
    let mut left: Vec<&Part> = parts.iter().collect();
    let mut first = None;
    loop {
        let found = look(served, release, &left);
        let since = first.get_or_insert_with(Instant::now).elapsed();
        let mut looked = Looked::default();
        let mut again = vec![];
        for (part, found) in left.iter().zip(found) {
            match found {
                Ok(wrong) if wrong.is_empty() => continue,
                Ok(wrong) => looked.wrong.extend(wrong),
                Err(e) => looked.unreached.push(format!("{}: {e}", part.what())),
            }
            again.push(*part);
        }
        left = again;
        if left.is_empty() || since >= settle.wait {
            return looked;
        }
        let said = looked.wrong.first().or(looked.unreached.first()).expect("a part is left");
        println!("{} differs in {} places and was not reached for {} parts, {said}: looking again", served.describe(), looked.wrong.len(), looked.unreached.len());
        std::thread::sleep(settle.again);
    }
}

/// Compares what is served with the release, once: every asset, and
/// every object or `check_objects` of them chosen across the list.
pub fn check(served: &dyn Served, release: &Release, check_objects: Option<usize>) -> Looked {
    settled(served, release, release, check_objects, Settle { wait: Duration::ZERO, ..Settle::default() })
}

/// How far a long step is, said every few seconds: how many of its
/// things are done, their bytes, the rate and what is left at it.
pub struct Progress {
    what: &'static str,
    things: u64,
    bytes: u64,
    done: AtomicU64,
    done_bytes: AtomicU64,
    began: Instant,
    said: Mutex<Instant>,
}

/// How often a step says how far it is.
const SAY_EVERY: Duration = Duration::from_secs(5);

impl Progress {
    pub fn new(what: &'static str, things: usize, bytes: u64) -> Progress {
        let now = Instant::now();
        Progress { what, things: things as u64, bytes, done: AtomicU64::new(0), done_bytes: AtomicU64::new(0), began: now, said: Mutex::new(now) }
    }

    /// `things` more are done, of `bytes` bytes.
    pub fn add(&self, things: usize, bytes: u64) {
        let done = self.done.fetch_add(things as u64, Ordering::Relaxed) + things as u64;
        let done_bytes = self.done_bytes.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let mut said = self.said.lock().expect("no panic holds it");
        if said.elapsed() < SAY_EVERY && done < self.things {
            return;
        }
        *said = Instant::now();
        println!("{}", line(self.what, done, self.things, done_bytes, self.bytes, self.began.elapsed().as_secs_f64()));
    }
}

/// A line of progress: `done` of `things` after `seconds`.
fn line(what: &str, done: u64, things: u64, done_bytes: u64, bytes: u64, seconds: f64) -> String {
    let rate = done as f64 / seconds.max(1e-3);
    let left = (things.saturating_sub(done)) as f64 / rate.max(1e-9);
    let size = if bytes > 0 { format!(", {:.1} of {:.1} MB", done_bytes as f64 / 1e6, bytes as f64 / 1e6) } else { String::new() };
    let left = if done >= things {
        format!("in {:.0} s", seconds)
    } else if left >= 90.0 {
        format!("about {:.0} min left", left / 60.0)
    } else {
        format!("about {:.0} s left", left)
    };
    format!("{what}: {done} of {things}{size}, {rate:.0} a second, {left}")
}

/// The key of a new record: by its time, then by the number of records
/// before it, so that the keys sort oldest first also within a second.
fn new_key(bucket: &dyn Bucket, deployment: &Deployment) -> Result<String, String> {
    let n = bucket.list(DEPLOYMENTS)?.len();
    Ok(format!("{DEPLOYMENTS}{:012}-{n:06}-{}.json", deployment.time, deployment.build))
}

/// Records a new deployment and returns its key.
fn record_new(bucket: &dyn Bucket, deployment: &Deployment) -> Result<String, String> {
    let key = new_key(bucket, deployment)?;
    record(bucket, &key, deployment)?;
    Ok(key)
}

/// The deployments recorded, oldest first, with their keys.
pub fn deployments(bucket: &dyn Bucket) -> Result<Vec<(String, Deployment)>, String> {
    let mut keys = bucket.list(DEPLOYMENTS)?;
    keys.sort();
    let bytes = bucket.get(&keys)?;
    keys.into_iter()
        .zip(bytes)
        .filter_map(|(key, bytes)| Some((key, bytes?)))
        .map(|(key, bytes)| serde_json::from_slice(&bytes).map(|d| (key.clone(), d)).map_err(|e| format!("{key}: {e}")))
        .collect()
}

fn record(bucket: &dyn Bucket, key: &str, deployment: &Deployment) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(deployment).expect("plain data");
    bucket.put(&[Put { key: key.to_string(), bytes, meta: Meta { content_type: "application/json".into(), cache_control: "no-store".into() } }])
}

/// Moves the records this machine kept in `<state>/deployments/`, before
/// they were kept in the bucket, to the bucket. Returns how many.
pub fn import_records(state: &Path, bucket: &dyn Bucket) -> Result<usize, String> {
    let dir = state.join("deployments");
    let Ok(entries) = fs::read_dir(&dir) else { return Ok(0) };
    // Oldest first: the files are named `<n>-<time>-<build>.json`.
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    let recorded: Vec<(String, Deployment)> = deployments(bucket)?;
    let mut moved = 0;
    for path in paths {
        let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let deployment: Deployment = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        if !recorded.iter().any(|(_, d)| d.time == deployment.time && d.build == deployment.build && d.version == deployment.version) {
            record_new(bucket, &deployment)?;
            moved += 1;
        }
        fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    let _ = fs::remove_dir(&dir);
    Ok(moved)
}

/// Checks the live site against the release of the deployment recorded
/// last, and records it as verified if the site serves it whole: the
/// files its publish was to check (`Deployment::fresh`), or every one
/// with `all`.
pub fn verify(bucket: &dyn Bucket, served: &dyn Served, release: &Release, check_objects: Option<usize>, all: bool, settle: Settle) -> Result<Deployment, String> {
    let (key, deployment) = deployments(bucket)?.pop().ok_or("no deployment is recorded")?;
    if deployment.build != release.build {
        return Err(format!("the deployment recorded last is of build {}, the release is {}", deployment.build, release.build));
    }
    let fresh = if all { None } else { deployment.fresh.as_ref().map(|f| f.of(release)) };
    let looked = settled(served, release, fresh.as_ref().unwrap_or(release), check_objects, settle);
    if !looked.wrong.is_empty() {
        return Err(format!("{} does not serve the release (`rollback` puts back the version before):\n  {}", served.describe(), looked.wrong.iter().take(20).cloned().collect::<Vec<_>>().join("\n  ")));
    }
    let deployment = Deployment { unverified: looked.unreached, sampled: check_objects.is_some(), fresh: if all { None } else { deployment.fresh }, ..deployment };
    record(bucket, &key, &deployment)?;
    Ok(deployment)
}

/// Uploads what the bucket lacks, deploys the Worker, checks the site,
/// rolls back if it is not the release, removes the objects no kept
/// build names, and records the deployment.
pub fn publish(p: &Publishing, bucket: &dyn Bucket, host: &dyn Host, served: &dyn Served) -> Result<Deployment, String> {
    let release = p.release;
    // 1. The objects the bucket lacks.
    // What it has is what the kept builds' lists name (`kept`): the
    // bucket is not listed, which takes minutes one page after
    // another. An object
    // put by a publish that ended before its list was written is not
    // named and is put again, the same bytes at the same key.
    // Each step says how long it took.
    let step = Instant::now();
    let mut before = kept(bucket, p.state, p.keep)?;
    let present: BTreeSet<String> = if p.list {
        println!("listing {}", bucket.describe());
        bucket.list_all()?.into_iter().map(|o| o.key).collect()
    } else {
        std::mem::take(&mut before.named)
    };
    println!("{} has {} objects, by {}, in {:.0} s", bucket.describe(), present.len(), if p.list { "its listing".to_string() } else { format!("the lists of its {} kept builds", before.builds.len()) }, step.elapsed().as_secs_f64());
    let missing: Vec<&Entry> = release.objects.iter().filter(|o| !present.contains(&o.path)).collect();
    let bytes_missing: u64 = missing.iter().map(|o| o.size).sum();
    println!("{} of {} objects to put into {} ({:.1} MB)", missing.len(), release.objects.len(), bucket.describe(), bytes_missing as f64 / 1e6);
    // The Deck's chunks, up to 64 MiB each, are put one to a call: a
    // batch is held in memory whole.
    let (large, small): (Vec<&Entry>, Vec<&Entry>) = missing.iter().partition(|o| o.size > LARGE);
    let batches: Vec<&[&Entry]> = small.chunks(64).chain(large.chunks(1)).collect();
    let progress = Progress::new("put", missing.len(), bytes_missing);
    let results = laps::parallel::map(&batches, |_, batch| -> Result<(), String> {
        let puts = batch
            .iter()
            .map(|o| {
                Ok(Put {
                    key: o.path.clone(),
                    bytes: bytes(o, p.site, p.apex)?,
                    meta: Meta { content_type: o.content_type.clone(), cache_control: IMMUTABLE.into() },
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        bucket.put(&puts)?;
        progress.add(batch.len(), batch.iter().map(|o| o.size).sum());
        Ok(())
    });
    results.into_iter().collect::<Result<Vec<()>, String>>()?;
    // This build's list of objects, which keeps them while it is kept.
    let time = now();
    let manifest = manifest_key(time, &release.build);
    let keys: Vec<&str> = release.objects.iter().map(|o| o.path.as_str()).collect();
    let list = pack(&serde_json::to_vec(&json!({"build": release.build, "time": time, "keys": keys})).expect("plain data"));
    keep_copy(p.state, &manifest, &list);
    bucket.put(&[Put { key: manifest.clone(), bytes: list, meta: Meta { content_type: "application/gzip".into(), cache_control: "no-store".into() } }])?;

    // 2. The Worker: live at once.
    println!("deploying {}", host.describe());
    let step = Instant::now();
    let previous = host.live()?;
    let version = host.deploy(&version(release, p.apex, p.script, p.telemetry_bucket))?;
    println!("{} is live: version {version}, after {:.0} s", host.describe(), step.elapsed().as_secs_f64());

    // What the check looks at: what no verified deployment served.
    let put: BTreeSet<&str> = missing.iter().map(|o| o.path.as_str()).collect();
    let fresh = if p.check_all { None } else { Some(fresh(p.state, bucket, &before.manifests, &put, previous.as_deref(), release)?) };
    let scoped = fresh.as_ref().map(|f| f.of(release));
    let checked = scoped.as_ref().unwrap_or(release);

    // 3. What is served is the release, or the version before goes back.
    // A new version takes a moment to be what every edge serves, and
    // the Worker says its build before the assets are the new ones
    // (`/` can say the build while `app_bg.wasm` is still the old
    // one): the site is checked once it says this build and
    // serves its assets, or as it is after a minute of not.
    let began = Instant::now();
    let arrived = || served.build().ok().flatten().as_deref() == Some(release.build.as_str()) && assets_wrong(served, checked).is_ok_and(|wrong| wrong.is_empty());
    while !arrived() && began.elapsed() < p.settle.wait {
        std::thread::sleep(p.settle.poll);
    }
    println!("checking {} ({:.0} s after the deployment)", served.describe(), began.elapsed().as_secs_f64());
    let looked = settled(served, release, checked, p.check_objects, p.settle);
    // What still differs is wrong, and the version before goes back.
    if !looked.wrong.is_empty() {
        let back = match &previous {
            Some(previous) => {
                host.roll_back(previous)?;
                format!("rolled back to version {previous}")
            }
            None => "and there is no version before it to roll back to".into(),
        };
        return Err(format!("{} does not serve the release, {back}:\n  {}", served.describe(), looked.wrong.iter().take(20).cloned().collect::<Vec<_>>().join("\n  ")));
    }
    // What was not reached is not known to be wrong: the version stays
    // live, and the deployment is recorded as not verified (`verify`).
    if looked.unreached.is_empty() {
        let objects = p.check_objects.unwrap_or(checked.objects.len()).min(checked.objects.len());
        let which = if fresh.is_some() { ", the files no verified deployment served" } else { ", the Deck's download's among them" };
        println!("{} serves the release: {} of {} assets and {objects} of {} objects checked{which}", served.describe(), checked.assets.len(), release.assets.len(), release.objects.len());
    } else {
        println!("{} was not reached for {} parts of the check, and differs in none it was reached for", served.describe(), looked.unreached.len());
    }

    // 4. Objects no kept build names go.
    let step = Instant::now();
    let gone = collect(bucket, p.state, p.keep)?;
    println!("looked for objects no kept build names in {:.0} s: {gone} removed", step.elapsed().as_secs_f64());

    let deployment = Deployment {
        build: release.build.clone(),
        commit: p.commit.clone(),
        dirty: p.dirty,
        time,
        version,
        previous,
        rolled_back_to: None,
        manifest,
        assets: release.assets.iter().map(|a| (a.path.clone(), a.sha256.clone())).collect(),
        objects: release.objects.len(),
        unverified: looked.unreached,
        fresh,
        sampled: p.check_objects.is_some(),
    };
    let key = record_new(bucket, &deployment)?;
    println!("recorded at {key} in {}", bucket.describe());
    let retries = bucket.retries().len();
    if retries > 0 {
        println!("{retries} puts were sent again after a 5xx or no answer, and then succeeded");
    }
    Ok(deployment)
}

/// The key of a build's list of objects, its manifest, written at
/// `time`: the JSON `{"build", "time", "keys"}`, gzipped, which is a
/// quarter of its size. A plain one, `.json`, is read as it is.
pub fn manifest_key(time: u64, build: &str) -> String {
    format!("{MANIFESTS}{time:012}-{build}.json.gz")
}

/// The build a manifest's key says it is of.
fn manifest_build(key: &str) -> &str {
    let name = key.strip_prefix(MANIFESTS).unwrap_or(key);
    let build = name.split_once('-').map_or(name, |(_, build)| build);
    let build = build.strip_suffix(".gz").unwrap_or(build);
    build.strip_suffix(".json").unwrap_or(build)
}

fn pack(json: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(json).expect("to memory");
    encoder.finish().expect("to memory")
}

/// The keys a manifest names, from its bytes as the bucket has them.
fn keys_of(key: &str, bytes: &[u8]) -> Result<BTreeSet<String>, String> {
    let mut json = vec![];
    if key.ends_with(".gz") {
        flate2::read::GzDecoder::new(bytes).read_to_end(&mut json).map_err(|e| format!("{key}: {e}"))?;
    } else {
        json.extend_from_slice(bytes);
    }
    let manifest: Value = serde_json::from_slice(&json).map_err(|e| format!("{key}: {e}"))?;
    let keys = manifest["keys"].as_array().ok_or_else(|| format!("{key}: no keys"))?;
    keys.iter().map(|k| k.as_str().map(str::to_string).ok_or_else(|| format!("{key}: a key that is not text"))).collect()
}

/// The objects the bucket's newest manifest names: the build last
/// published (`//deploy:load -- --keys live`).
pub fn newest_keys(bucket: &dyn Bucket) -> Result<Vec<String>, String> {
    let newest = bucket.list(MANIFESTS)?.into_iter().max().ok_or("the data bucket has no manifest")?;
    let bytes = bucket.get(std::slice::from_ref(&newest))?.pop().flatten().ok_or("the manifest is gone")?;
    Ok(keys_of(&newest, &bytes)?.into_iter().collect())
}

/// Where this machine keeps a manifest it wrote or read: a manifest is
/// named for its time and build and never changes, so one read once is
/// not read from the bucket again.
fn copy(state: &Path, key: &str) -> PathBuf {
    state.join("manifests").join(key.strip_prefix(MANIFESTS).unwrap_or(key))
}

fn keep_copy(state: &Path, key: &str, bytes: &[u8]) {
    let path = copy(state, key);
    // A copy that cannot be kept is read from the bucket next time.
    let _ = fs::create_dir_all(path.parent().expect("in a directory")).and_then(|()| fs::write(&path, bytes));
}

/// The keys each of the bucket's `manifests` names: from this machine's
/// copy where it has one, from the bucket otherwise.
fn named_by(bucket: &dyn Bucket, state: &Path, manifests: &[String]) -> Result<Vec<BTreeSet<String>>, String> {
    let began = Instant::now();
    let mut bytes: Vec<Option<Vec<u8>>> = manifests.iter().map(|key| fs::read(copy(state, key)).ok()).collect();
    let absent: Vec<String> = manifests.iter().zip(&bytes).filter(|(_, b)| b.is_none()).map(|(key, _)| key.clone()).collect();
    let mut fetched = bucket.get(&absent)?.into_iter();
    for (key, bytes) in manifests.iter().zip(&mut bytes).filter(|(_, b)| b.is_none()) {
        let got = fetched.next().flatten().ok_or_else(|| format!("{key}: gone"))?;
        keep_copy(state, key, &got);
        *bytes = Some(got);
    }
    let bytes: Vec<Vec<u8>> = bytes.into_iter().flatten().collect();
    let named = laps::parallel::map(&bytes, |n, bytes| keys_of(&manifests[n], bytes)).into_iter().collect::<Result<Vec<_>, String>>()?;
    if !manifests.is_empty() {
        let size: usize = bytes.iter().map(Vec::len).sum();
        println!("read {} builds' lists of objects, {:.1} MB, {} of them from the bucket, in {:.1} s", manifests.len(), size as f64 / 1e6, absent.len(), began.elapsed().as_secs_f64());
    }
    Ok(named)
}

/// What the bucket keeps and what of it may go, by its manifests alone.
pub struct Kept {
    /// The newest `keep` builds, newest first.
    pub builds: Vec<String>,
    /// Their manifests.
    pub manifests: Vec<String>,
    /// Every object they name: what the bucket has for certain. A
    /// manifest is written once its objects are all put, and an object
    /// is removed only once no manifest left names it (`collect`).
    pub named: BTreeSet<String>,
    /// The manifests that go: older builds', and a kept build's earlier
    /// one that names nothing its newest does not.
    pub gone: Vec<String>,
    /// The objects only those name.
    pub unnamed: BTreeSet<String>,
}

/// Reads the bucket's manifests. A build published more than once (a
/// publish made again after it failed late, or the same code with other
/// data) has a manifest for each time and counts once: counted by
/// manifest, three publishes of one build left `keep = 3` keeping that
/// build alone.
pub fn kept(bucket: &dyn Bucket, state: &Path, keep: usize) -> Result<Kept, String> {
    let mut all = bucket.list(MANIFESTS)?;
    // Newest first, so that a build's newest manifest is met before its others.
    all.sort_by(|a, b| b.cmp(a));
    let mut builds: Vec<String> = vec![];
    for key in &all {
        let build = manifest_build(key);
        if !builds.iter().any(|b| b == build) && builds.len() < keep.max(1) {
            builds.push(build.to_string());
        }
    }
    let mut kept = Kept { builds, manifests: vec![], named: BTreeSet::new(), gone: vec![], unnamed: BTreeSet::new() };
    let mut newest: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut others: Vec<BTreeSet<String>> = vec![];
    for (key, keys) in all.iter().zip(named_by(bucket, state, &all)?) {
        let build = manifest_build(key);
        let stays = kept.builds.iter().any(|b| b == build) && newest.get(build).is_none_or(|newest| !keys.is_subset(newest));
        if stays {
            newest.entry(build).or_insert_with(|| keys.clone());
            kept.manifests.push(key.clone());
            kept.named.extend(keys);
        } else {
            kept.gone.push(key.clone());
            others.push(keys);
        }
    }
    kept.unnamed = others.into_iter().flatten().filter(|key| !kept.named.contains(key)).collect();
    Ok(kept)
}

/// Removes the manifests of builds no longer kept and the objects only
/// they name: a page of a build kept finds every file it asks for by
/// digest. The manifests go first, so that no manifest in the bucket
/// ever names an object that is gone; ended between the two, the
/// objects are left for `sweep`. The bucket is not listed.
pub fn collect(bucket: &dyn Bucket, state: &Path, keep: usize) -> Result<usize, String> {
    let kept = kept(bucket, state, keep)?;
    for chunk in kept.gone.chunks(200) {
        bucket.delete(chunk)?;
    }
    for key in &kept.gone {
        let _ = fs::remove_file(copy(state, key));
    }
    let unnamed: Vec<String> = kept.unnamed.into_iter().collect();
    let chunks: Vec<&[String]> = unnamed.chunks(200).collect();
    laps::parallel::map(&chunks, |_, chunk| bucket.delete(chunk)).into_iter().collect::<Result<Vec<()>, String>>()?;
    let gone = kept.gone.len() + unnamed.len();
    if gone > 0 {
        println!("removed {} lists and {} objects no kept build names (the newest {keep} builds are kept: {})", kept.gone.len(), unnamed.len(), kept.builds.join(", "));
    }
    Ok(gone)
}

/// What a sweep found.
#[derive(Debug, Default, PartialEq)]
pub struct Swept {
    /// Objects in the bucket, manifests among them.
    pub listed: usize,
    /// Objects no kept build names, and manifests not kept, put longer
    /// ago than the sweep was told to spare.
    pub strays: Vec<String>,
    /// Those put more lately: a publish under way has put its objects
    /// and not yet written its manifest.
    pub young: usize,
    /// Objects a kept build names that the bucket does not have.
    pub missing: Vec<String>,
    pub removed: usize,
}

/// Lists the whole bucket and compares it with the kept builds'
/// manifests, which a publish does not do. Strays are what a publish
/// left that ended early (objects put and never named; objects whose
/// manifest went before they did); with `remove` they go, manifests
/// first, but not those put within `spare`. Missing objects are a
/// bucket that has lost what a manifest names: `publish --list` puts
/// them again.
pub fn sweep(bucket: &dyn Bucket, state: &Path, keep: usize, spare: Duration, remove: bool) -> Result<Swept, String> {
    let began = Instant::now();
    let listed = bucket.list_all()?;
    println!("listed {} objects of {} in {:.1} s", listed.len(), bucket.describe(), began.elapsed().as_secs_f64());
    let kept = kept(bucket, state, keep)?;
    let young = now().saturating_sub(spare.as_secs());
    let mut swept = Swept { listed: listed.len(), ..Swept::default() };
    let mut has: BTreeSet<&str> = BTreeSet::new();
    for object in &listed {
        has.insert(&object.key);
        let stays = if object.key.starts_with(MANIFESTS) {
            kept.manifests.contains(&object.key)
        } else {
            object.key.starts_with(DEPLOYMENTS) || kept.named.contains(&object.key)
        };
        if stays {
        } else if object.modified > young {
            swept.young += 1;
        } else {
            swept.strays.push(object.key.clone());
        }
    }
    swept.missing = kept.named.iter().filter(|key| !has.contains(key.as_str())).cloned().collect();
    if remove {
        // Manifests first, as `collect` removes them.
        let (manifests, objects): (Vec<String>, Vec<String>) = swept.strays.iter().cloned().partition(|key| key.starts_with(MANIFESTS));
        for chunk in manifests.chunks(200) {
            bucket.delete(chunk)?;
        }
        let chunks: Vec<&[String]> = objects.chunks(200).collect();
        laps::parallel::map(&chunks, |_, chunk| bucket.delete(chunk)).into_iter().collect::<Result<Vec<()>, String>>()?;
        swept.removed = swept.strays.len();
    }
    Ok(swept)
}

/// Makes the deployment before the last one live again, checks that the
/// site says its build, and records the roll back. Its objects are still
/// in the bucket while `keep` is 2 or more.
pub fn roll_back(bucket: &dyn Bucket, host: &dyn Host, served: &dyn Served) -> Result<Deployment, String> {
    let all = deployments(bucket)?;
    let live = host.live()?.ok_or("nothing is deployed")?;
    let current = all.iter().rev().find(|(_, d)| d.version == live).ok_or_else(|| format!("version {live} is live, and no deployment recorded made it"))?;
    let before = all
        .iter()
        .rev()
        .find(|(_, d)| d.version != live && d.time <= current.1.time && d.rolled_back_to.is_none())
        .or_else(|| all.iter().rev().find(|(_, d)| d.version != live))
        .ok_or("no deployment before the live one is recorded")?;
    host.roll_back(&before.1.version)?;
    let unverified = match served.build() {
        Ok(Some(build)) if build == before.1.build => vec![],
        Ok(other) => return Err(format!("rolled back to version {}, and / says build {other:?}, not {}", before.1.version, before.1.build)),
        Err(e) => vec![format!("{}: {e}", Part::Build.what())],
    };
    let deployment = Deployment { time: now(), previous: Some(live), rolled_back_to: Some(before.0.clone()), unverified, ..before.1.clone() };
    record_new(bucket, &deployment)?;
    println!("rolled back to build {} (version {}), from {}", deployment.build, deployment.version, before.0);
    Ok(deployment)
}

/// The most a session's telemetry file grows to: the server's
/// `TELEMETRY_CAP` (server/src/main.rs).
pub const TELEMETRY_CAP: u64 = 50 << 20;

/// Pulls every session's records from the telemetry bucket into `dir`,
/// one file a session as the server writes them, so that
/// `//tools/telemetry` reads them: each record checked as the server
/// checks it, in the order of `n`, merged with what the file has. The
/// records pulled are removed from the bucket unless `keep_remote`.
pub fn pull_telemetry(bucket: &dyn Bucket, dir: &Path, keep_remote: bool) -> Result<(usize, usize), String> {
    let keys = bucket.list("t/")?;
    let mut sessions: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for key in keys {
        if let Some(session) = key.split('/').nth(1) {
            sessions.entry(session.to_string()).or_default().push(key);
        }
    }
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let (mut kept, mut dropped) = (0, 0);
    for (session, keys) in &sessions {
        let mut records: BTreeMap<u64, telemetry::Record> = BTreeMap::new();
        for chunk in keys.chunks(200) {
            for bytes in bucket.get(chunk)?.into_iter().flatten() {
                match std::str::from_utf8(&bytes).map_err(|e| e.to_string()).and_then(telemetry::Record::from_json) {
                    Ok(record) if record.session == *session => {
                        records.insert(record.n, record);
                    }
                    _ => dropped += 1,
                }
            }
        }
        let Some(first) = records.values().next() else { continue };
        let file = dir.join(telemetry::file_name(first.started, session));
        for line in fs::read_to_string(&file).unwrap_or_default().lines() {
            if let Ok(record) = telemetry::Record::from_json(line) {
                records.entry(record.n).or_insert(record);
            }
        }
        let mut text = String::new();
        for record in records.values() {
            let line = serde_json::to_string(record).map_err(|e| e.to_string())? + "\n";
            if (text.len() + line.len()) as u64 > TELEMETRY_CAP {
                break;
            }
            text += &line;
            kept += 1;
        }
        fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
        println!("{}: {} records", file.display(), records.len());
        if !keep_remote {
            for chunk in keys.chunks(200) {
                bucket.delete(chunk)?;
            }
        }
    }
    Ok((kept, dropped))
}

#[cfg(test)]
mod tests {
    #[test]
    fn progress_says_how_far_how_fast_and_what_is_left() {
        assert_eq!(super::line("put", 1000, 5000, 10_000_000, 50_000_000, 10.0), "put: 1000 of 5000, 10.0 of 50.0 MB, 100 a second, about 40 s left");
        assert_eq!(super::line("put", 1000, 100_000, 0, 0, 10.0), "put: 1000 of 100000, 100 a second, about 16 min left");
        assert_eq!(super::line("put", 5000, 5000, 0, 0, 50.0), "put: 5000 of 5000, 100 a second, in 50 s");
    }
}
