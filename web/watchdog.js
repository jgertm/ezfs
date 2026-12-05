// The page's watchdog (app/src/beacon.rs, `watch`): a dedicated worker,
// so that it runs when the page's own thread does not. With telemetry,
// the page sends it a beat at most every half second while its frames
// run: the session, the record number it is at, its clock, and what it
// is doing. When no beat has come for HUNG_MS it posts a record of its
// own, a stage `hung` begun, saying since when and what the page was
// doing; and when beats come again, the stage ended. A page whose
// thread is blocked (on a hung GPU process, an iPhone's Safari,
// 2026-12-05) can say nothing itself, not even its seconds.
//
// Its records take numbers counted down from the last a session may
// have (`telemetry` in deploy/worker/worker.js, MAX_RECORDS), so that
// they never take one the page's own records will. It also tells the
// page, which says so on screen if it can.

const HUNG_MS = 5000;
const MAX_RECORDS = 16384;

let beat = null; // {session, started, n, time, doing}, and `at`, this worker's clock
let hung = false;
let mine = 0;

function post(name, phase, ms, detail) {
  if (!beat) return;
  mine += 1;
  const record = {
    format: 1,
    session: beat.session,
    started: beat.started,
    n: MAX_RECORDS - mine,
    time: beat.time + (performance.now() - beat.at),
    kind: "stage",
    name,
    phase,
    ms,
    detail,
    adapter: null,
  };
  // A worker lives on while the page's thread is blocked: no keepalive,
  // which not every browser takes in a worker.
  fetch("/telemetry", { method: "POST", body: JSON.stringify(record) }).catch(() => {});
}

self.onmessage = (event) => {
  const was = beat;
  beat = { ...event.data, at: performance.now() };
  // Its first word, so that a session says the watchdog listens.
  if (!was) post("watchdog", "ended", null, `listening, the page doing: ${beat.doing}`);
  if (hung && was) {
    hung = false;
    post("hung", "ended", beat.at - was.at, `beats again, doing: ${beat.doing}`);
    self.postMessage({ hung: false });
  }
};

setInterval(() => {
  if (!beat || hung) return;
  const quiet = performance.now() - beat.at;
  if (quiet >= HUNG_MS) {
    hung = true;
    post("hung", "began", null, `no beat from the page for ${(quiet / 1000).toFixed(1)} s; it was at record ${beat.n}, doing: ${beat.doing}`);
    self.postMessage({ hung: true, seconds: quiet / 1000, doing: beat.doing });
  }
}, 1000);
