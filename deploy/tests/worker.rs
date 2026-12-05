//! The Worker's script (deploy/worker/worker.js) in Chrome, whose
//! `Request`, `Response` and streams are the web's, as the Workers
//! runtime's are; its bindings stood in for by a few lines each (R2 by
//! a map, the rate limits by counts). A hostile client's floods,
//! oversized bodies and many sessions; what is not a record; a record of
//! a session that never began; the build's code asked for by another
//! build; and the site's headers on every answer.

use std::io;

use base64::Engine;
use browser::Chrome;
use serde_json::Value;

const HARNESS: &str = r#"
(async () => {
  const worker = await import(SCRIPT);
  const objects = new Map();
  let lists = 0;
  const limiter = (n) => { const counts = new Map(); return { limit: async ({ key }) => {
    const c = (counts.get(key) ?? 0) + 1; counts.set(key, c); return { success: c <= n }; } }; };
  const env = {
    BUILD: "b1",
    HEADERS: JSON.stringify([["X-Ezfs-Build", "b1"], ["Content-Security-Policy", "default-src 'none'"]]),
    ASSETS: { fetch: async (r) => new Response("asset " + new URL(r.url).pathname) },
    TELEMETRY: {
      put: async (k, v) => { objects.set(k, v); },
      head: async (k) => objects.has(k) ? {} : null,
      list: async ({ prefix, delimiter, limit }) => {
        lists++;
        const keys = [...objects.keys()].filter((k) => k.startsWith(prefix));
        if (!delimiter) return { objects: keys.slice(0, limit).map((key) => ({ key })), delimitedPrefixes: [], truncated: false };
        const found = new Set(keys.map((k) => k.slice(0, k.indexOf(delimiter, prefix.length) + 1)));
        return { objects: [], delimitedPrefixes: [...found], truncated: false };
      },
    },
    RECORDS: limiter(300),
    SESSIONS: limiter(6),
  };
  const ask = async (path, init = {}, ip = "192.0.2.1") => {
    const headers = new Headers(init.headers ?? {});
    headers.set("cf-connecting-ip", ip);
    const r = await worker.default.fetch(new Request("https://ezfs.fly" + path, { ...init, headers }), env);
    return { status: r.status, text: await r.text(), build: r.headers.get("x-ezfs-build"), csp: r.headers.get("content-security-policy") };
  };
  const session = (n) => n.toString(16).padStart(16, "0");
  const record = (s, n, extra = {}) => JSON.stringify({ format: 1, session: s, started: 1795958495123, n, time: 0, kind: n ? "second" : "boot", ...extra });
  const post = (body, ip) => ask("/telemetry", { method: "POST", body }, ip);
  const out = {};
  out.code = await ask("/app/app/app.js?build=b1");
  out.stale = await ask("/app/app/app.js?build=b0");
  out.plain = await ask("/");
  out.get = await ask("/telemetry");
  out.first = await post(record(session(1), 0));
  out.second = await post(record(session(1), 1));
  out.kept = [...objects.keys()];
  // A session's records after its first find it began without a list
  // of the bucket (R2 Class A), once this isolate has kept one of it.
  const before = lists;
  for (let n = 2; n < 12; n++) await post(record(session(1), n));
  out.listed = lists - before;
  for (let n = 2; n < 12; n++) objects.delete(`t/${session(1)}/${String(n).padStart(8, "0")}`);
  out.large = await post("x".repeat(256 * 1024 + 1));
  out.notJson = await post("{");
  out.format = await post(record(session(1), 2, { format: 2 }));
  out.name = await post(record("ABC", 2));
  out.full = await post(record(session(1), worker.MAX_RECORDS));
  out.kind = await post(record(session(1), 3, { kind: "other" }));
  out.stranger = await post(record(session(99999), worker.EARLY));
  out.early = await post(record(session(99998), 3));
  // A flood from one address.
  let flood = [];
  for (let n = 0; n < 302; n++) flood.push((await post(record(session(1), 10 + n), "192.0.2.2")).status);
  out.flood = flood;
  // Sessions from one address.
  let mine = [];
  for (let n = 0; n < 8; n++) mine.push((await post(record(session(1000 + n), 0), "192.0.2.3")).status);
  out.mine = mine;
  // Sessions from many addresses, to the cap.
  let many = [];
  for (let n = 0; n < worker.MAX_SESSIONS + 2; n++) many.push((await post(record(session(5000 + n), 0), `198.51.100.${n % 250}-${n}`)).status);
  out.many = many;
  out.sessions = new Set([...objects.keys()].map((k) => k.split("/")[1])).size;
  out.max = worker.MAX_SESSIONS;
  return out;
})()
"#;

#[test]
fn the_worker_keeps_records_refuses_the_rest_and_heads_every_answer() -> io::Result<()> {
    let script = std::fs::read(std::env::var("WORKER").expect("WORKER is set by the build"))?;
    let url = format!("data:text/javascript;base64,{}", base64::engine::general_purpose::STANDARD.encode(script));
    let mut chrome = Chrome::launch(320, 240, browser::Renderer::of_test()?)?;
    chrome.open("about:blank")?;
    let out: Value = chrome.evaluate(&HARNESS.replace("SCRIPT", &format!("{url:?}")))?;
    let status = |name: &str| out[name]["status"].as_u64().unwrap_or(0);
    println!("{out:#}");

    assert_eq!((status("code"), out["code"]["text"].as_str()), (200, Some("asset /app/app/app.js")));
    assert_eq!(status("stale"), 409);
    for answer in ["code", "stale", "plain", "first", "large"] {
        assert_eq!(out[answer]["build"], "b1", "{answer} names the build");
        assert_eq!(out[answer]["csp"], "default-src 'none'", "{answer} has the policy");
    }
    assert_eq!(status("get"), 405);
    assert_eq!((status("first"), status("second")), (200, 200));
    let s = "0000000000000001";
    assert_eq!(out["kept"], serde_json::json!([format!("t/{s}/00000000"), format!("t/{s}/00000001")]));
    assert_eq!(out["listed"], 0, "a session this isolate kept a record of is not looked for in the bucket");
    assert_eq!(status("large"), 413);
    assert_eq!(status("notJson"), 400);
    assert_eq!(status("format"), 400);
    assert_eq!(status("name"), 400);
    assert_eq!(status("full"), 400, "{}", out["full"]["text"]);
    assert_eq!(status("kind"), 400);
    assert_eq!(status("stranger"), 404, "a session that never began");
    assert_eq!(status("early"), 200, "a session's first records may come before its first");

    let flood: Vec<u64> = out["flood"].as_array().unwrap().iter().map(|s| s.as_u64().unwrap()).collect();
    assert!(flood[..300].iter().all(|&s| s == 200), "{flood:?}");
    assert_eq!(&flood[300..], [429, 429]);
    let mine: Vec<u64> = out["mine"].as_array().unwrap().iter().map(|s| s.as_u64().unwrap()).collect();
    assert_eq!(mine, [200, 200, 200, 200, 200, 200, 429, 429], "sessions a minute from one address");
    let many: Vec<u64> = out["many"].as_array().unwrap().iter().map(|s| s.as_u64().unwrap()).collect();
    assert!(many.iter().all(|&s| s == 200 || s == 503), "{many:?}");
    assert_eq!(*many.last().unwrap(), 503, "telemetry is full");
    assert_eq!(out["sessions"], out["max"], "no more sessions than the cap");
    Ok(())
}
