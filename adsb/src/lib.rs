//! Has the trace of an aircraft on a day from adsb.lol, or from those kept
//! here. `recording::fetch` says what to ask; this asks it, politely: one
//! search at a time, few requests at once, none while the server wants a
//! rest, and no trace twice. README.md has the limits.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use futures_util::stream::{self, StreamExt};
use http_body_util::{BodyExt, Empty, Limited};
use hyper::header::{CONTENT_RANGE, HeaderMap, LOCATION, RANGE, RETRY_AFTER, USER_AGENT};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use recording::DAY;
use recording::fetch::{self, Answer, Archive, Failure, Get, Hosts, Step};

/// How many requests run at once.
const PARALLEL: usize = 6;
/// The longest wait for a connection, for an answer and for a trace.
const CONNECT: Duration = Duration::from_secs(10);
const ANSWER: Duration = Duration::from_secs(30);
const WHOLE: Duration = Duration::from_secs(90);
/// The archive of the weather refuses a visitor who asks more often than
/// once a second (HTTP 429): <https://mesonet.agron.iastate.edu/cgi-bin/request/asos.py?help>.
const APART: Duration = Duration::from_secs(3);
/// How many wait for their turn; more are told to come later.
const WAITING: usize = 4;
/// How many searches a visitor has in how long.
const SEARCHES: usize = 20;
const PERIOD: Duration = Duration::from_secs(3600);
/// How long a day that goes on is kept.
const FRESH: Duration = Duration::from_secs(600);
/// Of how many days what is known of the archive is kept, in memory.
const DAYS: usize = 32;
/// What the requests say they come from.
const AGENT: &str = "flight-simulator";
/// Where GitHub sends who asks for a release's file.
const FILES: [&str; 2] = ["release-assets.githubusercontent.com", "objects.githubusercontent.com"];

type Http = Client<hyper_rustls::HttpsConnector<HttpConnector>, Empty<Bytes>>;

/// The traces kept in a directory, and what asks for more.
pub struct Keeper {
    hosts: Hosts,
    client: Http,
    dir: PathBuf,
    /// The most the traces take there, bytes.
    cap: u64,
    archives: Mutex<BTreeMap<i64, Archive>>,
    turn: tokio::sync::Mutex<()>,
    /// When the archive of the weather last answered.
    weather: tokio::sync::Mutex<Option<Instant>>,
    waiting: AtomicUsize,
    /// No question before this.
    rest: Mutex<Option<Instant>>,
    visitors: Mutex<BTreeMap<IpAddr, VecDeque<Instant>>>,
}

fn client() -> Http {
    // ring needs no CMake, which aws-lc-rs does.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("ring has TLS 1.2 and 1.3")
        .with_root_certificates(roots)
        .with_no_client_auth();
    let mut connector = HttpConnector::new();
    connector.enforce_http(false);
    connector.set_connect_timeout(Some(CONNECT));
    let https = hyper_rustls::HttpsConnectorBuilder::new().with_tls_config(tls).https_or_http().enable_http1().wrap_connector(connector);
    Client::builder(TokioExecutor::new()).pool_idle_timeout(Duration::from_secs(60)).build(https)
}

/// The scheme and the host of an address.
fn origin(url: &str) -> Option<(String, String)> {
    let uri: hyper::Uri = url.parse().ok()?;
    Some((uri.scheme_str()?.into(), uri.authority()?.as_str().into()))
}

/// Whether a server may send us from one address to another.
fn follows(from: &str, to: &str) -> bool {
    origin(to).is_some_and(|to| origin(from).as_ref() == Some(&to) || (to.0 == "https" && FILES.contains(&to.1.as_str())))
}

fn text<'a>(headers: &'a HeaderMap, name: &hyper::header::HeaderName) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

/// One request, without following: its status, its headers and its body.
async fn ask(client: &Http, url: &str, get: &Get) -> Option<(u16, HeaderMap, Vec<u8>)> {
    let request = hyper::Request::get(url).header(USER_AGENT, AGENT);
    let request = match &get.range {
        Some(range) => request.header(RANGE, format!("bytes={}-{}", range.start, range.end - 1)),
        None => request,
    };
    let request = request.body(Empty::new()).ok()?;
    let whole = async {
        let response = client.request(request).await.inspect_err(|e| eprintln!("{}: {e:?}", origin(url).map_or(String::new(), |(_, host)| host))).ok()?;
        let (status, headers) = (response.status().as_u16(), response.headers().clone());
        // What is said with another status is not read.
        let body = match status {
            200 if get.range.is_some() => return Some((0, headers, vec![])),
            200 | 206 => Limited::new(response.into_body(), get.most as usize).collect().await.ok()?.to_bytes().to_vec(),
            _ => vec![],
        };
        Some((status, headers, body))
    };
    tokio::time::timeout(ANSWER, whole).await.ok()?
}

/// The answer to `get`, by where its address led before if it did.
async fn answer(client: &Http, get: &Get, led: &Mutex<BTreeMap<String, String>>) -> Answer {
    let known = led.lock().unwrap().get(&get.url).cloned();
    let mut url = known.unwrap_or_else(|| get.url.clone());
    for _ in 0..4 {
        let Some((status, headers, body)) = ask(client, &url, get).await else { return Answer::default() };
        if let (301 | 302 | 307 | 308, Some(to)) = (status, text(&headers, &LOCATION)) {
            if !follows(&url, to) {
                return Answer::default();
            }
            url = to.to_string();
            continue;
        }
        if url != get.url {
            led.lock().unwrap().insert(get.url.clone(), url);
        }
        return Answer {
            status,
            total: text(&headers, &CONTENT_RANGE).and_then(|v| v.rsplit('/').next()?.parse().ok()),
            retry_after: text(&headers, &RETRY_AFTER).and_then(|v| v.trim().parse().ok()),
            body,
        };
    }
    Answer::default()
}

/// Removes the oldest of the files in `dir` until all take `cap` bytes at most.
fn prune(dir: &Path, cap: u64) -> io::Result<()> {
    let mut files: Vec<(SystemTime, u64, PathBuf)> =
        fs::read_dir(dir)?.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.metadata().ok()?.len(), e.path()))).collect();
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (_, size, path) in files {
        if total <= cap {
            break;
        }
        fs::remove_file(path)?;
        total -= size;
    }
    Ok(())
}

fn now() -> f64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

impl Keeper {
    pub fn new(hosts: Hosts, dir: PathBuf, cap: u64) -> Keeper {
        Keeper {
            hosts,
            client: client(),
            dir,
            cap,
            archives: Mutex::default(),
            turn: tokio::sync::Mutex::default(),
            weather: tokio::sync::Mutex::default(),
            waiting: AtomicUsize::new(0),
            rest: Mutex::default(),
            visitors: Mutex::default(),
        }
    }

    /// The file of a trace: of a day in the archive for good, or of what
    /// the last hours had.
    fn file(&self, icao: &str, day: i64, whole: bool) -> PathBuf {
        self.dir.join(format!("{icao}-{day}{}.json.gz", if whole { "" } else { "-part" }))
    }

    fn kept(&self, icao: &str, day: i64) -> Option<Vec<u8>> {
        let part = self.file(icao, day, false);
        let fresh = || fs::metadata(&part).ok()?.modified().ok()?.elapsed().ok().filter(|&age| age < FRESH);
        fs::read(self.file(icao, day, true)).ok().or_else(|| fresh().and_then(|_| fs::read(&part).ok()))
    }

    fn keep(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let part = path.with_extension("receiving");
        fs::write(&part, bytes)?;
        fs::rename(&part, path)?;
        prune(&self.dir, self.cap)
    }

    /// How long `visitor` has to wait for another search, seconds.
    fn counts(&self, visitor: IpAddr) -> Option<f64> {
        let mut visitors = self.visitors.lock().unwrap();
        visitors.retain(|_, times| times.back().is_some_and(|t| t.elapsed() < PERIOD));
        let times = visitors.entry(visitor).or_default();
        while times.front().is_some_and(|t| t.elapsed() >= PERIOD) {
            times.pop_front();
        }
        if times.len() >= SEARCHES {
            return times.front().map(|t| (PERIOD - t.elapsed().min(PERIOD)).as_secs_f64());
        }
        times.push_back(Instant::now());
        None
    }

    fn rests(&self) -> Option<f64> {
        self.rest.lock().unwrap().and_then(|until| until.checked_duration_since(Instant::now())).map(|d| d.as_secs_f64())
    }

    /// The trace of an aircraft (`link::icao`) on a day, the start of it in
    /// POSIX seconds, or the latest: a JSON file, gzipped. A search that is
    /// begun ends even if the visitor leaves.
    pub async fn trace(self: &Arc<Keeper>, icao: &str, day: Option<f64>, visitor: IpAddr) -> Result<Vec<u8>, Failure> {
        let day = day.unwrap_or_else(now);
        let number = (day / DAY).floor() as i64;
        if let Some(trace) = self.kept(icao, number) {
            return Ok(trace);
        }
        // What needs no question is not counted.
        if let Step::Done(done) = fetch::next(&fetch::search(&self.hosts, icao, Some(day), now(), None)) {
            return done;
        }
        if let Some(wait) = self.rests().or_else(|| self.counts(visitor)) {
            return Err(Failure::Busy(wait));
        }
        if self.waiting.fetch_add(1, Ordering::SeqCst) > WAITING {
            self.waiting.fetch_sub(1, Ordering::SeqCst);
            return Err(Failure::Busy(30.0));
        }
        let (keeper, icao) = (self.clone(), icao.to_string());
        let found = tokio::spawn(async move {
            let found = tokio::time::timeout(WHOLE, keeper.find(&icao, number)).await;
            keeper.waiting.fetch_sub(1, Ordering::SeqCst);
            found.unwrap_or(Err(Failure::Fault))
        });
        found.await.unwrap_or(Err(Failure::Fault))
    }

    /// The reports of the weather of `stations` about an hour, the start of
    /// it in POSIX seconds, as `recording::weather::read` reads them.
    pub async fn reports(&self, stations: &[String], hour: f64, visitor: IpAddr) -> Result<Vec<u8>, Failure> {
        // An hour that goes on has more later.
        let part = if now() - hour < 3.0 * 3600.0 { "-part" } else { "" };
        let file = self.dir.join(format!("{}-{hour:.0}{part}.csv", stations.join("-")));
        let fresh = |file: &Path| part.is_empty() || fs::metadata(file).ok().and_then(|m| m.modified().ok()?.elapsed().ok()).is_some_and(|age| age < FRESH);
        if let Some(reports) = fs::read(&file).ok().filter(|_| fresh(&file)) {
            return Ok(reports);
        }
        if let Some(wait) = self.counts(visitor) {
            return Err(Failure::Busy(wait));
        }
        let mut last = self.weather.lock().await;
        if let Some(wait) = last.and_then(|last| APART.checked_sub(last.elapsed())) {
            tokio::time::sleep(wait).await;
        }
        let got = answer(&self.client, &recording::weather::request(&self.hosts.weather, stations, hour), &Mutex::default()).await;
        *last = Some(Instant::now());
        if got.status != 200 {
            eprintln!("the archive of the weather answers {}", got.status);
            return Err(Failure::Fault);
        }
        if let Err(e) = self.keep(&file, &got.body) {
            eprintln!("reports are not kept in {}: {e}", self.dir.display());
        }
        Ok(got.body)
    }

    async fn find(&self, icao: &str, day: i64) -> Result<Vec<u8>, Failure> {
        let _turn = self.turn.lock().await;
        // Whoever was before may have found it, or have been sent away.
        if let Some(trace) = self.kept(icao, day) {
            return Ok(trace);
        }
        if let Some(wait) = self.rests() {
            return Err(Failure::Busy(wait));
        }
        let known = self.archives.lock().unwrap().get(&day).cloned();
        let mut search = fetch::search(&self.hosts, icao, Some(day as f64 * DAY), now(), known);
        let led = Mutex::default();
        let (began, mut rounds) = (Instant::now(), 0);
        let found = loop {
            match fetch::next(&search) {
                Step::Done(done) => break done,
                Step::Ask(gets) => {
                    rounds += 1;
                    let answers = stream::iter(gets.iter().map(|get| answer(&self.client, get, &led)).collect::<Vec<_>>()).buffered(PARALLEL).collect().await;
                    search = fetch::took(search, answers);
                }
            }
        };
        println!("trace {icao} {day}: {:.1} MB of the archive in {rounds} rounds, {:.1} s", search.read as f64 / 1e6, began.elapsed().as_secs_f64());
        let whole = search.archive.is_some();
        if let Some(archive) = search.archive {
            let mut archives = self.archives.lock().unwrap();
            archives.insert(day, archive);
            while archives.len() > DAYS {
                archives.pop_first();
            }
        }
        match &found {
            Ok(trace) => {
                if let Err(e) = self.keep(&self.file(icao, day, whole), trace) {
                    eprintln!("a trace is not kept in {}: {e}", self.dir.display());
                }
            }
            Err(Failure::Busy(wait)) => *self.rest.lock().unwrap() = Some(Instant::now() + Duration::from_secs_f64(wait.clamp(1.0, DAY))),
            Err(_) => (),
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server can send us to its own files and to GitHub's, and nowhere else.
    #[test]
    fn only_known_hosts_are_followed() {
        let from = "https://github.com/adsblol/x/releases/download/y/y.tar";
        assert!(follows(from, "https://release-assets.githubusercontent.com/a?b=c"));
        assert!(follows(from, "https://github.com/other"));
        for to in ["http://release-assets.githubusercontent.com/a", "https://localhost/a", "http://127.0.0.1/", "https://release-assets.githubusercontent.com.example.org/", "https://x@release-assets.githubusercontent.com/", "/a", ""] {
            assert!(!follows(from, to), "{to}");
        }
    }
}
