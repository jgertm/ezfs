//! The hostile cases: what a client that is not the page could send the
//! Worker, and what the Worker (deploy/worker/worker.js) and the edge
//! before it must answer. The same cases run against the live site
//! (`load abuse`, a few hundred requests, from one address) and against
//! the script itself in Chrome (tests/cases.rs), where the edge is not.
//!
//! In order, because the limits count: the address's records a minute
//! (`RECORDS_A_MINUTE`) count every POST, so the cheap refusals come
//! first, the flood last but for the burst that trips the WAF's rule.

use std::sync::Arc;

use serde::Serialize;
use serde_json::json;

use crate::plan::{Body, Kind, Origin, Request, session};

/// What a case's answers must be.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Expect {
    /// Every answer one of these.
    All(Vec<u16>),
    /// At most `at_most` answers `ok` (the limit, give or take `slack`,
    /// since Workers' rate limits are approximate, per location), then
    /// `then`; no other answer.
    Limit { ok: u16, at_most: usize, slack: usize, then: u16 },
    /// The edge's rule (100 requests in 10 s an address, WAF): at most
    /// `through` answered by the site, the rest refused by Cloudflare
    /// itself, and at least one so.
    Edge { through: usize },
}

#[derive(Clone, Debug, Serialize)]
pub struct Case {
    pub name: &'static str,
    pub why: &'static str,
    pub expect: Expect,
    /// Only at the edge: not the script's (skipped in its test).
    pub edge: bool,
    /// Requests at once (1: one after another).
    pub concurrency: usize,
    #[serde(skip)]
    pub requests: Vec<Request>,
}

/// The build no release has: what a page left open from another build asks with.
pub const STALE: &str = "0000000000000000";

fn post(body: Body, at: f64, label: &str) -> Request {
    Request {
        method: "POST",
        origin: Origin::Site,
        path: "/telemetry".into(),
        at,
        kind: Kind::Abuse,
        body,
        headers: vec![("content-type".into(), "text/plain;charset=UTF-8".into())],
        first_load: false,
        expected_wire: 0,
        label: label.into(),
    }
}

fn text(s: &str) -> Body {
    Body::Bytes(Arc::new(s.as_bytes().to_vec()))
}

/// A record as the page sends one, small.
pub fn record(session: &str, n: u64, kind: &str, format: u64) -> String {
    json!({"format": format, "session": session, "started": 1_796_455_147_000u64, "n": n, "time": n as f64 * 1000.0, "kind": kind, "load_test": true}).to_string()
}

/// The cases of run `run` (which names its sessions: `plan::session`).
pub fn cases(run: u16) -> Vec<Case> {
    let s = |i: u16| session(run, 0xff00 + i);
    let one = |name, why, expect: Expect, body: Body| Case { name, why, expect, edge: false, concurrency: 1, requests: vec![post(body, 0.0, name)] };
    let mut cases = vec![
        Case {
            name: "telemetry-get",
            why: "only POST",
            expect: Expect::All(vec![405]),
            edge: false,
            concurrency: 1,
            requests: vec![Request { method: "GET", body: Body::None, ..post(Body::None, 0.0, "telemetry-get") }],
        },
        one("not-json", "not JSON", Expect::All(vec![400]), text("{")),
        one("not-utf8", "not UTF-8", Expect::All(vec![400]), Body::Bytes(Arc::new(vec![0xff, 0xfe, 0x7b]))),
        one("not-a-record", "JSON, not a record", Expect::All(vec![400]), text("[]")),
        one("format", "another format", Expect::All(vec![400]), text(&record(&s(0), 0, "boot", 2))),
        one("session-name", "a session's name the page never makes", Expect::All(vec![400]), text(&record("../../etc", 0, "boot", 1))),
        one("session-full", "n past a session's last", Expect::All(vec![400]), text(&record(&s(0), 16_384, "second", 1))),
        one("kind", "a kind of record there is not", Expect::All(vec![400]), text(&record(&s(0), 1, "other", 1))),
        one("too-large", "a body over 256 KiB, its length said", Expect::All(vec![413]), text(&" ".repeat(300 * 1024))),
        one("too-large-streamed", "a body over 256 KiB, its length not said: read no further than the limit", Expect::All(vec![413]), Body::Streamed(Arc::new(vec![b' '; 1 << 20]))),
        one("stranger", "a record late in a session that never began", Expect::All(vec![404]), text(&record(&s(1), 64, "second", 1))),
    ];
    let code = |path: &str| Request { method: "GET", path: path.into(), kind: Kind::Abuse, headers: vec![], ..post(Body::None, 0.0, "stale-build") };
    cases.push(Case {
        name: "stale-build",
        why: "the code of a build not served: 409, as a page left open across a release must find",
        expect: Expect::All(vec![409]),
        edge: false,
        concurrency: 1,
        requests: [format!("/app/app/app.js?build={STALE}"), format!("/app/app/app_bg.wasm?build={STALE}"), format!("/web/sound.js?build={STALE}"), format!("/sound/sound.wasm?build={STALE}")]
            .iter()
            .map(|p| code(p))
            .collect(),
    });
    // A session begun, then one record of it again and again: kept again,
    // an R2 write (and a list) each time, bounded by the address's rate
    // only. (A session's first record sent again would count as a new
    // session each time: `n` 0 is never looked up.)
    cases.push(Case {
        name: "overwrite",
        why: "one record sent again and again: each a write",
        expect: Expect::All(vec![200]),
        edge: false,
        concurrency: 1,
        requests: std::iter::once(record(&s(2), 0, "boot", 1))
            .chain((0..5).map(|_| record(&s(2), 1, "second", 1)))
            .enumerate()
            .map(|(i, r)| post(text(&r), i as f64 * 0.2, "overwrite"))
            .collect(),
    });
    cases.push(Case {
        name: "sessions",
        why: "new sessions from one address: 6 a minute",
        expect: Expect::Limit { ok: 200, at_most: 6, slack: 0, then: 429 },
        edge: false,
        concurrency: 1,
        requests: (0..8).map(|i| post(text(&record(&s(10 + i), 0, "boot", 1)), i as f64 * 0.25, "sessions")).collect(),
    });
    // At 8 a second, under the edge's 100 in 10 s: the Worker's own
    // limit, 300 a minute, all the cases before counted in it. A kept
    // record takes the Worker about a third of a second (a list and a
    // put), so several are in flight to keep the pace.
    cases.push(Case {
        name: "flood",
        why: "records from one address faster than a page sends: 300 a minute",
        expect: Expect::Limit { ok: 200, at_most: 300, slack: 30, then: 429 },
        edge: false,
        concurrency: 6,
        requests: (1..=320).map(|n| post(text(&record(&s(2), n, "second", 1)), n as f64 / 8.0, "flood")).collect(),
    });
    // As fast as one client can: past the edge's rule.
    cases.push(Case {
        name: "burst",
        why: "150 posts in a moment: the WAF's rule, 100 in 10 s an address, blocks for 10 s",
        expect: Expect::Edge { through: 110 },
        edge: true,
        concurrency: 10,
        requests: (0..150).map(|_| post(text("{"), 0.0, "burst")).collect(),
    });
    cases
}

/// Whether a case's answers are what it expects: `answers` are each
/// request's status and whether the site answered (not the edge).
pub fn verdict(expect: &Expect, answers: &[(u16, bool)]) -> Result<(), String> {
    let statuses: Vec<u16> = answers.iter().map(|a| a.0).collect();
    match expect {
        Expect::All(allowed) => match statuses.iter().find(|s| !allowed.contains(s)) {
            Some(s) => Err(format!("answered {s}, not one of {allowed:?}: {statuses:?}")),
            None => Ok(()),
        },
        Expect::Limit { ok, at_most, slack, then } => {
            let oks = statuses.iter().filter(|s| *s == ok).count();
            let thens = statuses.iter().filter(|s| *s == then).count();
            if oks + thens != statuses.len() {
                Err(format!("answers other than {ok} and {then}: {statuses:?}"))
            } else if oks > at_most + slack {
                Err(format!("{oks} answered {ok}, over the limit of {at_most}"))
            } else if thens == 0 && statuses.len() > *at_most {
                Err(format!("none refused ({then}) of {}", statuses.len()))
            } else {
                Ok(())
            }
        }
        Expect::Edge { through } => {
            let site = answers.iter().filter(|a| a.1).count();
            let edge = answers.iter().filter(|a| !a.1 && a.0 != 0).count();
            if site > *through {
                Err(format!("{site} reached the site, over {through}"))
            } else if edge == 0 {
                Err("none refused at the edge".into())
            } else {
                Ok(())
            }
        }
    }
}

/// The sessions the cases write.
pub fn sessions(cases: &[Case]) -> Vec<String> {
    let mut out: Vec<String> = cases
        .iter()
        .flat_map(|c| &c.requests)
        .filter_map(|r| match &r.body {
            Body::Bytes(b) => serde_json::from_slice::<serde_json::Value>(b).ok()?["session"].as_str().map(str::to_string),
            _ => None,
        })
        .filter(|s| s.starts_with(crate::plan::SESSION_PREFIX))
        .collect();
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdicts() {
        assert!(verdict(&Expect::All(vec![400]), &[(400, true), (400, true)]).is_ok());
        assert!(verdict(&Expect::All(vec![400]), &[(400, true), (200, true)]).is_err());
        let limit = Expect::Limit { ok: 200, at_most: 2, slack: 0, then: 429 };
        assert!(verdict(&limit, &[(200, true), (200, true), (429, true)]).is_ok());
        assert!(verdict(&limit, &[(200, true), (200, true), (200, true)]).is_err());
        assert!(verdict(&limit, &[(200, true), (500, true)]).is_err());
        let edge = Expect::Edge { through: 2 };
        assert!(verdict(&edge, &[(400, true), (429, false)]).is_ok());
        assert!(verdict(&edge, &[(400, true), (400, true)]).is_err());
        assert!(verdict(&edge, &[(400, true), (400, true), (400, true), (429, false)]).is_err());
    }

    #[test]
    fn the_cases_write_only_sessions_of_ours_and_few_requests() {
        let cases = cases(7);
        let requests: usize = cases.iter().map(|c| c.requests.len()).sum();
        assert!(requests < 600, "{requests}: a few hundred, no more");
        let sessions = sessions(&cases);
        assert!(!sessions.is_empty());
        assert!(sessions.iter().all(|s| s.starts_with("10adbeef0007") && s.len() == 16), "{sessions:?}");
    }
}
