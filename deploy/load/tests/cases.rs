//! The load test's hostile cases (src/cases.rs) against the Worker's
//! script itself, in Chrome with stand-ins for its bindings as
//! //deploy:worker_test has them: every case but the edge's holds, the
//! bucket is written only for what was kept, and no answer takes the
//! script more than `MOST_BLOCKS` of work, which the Free plan's 10 ms of
//! CPU holds many times over. What `load abuse` checks of the live site,
//! without the network or the edge.

use std::io;

use base64::Engine;
use browser::Chrome;
use load::cases::{self, verdict};
use load::plan::Body;
use serde_json::{Value, json};

/// The most blocks of the script (a function's body, a branch, a turn of
/// a loop) that V8 may run for one answer. A count and not a time: it is
/// the same on a busy machine. At this many a block would have to take
/// 100 us to use the Free plan's 10 ms of CPU. What V8 does inside a call
/// of its own, such as `JSON.parse`, is not counted: a body of at most
/// `MAX_BYTES` bounds that.
const MOST_BLOCKS: u64 = 100;

/// Gives the page `ask`, which has the script answer a request, and
/// `puts`, how often the bucket was written.
const HARNESS: &str = r#"
(async () => {
  const worker = await import(SCRIPT);
  const objects = new Map();
  let puts = 0;
  const limiter = (n) => { const counts = new Map(); return { limit: async ({ key }) => {
    const c = (counts.get(key) ?? 0) + 1; counts.set(key, c); return { success: c <= n }; } }; };
  const env = {
    BUILD: "b1",
    HEADERS: JSON.stringify([["X-Ezfs-Build", "b1"]]),
    ASSETS: { fetch: async (r) => new Response("asset " + new URL(r.url).pathname) },
    TELEMETRY: {
      put: async (k, v) => { puts++; objects.set(k, v); },
      list: async ({ prefix, delimiter, limit }) => {
        const keys = [...objects.keys()].filter((k) => k.startsWith(prefix));
        if (!delimiter) return { objects: keys.slice(0, limit).map((key) => ({ key })), delimitedPrefixes: [], truncated: false };
        const found = new Set(keys.map((k) => k.slice(0, k.indexOf(delimiter, prefix.length) + 1)));
        return { objects: [], delimitedPrefixes: [...found], truncated: false };
      },
    },
    RECORDS: limiter(300),
    SESSIONS: limiter(6),
  };
  const bytes = (b64) => Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
  globalThis.ask = async (r) => {
    const headers = new Headers(r.headers);
    headers.set("cf-connecting-ip", "192.0.2.1");
    const init = { method: r.method, headers };
    if (r.body !== null) {
      const body = bytes(r.body);
      if (r.streamed) {
        init.body = new ReadableStream({ start(k) { for (let i = 0; i < body.length; i += 65536) k.enqueue(body.slice(i, i + 65536)); k.close(); } });
        init.duplex = "half";
      } else {
        init.body = body;
      }
    }
    const response = await worker.default.fetch(new Request("https://ezfs.fly" + r.path, init), env);
    await response.text();
    return [response.status, response.headers.has("x-ezfs-build")];
  };
  globalThis.puts = () => puts;
})()
"#;

/// The blocks of the script at `url` that V8 ran since the last call.
fn blocks_run(chrome: &mut Chrome, url: &str) -> io::Result<u64> {
    let coverage = chrome.devtools("Profiler.takePreciseCoverage", json!({}))?;
    let scripts = coverage["result"].as_array().expect("the scripts that ran");
    let ranges = scripts
        .iter()
        .filter(|s| s["url"] == url)
        .flat_map(|s| s["functions"].as_array().expect("a script's functions"))
        .flat_map(|f| f["ranges"].as_array().expect("a function's blocks"));
    Ok(ranges.map(|r| r["count"].as_u64().expect("a count")).sum())
}

#[test]
fn the_hostile_cases_hold_against_the_script() -> io::Result<()> {
    let script = std::fs::read(std::env::var("WORKER").expect("WORKER is set by the build"))?;
    let url = format!("data:text/javascript;base64,{}", base64::engine::general_purpose::STANDARD.encode(script));
    let all = cases::cases(1);
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let mut chrome = Chrome::launch(320, 240)?;
    chrome.open("about:blank")?;
    // Before the script is compiled: V8 counts blocks only from then on.
    chrome.devtools("Profiler.enable", json!({}))?;
    chrome.devtools("Profiler.startPreciseCoverage", json!({"callCount": true, "detailed": true}))?;
    chrome.evaluate(&HARNESS.replace("SCRIPT", &format!("{url:?}")))?;
    blocks_run(&mut chrome, &url)?;
    let mut kept = 0;
    let mut failed = vec![];
    for case in all.iter().filter(|c| !c.edge) {
        let mut answers: Vec<(u16, bool)> = vec![];
        let mut most = 0;
        for r in &case.requests {
            let (body, streamed) = match &r.body {
                Body::None => (Value::Null, false),
                Body::Bytes(b) => (b64(b).into(), false),
                Body::Streamed(b) => (b64(b).into(), true),
            };
            let request = json!({"method": r.method, "path": r.path, "headers": r.headers, "body": body, "streamed": streamed});
            let answer = chrome.evaluate(&format!("ask({request})"))?;
            answers.push((answer[0].as_u64().unwrap() as u16, answer[1].as_bool().unwrap()));
            let blocks = blocks_run(&mut chrome, &url)?;
            assert!(blocks > 0, "{}: V8 counted nothing of the script", case.name);
            most = most.max(blocks);
        }
        let mut statuses = std::collections::BTreeMap::<u16, usize>::new();
        for (status, _) in &answers {
            *statuses.entry(*status).or_default() += 1;
        }
        println!("{:<20} {:>4} answers, at most {most} blocks each: {statuses:?}", case.name, answers.len());
        if let Err(e) = verdict(&case.expect, &answers) {
            failed.push(format!("{}: {e}", case.name));
        }
        assert!(answers.iter().all(|a| a.1), "{}: every answer is the site's, with its headers", case.name);
        assert!(most <= MOST_BLOCKS, "{}: {most} blocks of the script for an answer, over {MOST_BLOCKS}", case.name);
        kept += statuses.get(&200).copied().unwrap_or(0);
    }
    assert!(failed.is_empty(), "{failed:#?}");
    assert_eq!(chrome.evaluate("puts()")?.as_u64().unwrap() as usize, kept, "a write for each record kept, and none for a refusal");
    Ok(())
}
