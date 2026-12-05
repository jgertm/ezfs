//! The load test's hostile cases (src/cases.rs) against the Worker's
//! script itself, in Chrome with stand-ins for its bindings as
//! //deploy:worker_test has them: every case but the edge's holds, the
//! bucket is written only for what was kept, and each answer's time in
//! the script is far under the Free plan's 10 ms of CPU. What `load
//! abuse` checks of the live site, without the network or the edge.

use std::io;

use base64::Engine;
use browser::Chrome;
use load::cases::{self, verdict};
use load::plan::Body;
use serde_json::{Value, json};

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
  const out = [];
  for (const c of CASES) {
    const answers = [];
    for (const r of c.requests) {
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
      const t0 = performance.now();
      const response = await worker.default.fetch(new Request("https://ezfs.fly" + r.path, init), env);
      const text = await response.text();
      answers.push([response.status, response.headers.has("x-ezfs-build"), performance.now() - t0, text]);
    }
    out.push({ name: c.name, answers });
  }
  return { cases: out, puts, objects: objects.size };
})()
"#;

#[test]
fn the_hostile_cases_hold_against_the_script() -> io::Result<()> {
    let script = std::fs::read(std::env::var("WORKER").expect("WORKER is set by the build"))?;
    let url = format!("data:text/javascript;base64,{}", base64::engine::general_purpose::STANDARD.encode(script));
    let all = cases::cases(1);
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let plain: Vec<Value> = all
        .iter()
        .filter(|c| !c.edge)
        .map(|c| {
            json!({"name": c.name, "requests": c.requests.iter().map(|r| {
                let (body, streamed) = match &r.body {
                    Body::None => (Value::Null, false),
                    Body::Bytes(b) => (b64(b).into(), false),
                    Body::Streamed(b) => (b64(b).into(), true),
                };
                json!({"method": r.method, "path": r.path, "headers": r.headers, "body": body, "streamed": streamed})
            }).collect::<Vec<_>>()})
        })
        .collect();
    let mut chrome = Chrome::launch(320, 240, browser::Renderer::of_test()?)?;
    chrome.open("about:blank")?;
    let out: Value = chrome.evaluate(&HARNESS.replace("SCRIPT", &format!("{url:?}")).replace("CASES", &Value::Array(plain).to_string()))?;
    let mut kept = 0;
    let mut failed = vec![];
    for (case, got) in all.iter().filter(|c| !c.edge).zip(out["cases"].as_array().unwrap()) {
        let answers: Vec<(u16, bool)> = got["answers"].as_array().unwrap().iter().map(|a| (a[0].as_u64().unwrap() as u16, a[1].as_bool().unwrap())).collect();
        let ms: Vec<f64> = got["answers"].as_array().unwrap().iter().map(|a| a[2].as_f64().unwrap()).collect();
        let worst = ms.iter().cloned().fold(0.0, f64::max);
        let statuses: Vec<u16> = answers.iter().map(|a| a.0).collect();
        println!("{:<20} {:>4} answers, at most {worst:.2} ms each: {:?}", case.name, answers.len(), statuses.iter().fold(std::collections::BTreeMap::<u16, usize>::new(), |mut m, s| { *m.entry(*s).or_default() += 1; m }));
        if let Err(e) = verdict(&case.expect, &answers) {
            failed.push(format!("{}: {e}", case.name));
        }
        assert!(answers.iter().all(|a| a.1), "{}: every answer is the site's, with its headers", case.name);
        assert!(worst < 10.0, "{}: {worst} ms in the script, near the Free plan's 10 ms of CPU", case.name);
        kept += statuses.iter().filter(|s| **s == 200).count();
    }
    assert!(failed.is_empty(), "{failed:#?}");
    assert_eq!(out["puts"].as_u64().unwrap() as usize, kept, "a write for each record kept, and none for a refusal");
    Ok(())
}
