// The public site's Worker (deploy/README.md). Everything the page asks
// for by name is a static asset, served without this script, but for
// what it runs first for (`RUN_FIRST` in deploy/src/main.rs):
//
// - `POST /telemetry`, a page's telemetry, kept in R2 (`telemetry`);
// - the page's code and the sound's, asked for by the build they are of
//   (`?build=<id>`): answered only if that is the build served, and
//   otherwise 409, as //server answers, so that a page left open across
//   a release reloads rather than run one build's code with another's
//   files (README, "One build at a time").
//
// Its bindings: ASSETS, the static assets; BUILD, the build served;
// HEADERS, the headers every answer has (JSON pairs: `_headers` reaches
// only what the assets answer themselves); TELEMETRY, the R2 bucket;
// RECORDS and SESSIONS, rate limits by the client's address.

// A record is at most what the page sends (`telemetry::MAX_BYTES`).
export const MAX_BYTES = 256 * 1024;
// A session's records: four hours at one a second, and its start's
// stages. `n` counts them from 0 (`telemetry::Record`).
export const MAX_RECORDS = 16384;
// The most sessions kept at once; the bucket's lifecycle rule removes
// a session's records 30 days after they came, and pulling them
// (`//deploy -- pull-telemetry`) removes them at once.
export const MAX_SESSIONS = 200;
// The first records of a session may come before its first: the stages
// of the start are sent close together, and beacons can pass each
// other. After these, a record of a session that never began is refused.
export const EARLY = 64;
// `telemetry::FORMAT`.
export const FORMAT = 1;
// Sessions this isolate has kept a record of, at most `REMEMBERED`:
// a session's next record needs no list of the bucket (an R2 Class A
// operation, as dear as the put) to find that it began. An isolate
// serves many requests and lives for minutes or more, so a session's
// record a second mostly finds its session here; one that does not is
// looked up as before. A session pulled meanwhile (`pull-telemetry`
// removes its records) goes on being kept, as it began here.
export const REMEMBERED = 4096;
const seen = new Set();
const KINDS = ["boot", "stage", "start", "second", "end"];

function headed(response, env) {
  const out = new Response(response.body, response);
  for (const [name, value] of JSON.parse(env.HEADERS)) {
    if (!out.headers.has(name)) out.headers.set(name, value);
  }
  return out;
}

function said(status, text) {
  return new Response(text, { status, headers: { "content-type": "text/plain; charset=utf-8", "cache-control": "no-store" } });
}

// The body, unless it is larger than `limit`: read no further than that.
async function bounded(request, limit) {
  const length = Number(request.headers.get("content-length") ?? "0");
  if (length > limit) return null;
  if (!request.body) return new Uint8Array();
  const reader = request.body.getReader();
  const parts = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > limit) {
      await reader.cancel();
      return null;
    }
    parts.push(value);
  }
  const body = new Uint8Array(size);
  let at = 0;
  for (const part of parts) {
    body.set(part, at);
    at += part.byteLength;
  }
  return body;
}

// Why a record is not one, or null: the checks of `telemetry::Record::from_json`
// the bucket's keys depend on. The reader (`pull-telemetry`) parses each
// in full and drops what does not.
export function invalid(record) {
  if (typeof record !== "object" || record === null || Array.isArray(record)) return "not a record";
  if (record.format !== FORMAT) return `format ${record.format}, not ${FORMAT}`;
  if (typeof record.session !== "string" || !/^[0-9a-f]{16}$/.test(record.session)) return "not a session's name";
  if (typeof record.started !== "number" || !Number.isFinite(record.started) || record.started < 0) return "started";
  if (!Number.isSafeInteger(record.n) || record.n < 0) return "n";
  if (record.n >= MAX_RECORDS) return "the session is full";
  if (!KINDS.includes(record.kind)) return "kind";
  return null;
}

export function key(record) {
  return `t/${record.session}/${String(record.n).padStart(8, "0")}`;
}

// How many sessions the bucket holds, up to `limit`.
async function sessions(bucket, limit) {
  let count = 0;
  let cursor;
  do {
    const listed = await bucket.list({ prefix: "t/", delimiter: "/", cursor, limit: 1000 });
    count += listed.delimitedPrefixes.length;
    cursor = listed.truncated ? listed.cursor : undefined;
  } while (cursor && count < limit);
  return count;
}

export async function telemetry(request, env) {
  if (request.method !== "POST") return said(405, "POST a record");
  // Behind Cloudflare the client's address is this header, set by
  // Cloudflare itself; a client's own is replaced.
  const client = request.headers.get("cf-connecting-ip") ?? "unknown";
  if (!(await env.RECORDS.limit({ key: client })).success) return said(429, "too many records");
  const body = await bounded(request, MAX_BYTES);
  if (body === null) return said(413, `a record is at most ${MAX_BYTES} bytes`);
  let record;
  try {
    record = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(body));
  } catch {
    return said(400, "not JSON");
  }
  const why = invalid(record);
  if (why) return said(400, why);
  // A record of a session the bucket has none of yet begins one: its
  // first, or one of its first that came before it. Sessions are limited
  // by address and in all.
  const known = record.n > 0 && (seen.has(record.session) || (await env.TELEMETRY.list({ prefix: `t/${record.session}/`, limit: 1 })).objects.length > 0);
  if (!known) {
    if (record.n >= EARLY) return said(404, "no such session");
    if (!(await env.SESSIONS.limit({ key: client })).success) return said(429, "too many sessions");
    if ((await sessions(env.TELEMETRY, MAX_SESSIONS)) >= MAX_SESSIONS) return said(503, "telemetry is full");
  }
  await env.TELEMETRY.put(key(record), body, { httpMetadata: { contentType: "application/json" } });
  if (seen.size >= REMEMBERED) seen.clear();
  seen.add(record.session);
  return said(200, "kept");
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === "/telemetry") return headed(await telemetry(request, env), env);
    const asked = url.searchParams.get("build");
    if (asked !== null && asked !== env.BUILD) {
      return headed(said(409, `build ${asked} is not served; build ${env.BUILD} is`), env);
    }
    return headed(await env.ASSETS.fetch(request), env);
  },
};
