//! Traces asked of a server made here, which has what adsb.lol and GitHub
//! have: an API, and archives in parts behind a redirect.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use adsb::Keeper;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use recording::DAY;
use recording::fetch::{Failure, Hosts};

const VISITOR: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
/// 2024-07-04.
const PAST: f64 = 1_720_051_200.0;

/// What the server has, and what it was asked.
#[derive(Default)]
struct Has {
    files: BTreeMap<String, Vec<u8>>,
    asked: Mutex<Vec<String>>,
    /// Answers everything with 429.
    tired: bool,
    /// Gives the whole file whatever part is asked for.
    deaf: bool,
}

async fn serve(State(has): State<Arc<Has>>, uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path();
    has.asked.lock().unwrap().push(path.into());
    if has.tired {
        return (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "120")]).into_response();
    }
    let Some(file) = has.files.get(path.trim_start_matches("/stored")) else { return StatusCode::NOT_FOUND.into_response() };
    // A release's file is elsewhere.
    if path.starts_with("/archive") {
        return (StatusCode::FOUND, [("location", format!("http://{}/stored{path}", headers["host"].to_str().unwrap()))]).into_response();
    }
    let range = headers.get("range").and_then(|r| r.to_str().ok()?.strip_prefix("bytes=")?.split_once('-')).filter(|_| !has.deaf);
    match range {
        None => file.clone().into_response(),
        Some((from, to)) => {
            let (from, to) = (from.parse::<usize>().unwrap(), to.parse::<usize>().unwrap().min(file.len() - 1));
            (StatusCode::PARTIAL_CONTENT, [("content-range", format!("bytes {from}-{to}/{}", file.len()))], file[from..=to].to_vec()).into_response()
        }
    }
}

/// Runs `test` with a keeper that asks a server of `has`, and nothing else.
fn with<F: Future>(name: &str, has: Has, test: impl FnOnce(Arc<Keeper>, Arc<Has>) -> F) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let has = Arc::new(has);
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let host = format!("http://{}", listener.local_addr().unwrap());
        let router = axum::Router::new().fallback(serve).with_state(has.clone());
        tokio::spawn(async move { axum::serve(listener, router).await });
        let dir = PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join(name);
        test(Arc::new(Keeper::new(Hosts { api: format!("{host}/api"), archive: format!("{host}/archive"), weather: format!("{host}/weather") }, dir, 200_000)), has).await;
    });
}

/// How many were asked since the last call.
fn asked(has: &Has) -> usize {
    std::mem::take(&mut *has.asked.lock().unwrap()).len()
}

/// The archive of `PAST` in two files, and the addresses in it.
fn past(kind: &str, year: u32) -> (Has, Vec<String>) {
    let (tar, all) = made_archive::archive(48, 20);
    let name = |end: &str| format!("/archive/globe_history_{year}/releases/download/v2024.07.04-planes-readsb-{kind}/v2024.07.04-planes-readsb-{kind}.tar.{end}");
    let (first, second) = tar.split_at(tar.len() / 3 + 77);
    (Has { files: BTreeMap::from([(name("aa"), first.to_vec()), (name("ab"), second.to_vec())]), ..Has::default() }, all)
}

#[test]
fn a_past_day_is_searched_once() {
    let (has, all) = past("prod-0", 2024);
    with("past", has, async |keeper, has| {
        let first = keeper.trace(&all[500], Some(PAST), VISITOR).await.unwrap();
        assert!(first.starts_with(all[500].as_bytes()));
        assert!(asked(&has) > 5);
        assert_eq!(keeper.trace(&all[500], Some(PAST), VISITOR).await.unwrap(), first);
        assert_eq!(asked(&has), 0, "it is kept");
        // Two who ask for the same have one search.
        let (one, two) = tokio::join!(keeper.trace(&all[501], Some(PAST), VISITOR), keeper.trace(&all[501], Some(PAST), VISITOR));
        assert_eq!(one, two);
        assert!(one.unwrap().starts_with(all[501].as_bytes()));
        let names = |has: &Has| has.asked.lock().unwrap().iter().filter(|path| path.ends_with(".tar")).count();
        assert_eq!(names(&has), 0, "the archive is known");
        assert_eq!(keeper.trace("ffffff", Some(PAST), VISITOR).await, Err(Failure::NoAircraft));
        // The traces kept take no more than they may.
        for icao in all.iter().step_by(131) {
            assert!(keeper.trace(icao, Some(PAST), VISITOR).await.unwrap().starts_with(icao.as_bytes()), "{icao}");
        }
        let kept: u64 = std::fs::read_dir(PathBuf::from(std::env::var_os("TEST_TMPDIR").unwrap()).join("past")).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).sum();
        assert!(kept <= 200_000, "{kept}");
    });
}

#[test]
fn a_day_has_its_archive_under_another_name() {
    let (has, all) = past("staging-0", 2024);
    with("staging", has, async |keeper, _| {
        assert!(keeper.trace(&all[3], Some(PAST), VISITOR).await.unwrap().starts_with(all[3].as_bytes()));
        assert_eq!(keeper.trace(&all[3], Some(PAST + DAY), VISITOR).await, Err(Failure::NoDay));
    });
}

#[test]
fn a_day_that_no_archive_can_have_is_not_asked_for() {
    with("days", Has::default(), async |keeper, has| {
        assert_eq!(keeper.trace("abcdef", Some(1_676_505_600.0 - DAY), VISITOR).await, Err(Failure::TooOld));
        assert_eq!(keeper.trace("abcdef", Some(4e9), VISITOR).await, Err(Failure::Future));
        assert_eq!(asked(&has), 0);
    });
}

#[test]
fn the_last_hours_are_the_apis() {
    let has = Has { files: BTreeMap::from([("/api/1/trace/full/abcdef".into(), b"trace".to_vec())]), ..Has::default() };
    with("latest", has, async |keeper, has| {
        let today = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs_f64();
        assert_eq!(keeper.trace("abcdef", None, VISITOR).await.unwrap(), b"trace");
        assert_eq!(asked(&has), 1);
        assert_eq!(keeper.trace("abcdef", Some(today), VISITOR).await.unwrap(), b"trace");
        assert_eq!(asked(&has), 0, "it is kept for a while");
        // Yesterday's archive is not there yet.
        assert_eq!(keeper.trace("abcdef", Some(today - DAY), VISITOR).await.unwrap(), b"trace");
        assert_eq!(keeper.trace("fedcba", None, VISITOR).await, Err(Failure::NoAircraft));
    });
}

#[test]
fn the_reports_of_an_hour_are_asked_for_once() {
    let has = Has { files: BTreeMap::from([("/weather/cgi-bin/request/asos.py".into(), b"station".to_vec())]), ..Has::default() };
    with("weather", has, async |keeper, has| {
        for _ in 0..2 {
            assert_eq!(keeper.reports(&["KSFO".into(), "KOAK".into()], PAST, VISITOR).await.unwrap(), b"station");
        }
        assert_eq!(asked(&has), 1);
    });
}

#[test]
fn a_server_that_wants_a_rest_has_it() {
    with("tired", Has { tired: true, ..Has::default() }, async |keeper, has| {
        assert_eq!(keeper.trace("abcdef", None, VISITOR).await, Err(Failure::Busy(120.0)));
        assert_eq!(asked(&has), 1);
        let Err(Failure::Busy(wait)) = keeper.trace("fedcba", Some(PAST), VISITOR).await else { panic!("asked again") };
        assert!((100.0..=120.0).contains(&wait), "{wait}");
        assert_eq!(asked(&has), 0);
    });
}

#[test]
fn an_answer_that_is_not_what_was_asked_is_refused() {
    let (has, all) = past("prod-0", 2024);
    with("deaf", Has { deaf: true, ..has }, async |keeper, _| {
        assert_eq!(keeper.trace(&all[3], Some(PAST), VISITOR).await, Err(Failure::Fault));
    });
    let has = Has { files: BTreeMap::from([("/api/1/trace/full/abcdef".into(), vec![0; 9 << 20])]), ..Has::default() };
    with("long", has, async |keeper, _| assert_eq!(keeper.trace("abcdef", None, VISITOR).await, Err(Failure::Fault)));
}

#[test]
fn a_visitor_has_so_many_searches() {
    with("visitor", Has::default(), async |keeper, has| {
        for n in 0..20 {
            assert_eq!(keeper.trace(&format!("{n:06x}"), None, VISITOR).await, Err(Failure::NoAircraft));
        }
        assert!(matches!(keeper.trace("abcdef", None, VISITOR).await, Err(Failure::Busy(wait)) if wait > 3500.0));
        assert_eq!(asked(&has), 20);
        assert_eq!(keeper.trace("abcdef", None, IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1))).await, Err(Failure::NoAircraft));
    });
}
