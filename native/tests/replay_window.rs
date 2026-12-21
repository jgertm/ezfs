//! Replays a window of a session record with no window, on the GPU
//! worker or on SwiftShader: `deck/flights/replay.py` cuts the record to
//! `native/replays/window/` and gives the program's other arguments in
//! `REPLAY_ARGS`, a JSON list. The stills, the clip, `frames.csv` and
//! `replay.json` are the test's outputs. Manual: it is a tool, run on
//! request, and its data is the cut record.

#[path = "launch.rs"]
#[allow(dead_code)]
mod launch;

#[test]
fn replay_the_window() {
    let record = std::fs::canonicalize("native/replays/window").expect("a record cut by deck/flights/replay.py");
    let window: serde_json::Value = serde_json::from_slice(&std::fs::read(record.join("window.json")).expect("window.json")).unwrap();
    let extra: Vec<String> = serde_json::from_str(&std::env::var("REPLAY_ARGS").unwrap_or_else(|_| "[]".into())).expect("REPLAY_ARGS: a JSON list of arguments");
    let out = launch::outputs();
    let (from, to) = (window["from"].as_f64().unwrap().to_string(), window["to"].as_f64().unwrap().to_string());
    let mut args = vec!["--headless", "--replay", record.to_str().unwrap(), "--from", &from, "--to", &to, "--out", out.to_str().unwrap(), "--timeout", "600"];
    args.extend(extra.iter().map(String::as_str));
    println!("{}", launch::run(&args));
}
