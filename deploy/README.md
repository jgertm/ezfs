# ezfs on Cloudflare

The public site, `https://ezfs.fly`: single-player, open to anyone,
phones included. Everything is on Cloudflare; this machine keeps
`//server` for development and tests only. The source stays private:
only the built site goes up.

    bazelisk run //deploy -- publish --dry-run   # everything but the remote calls
    bazelisk run //deploy -- check-token         # what the API token may do
    bazelisk run //deploy -- publish             # the release, live, checked, tagged web-deployed
    bazelisk run //deploy -- rollback            # the deployment before, live again
    bazelisk run //deploy -- pull-telemetry      # sessions into ~/.local/state/ezfs/telemetry

Prices and limits below are Cloudflare's documentation as read on
2026-12-05 (sources at the end).

## What goes where

What one player pulls, measured (`//deploy:fetches_test`, manual, on
the GPU worker, 2026-12-05): the optimised page from `//server:opt`
over loopback, in the air at 3,000 ft over Palo Alto, carried north-west
at 107 kt for ten minutes (30 km, towards San Francisco's airport), the
page choosing its own fidelity; every fetch from the browser's resource
timings. "Wire" is as `//server` sent it (text and wasm gzipped at its
fastest level; the data is compressed in its files).

| | Fetches | by digest | Wire | Uncompressed |
|---|---|---|---|---|
| First load, desktop 1280×720 | 918 | 898 | 57.7 MB | 82.3 MB |
| … then ten minutes of flight | +897 | all | +27.0 MB | +42.8 MB |
| First load, phone 844×390 ×3 | 931 | 911 | 57.9 MB | 82.4 MB |
| … then ten minutes of flight | +1,075 | all | +38.4 MB | +57.2 MB |

Only 20 distinct files are asked for by name; everything else (tiles,
index pages, meshes) by digest. Half the first load's bytes are four
files asked for by name: the clouds' noise (8.9 MB on the wire), the
waves' tiles (7.1), the landmarks' list (4.3; 20.6 MB uncompressed,
near the 25 MiB a static asset may be) and the geoid (3.9); the code is
2.2 MB.

**A new player** pulls about **58 MB** before the first picture, and
**3 to 4 MB a minute** flying over new ground: an hour's straight flight
at a light aircraft's speed comes to about 7,000 requests and 220 to
290 MB. On a phone connection of 10 Mbit/s the first load is about 50 s
of transfer; at 50 Mbit/s 10 s. Flying back over ground already seen
costs nothing: the browser keeps what it fetched by digest for good.

The site as released (`//deploy:release`): 309,640 files, 2.3 GB
(terrain 1.3 GB in 56,000 tiles, buildings 191 MB in 208,000, landmarks'
meshes 275 MB in 20,000, roads 237 MB, the land's colour 137 MB, bridges
45 MB), of which 201 files, 57 MB, are asked for by name. The largest
file is 20.6 MB (`landmarks.json`); nothing comes near the cache's
512 MB.

Cloudflare's limits that decide it: Workers static assets, at most
20,000 files a version on the Free plan and 100,000 on the Paid, 25 MiB
each, requests free and unlimited; Workers requests, 100,000 a day free,
then $5 a month with 10 million and $0.30 a million more; R2, 10 GB
stored, 1 million writes (Class A) and 10 million reads (Class B) a
month free, then $0.015 a GB-month, $4.50 and $0.36 a million, egress
free; the cache, on the Free plan, by extension only unless a cache
rule says otherwise, files to 512 MB.

**Decision: (b), with the page's files as the Worker's static assets.**

- `ezfs.fly`: one Worker, `ezfs`, with static assets: the page, its
  code built with `-c opt`, the shaders, the indexes, the aircraft, the
  small data, every file the page asks for by name (201 files,
  57 MB). Static asset requests are free and unlimited, on
  every plan; the Worker's script runs only for `/telemetry` and for the
  page's code asked for by build (`/app/*`, `/web/*`, `/sound/*`:
  about six requests a page load), so a page load costs about six
  Worker requests, and a flight none.
- `data.ezfs.fly`: an R2 bucket, `ezfs-data`, on its custom domain,
  behind Cloudflare's cache: every file of the site, the tars' included,
  as an object named by its digest, `<first 16 hex of SHA-256>/<path>`
  (309,640 objects, 2.3 GB). The page asks for a file it
  names by digest (`path?v=<digest>`: a tile, a page of an index, a
  mesh) at `https://data.ezfs.fly/<digest>/<path>`
  (`app/src/assets.rs`, `address`), and for anything else at its own
  origin, as before. The page learns the data origin from
  `<meta name="ezfs-data">`, which the release fills in
  (`data_origin` of `//deploy:release`); empty, as `//server` serves
  it, nothing changes.

Why:

- **Not (a)**, one Worker reading R2 by binding: every data request
  would run the Worker (and Workers' cache-served requests are billed
  too), about 7,000 requests a player-hour. Over the Free plan's
  100,000 a day at about 14 player-hours a day, and on the
  Paid plan $0.30 a million beyond 10 million a month.
- **Not all of it as static assets**: a Worker version holds at most
  20,000 files on the Free plan and 100,000 on the Paid, 25 MiB each.
  The site is 309,640 files, and keeping the last builds' files
  for pages still open would need several times that.
- **Not (c)**, the tars in R2 read by range: the terrain's tars are
  larger than the Free plan's 512 MB cacheable size, so every range
  would be an R2 read, uncached; and Workers' static assets answer a
  range with the whole file. Loose objects cache like any file.
- **(b)** keeps the page's code as it was but for one function, serves
  the data from the edge cache with no Worker, costs nothing at these
  sizes, and its objects, named by their bytes, let the builds before
  keep working while a new one goes up (below).

Cross-origin data is plain CORS: the bucket allows `GET` and `HEAD`
from `https://ezfs.fly`. The page's code, its wasm and the sound's
worklet stay on the page's own origin, so nothing about how wasm or
worklets are loaded changes. No cross-origin isolation is asked for
(the page shares no memory between threads), so the objects need no
`Cross-Origin-Resource-Policy`.

### Cost

Player-hours a day, a player-hour taken as one load and an hour's
straight flight (7,000 fetches, 250 MB): an upper bound, since players
start in the same place and fly over the same ground.

| | 10 a day | 100 a day | 1,000 a day |
|---|---|---|---|
| Worker requests (about 6 a page load) | 60 | 600 | 6,000 a day: free to about 16,000 page loads a day |
| Bytes served | 2.5 GB | 25 GB | 250 GB a day: no egress charge on Workers or R2 |
| R2 reads (Class B), cache misses only | | | at most the objects × the cache tiers missed: under 1 million a month with Smart Tiered Cache; with no cache at all the free 10 million a month would last about 47 player-hours a day |
| R2 storage | 2.3 GB a build; three kept, sharing what did not change: under 10 GB | | |
| R2 writes (Class A), per release | the objects that changed; the first release 310,000, under the free million a month | | |
| **(b), this design** | **$0** | **$0** | **$0** a month |
| (a), every data request a Worker request | $0 (70,000 a day) | $8 a month (21 million) | $65 a month (210 million) |

The free tiers end at: about 16,000 page loads a day (the Worker's
100,000 requests, then 429s until midnight UTC unless the account is on
Workers Paid, $5 a month); four releases' data kept (10 GB, then $0.015
a GB-month, a few cents); 10 million cache misses a month on the data;
three full uploads of the data a month (a release uploads only what
changed). Telemetry, opt-in, adds a Worker request and two R2 Class A
operations (a list and a write; one with the isolate's memory of
sessions) a second for each session that sends it ("Load testing"). R2 needs a payment method on the
account even inside the free tier.

### Builds side by side

A deployment replaces the Worker's version, all its assets at once,
atomically. A page loaded before it goes on asking for files by digest
at the data origin, which keeps every object the last `--keep` builds
(default 3) name: objects are added before the Worker changes and
removed only after, and only those no kept build names. When that page
next asks for something by name, the header `X-Ezfs-Build` is the
new build's, and it reloads into it (README, "One build at a time");
its code asked for by its own build is refused with 409 by the Worker,
as `//server` refuses it. A roll back makes the previous Worker version
live again; its objects are still there.

## What `//server` did, and who does it now

| `//server` | Public site |
|---|---|
| Files from the site's directory | Workers static assets |
| Files from the tars | R2 objects by digest, on `data.ezfs.fly` |
| `?build=` of another build: 409 | the Worker (`worker/worker.js`) |
| `X-Ezfs-Build` on every file | `_headers` for the assets; the Worker on what it answers; not on objects (the page never compares a file it asks for by digest) |
| `no-cache` and an ETag for what is asked for by name | `_headers` `Cache-Control: no-cache`; static assets send ETags |
| `immutable` for `?v=` | objects are put with `Cache-Control: public, max-age=31536000, immutable` |
| Compressing text and wasm (gzip) | Cloudflare compresses what it serves (`application/wasm` is on its list; zstd or Brotli to browsers that take them). Nothing is stored compressed: the data's tiles are compressed already and are sent as they are. |
| `X-Uncompressed-Length` for the loading bar | `_headers`, for `app_bg.wasm` |
| `/telemetry` | the Worker, into R2 (below) |
| `/bench` | left out of the public site |
| Content types by extension | the same table (`site::content_type`), stored with each object; static assets type by extension |

Headers every page file has (`release::headers`): `Cache-Control:
no-cache`, `X-Ezfs-Build`, `X-Content-Type-Options: nosniff`,
`Referrer-Policy: no-referrer`, `Cross-Origin-Opener-Policy:
same-origin`, a `Permissions-Policy` refusing camera, microphone,
location, payment, USB, serial, Bluetooth and HID, and this
Content-Security-Policy:

    default-src 'none'; script-src 'self' 'wasm-unsafe-eval' 'sha256-<the page's one inline script>';
    style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' data:;
    connect-src 'self' https://data.ezfs.fly; manifest-src 'self'; worker-src 'self';
    base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'

`'wasm-unsafe-eval'` allows compiling WebAssembly and not `eval`;
`'unsafe-inline'` for styles because the touch controls are placed with
`style` attributes (`app/src/touch.rs`). HSTS is Cloudflare's, for the
zone. `//deploy:served_test` flies the page under it and holds it to
no violation.

## Telemetry

Opt-in as before (`?telemetry` in the address). `POST /telemetry` runs
the Worker, which writes each record to the R2 bucket `ezfs-telemetry`
as `t/<session>/<n>`. The Worker checks what the bucket's keys depend
on (format, the session's name, `started`, `n`, the kind); the full
check, `telemetry::Record::from_json`, is the pulling tool's, which
drops what fails it.

- A record is at most 256 KiB (`telemetry::MAX_BYTES`); the body is
  read no further.
- A session at most 16,384 records (four hours a second).
- At most 200 sessions in the bucket; a new one beyond is refused (503)
  until they are pulled. The bucket's lifecycle rule removes records 30
  days old.
- By the client's address (`CF-Connecting-IP`, which Cloudflare sets):
  300 records and 6 new sessions a minute (Workers' rate limiting
  binding: approximate, per Cloudflare location).
- A record of a session the bucket has none of, beyond the first 64
  (which may pass the first), is refused (404).

Worst case, a client flooding with full-size records from many
addresses fills at most 200 sessions × 16,384 × 256 KiB, and each record
is an R2 write ($4.50 a million beyond the free million a month); the
per-address limits and the WAF rule below bound the rate.

    bazelisk run //deploy -- pull-telemetry          # then: bazelisk run //tools/telemetry -- --last

writes each session as `//server` writes it
(`~/.local/state/ezfs/telemetry/<start>-<session>.jsonl`, the
records in order of `n`, at most 50 MB) and removes what it pulled
(`--keep-remote` to leave it). The Worker is plain JavaScript, tested in
Chrome with stand-ins for its bindings (`//deploy:worker_test`): no
Wrangler, no Miniflare and no Node to pin, and Chrome's `Request`,
`Response` and streams are the web's, as the Workers runtime's are.

## Publishing

`bazelisk run //deploy -- publish` builds `//deploy:release` (the site
as `//server:opt` serves it, laid out: `release.bzl`, `src/release.rs`)
and then:

1. checks the API token's permissions and says which are missing;
2. lists the data bucket and puts only the objects it lacks, with their
   type and `immutable`, and this build's list of objects
   (`_manifests/<time>-<build>.json`);
3. uploads the static assets Cloudflare does not have (its upload
   session answers which), and the script with its bindings: the new
   version is live when this returns;
4. checks the live site against the release: `/`'s build, every asset's
   and every object's bytes (`--check-objects N` for N of them), the
   code refused for another build (409), the policy header, CORS from
   the data origin, telemetry refusing a non-record. Anything wrong
   rolls the Worker back to the version before and fails;
5. removes the objects no kept build names;
6. records the deployment in `~/.local/state/ezfs/deploy/deployments/`
   and tags the commit `web-deployed` (a tree with changes is refused
   without `--allow-dirty`).

`rollback` makes the deployment before the live one live again, checks
`/` says its build, records it and moves the tag. `--dry-run` does all
of it against directories (`~/.local/state/ezfs/deploy/stand-in`):
the bucket's objects, the Worker's versions; it prints the tag it would
make. HTTPS goes through `curl` with the token and signatures on its
standard input, never on a command line; R2 through its S3 API, signed
here (SigV4, `src/sigv4.rs`, tested against AWS's worked example and
RFC 4231). No Cloudflare CLI: the static assets' direct upload and the
script upload are two REST calls each.

### Credentials

Files, never printed, never in the repository:

- `~/.config/ezfs/cloudflare_account_id`
- `~/.config/ezfs/cloudflare_api_token`: an account-owned API
  token (`cfat_…`). Its S3 key pair for R2 is derived from it (access
  key: the token's id; secret: the SHA-256 of the token), so no
  separate R2 keys are kept.

The calls the tool makes, and the permission group each needs (the
API's names; the dashboard says "Edit" where the API says "Write"):

| Call | Permission |
|---|---|
| `GET /accounts/{a}/tokens/verify` | none |
| `GET /accounts/{a}/tokens/{id}` (to check the token's permissions) | Account API Tokens Read (optional: without it, a read each is tried instead) |
| `POST /accounts/{a}/workers/scripts/ezfs/assets-upload-session`, `POST /accounts/{a}/workers/assets/upload`, `PUT /accounts/{a}/workers/scripts/ezfs`, `GET`/`POST …/scripts/ezfs/deployments` | Workers Scripts Write |
| R2 S3 API on `ezfs-data` and `ezfs-telemetry`: ListObjectsV2, PutObject, GetObject, DeleteObject | Workers R2 Storage Write |

## Setting up Cloudflare (once, by hand)

1. **Zone**: dash.cloudflare.com → Add a domain → `ezfs.fly` → Free
   plan. Cloudflare names two nameservers (`<name>.ns.cloudflare.com`);
   set those at Namecheap (Domain List → Manage → Nameservers → Custom
   DNS). The zone is active when Cloudflare sees them.
2. **R2**: Storage & databases → R2 → Purchase R2 / add a subscription.
   Cloudflare asks for a payment method even for the free tier (its
   get-started page: "an R2 subscription"; the checkout asks for a
   card).
3. **Buckets**: create `ezfs-data` and `ezfs-telemetry` (location
   automatic, Standard storage).
   - `ezfs-data` → Settings → Custom Domains → Add `data.ezfs.fly`.
   - `ezfs-data` → Settings → CORS policy:
     `[{"AllowedOrigins": ["https://ezfs.fly"], "AllowedMethods": ["GET", "HEAD"], "AllowedHeaders": [], "MaxAgeSeconds": 86400}]`
   - `ezfs-telemetry` → Settings → Object lifecycle rules → Add: prefix
     `t/`, delete objects after 30 days. No public access, no domain.
4. **API token**: Manage account → Account API Tokens → Create: Account
   permissions *Workers Scripts: Edit*, *Workers R2 Storage: Edit*,
   (optional) *Account API Tokens: Read*; this account only. Save the
   value to `~/.config/ezfs/cloudflare_api_token` (`chmod 600`) and
   the account id (the dashboard's Account home, right column) to
   `cloudflare_account_id`. Then `bazelisk run //deploy -- check-token`.
5. **First publish**: `bazelisk run //deploy -- publish`. It creates
   the Worker `ezfs`.
6. **The Worker's domain**: Workers & Pages → ezfs → Settings → Domains
   & Routes → Add → Custom Domain → `ezfs.fly`. (Apex: the site is the
   domain's only use. Cloudflare makes the DNS record and certificate.)
7. **Cache rule** (zone ezfs.fly → Caching → Cache Rules → Create):
   when *Hostname equals `data.ezfs.fly`* → *Eligible for cache*, Edge
   TTL *use cache-control header if present*, Browser TTL *respect
   origin*. Without it only the extensions on Cloudflare's list are
   cached, and `.ter`, `.lmk`, `.road`, `.brg`, `.page`, `.json` and
   `.wasm` are not on it. No file is near the Free plan's 512 MB.
   Optionally Caching → Tiered Cache → Smart Tiered Cache, which R2's
   documentation recommends: fewer R2 reads on a miss.
8. **Rate limiting rule** (Security → WAF → Rate limiting rules, one on
   the Free plan): *URI Path equals `/telemetry`*, by IP, 100 requests
   per 10 seconds → Block for 10 seconds. A coarse edge limit before the
   Worker's own.
9. **SSL/TLS**: Full (strict) is the default for Workers and R2
   domains; Edge Certificates → Always Use HTTPS on, HSTS on
   (max-age 6 months; include subdomains).
10. **Check afterwards**: `https://ezfs.fly/` loads on a phone;
    `curl -sI https://ezfs.fly/` shows `x-ezfs-build` and the
    policy; `curl -sI -H 'Origin: https://ezfs.fly'
    https://data.ezfs.fly/<a key from release.json>` shows
    `access-control-allow-origin` and, the second time, `cf-cache-status:
    HIT`; the Worker's metrics show requests only for `/telemetry`,
    `/app`, `/web` and `/sound`; R2's metrics show Class B reads only
    for cache misses.

Steps 1–4 and 6–9 are dashboard settings, not in the tool: each is done
once, and a wrong token scope for them is a larger token than
publishing needs.

## Phones

WebGPU on phones, 2026-12-05 (caniuse.com/webgpu; Chrome's Android
requirements from its WebGPU release notes for Chrome 121, not re-read
today):

| Browser | WebGPU |
|---|---|
| Chrome for Android | yes, since 121 (January 2024): Android 12 or later, Qualcomm and ARM GPUs; current 158 |
| Samsung Internet | yes, since 24 |
| Safari on iOS and iPadOS | yes, since 26 (September 2025); 17.4 to 18.x only behind a flag. Every browser on iOS is Safari's engine: Chrome and Firefox on iPhone have it exactly when Safari has |
| Firefox for Android | no: behind a flag (161) |
| Older Android (11 or before), other GPUs | no |

A browser without WebGPU gets the page's one message, centred, in place
of the loading screen: "This browser does not offer WebGPU, which the
simulator needs to draw. A current Chrome, Edge, Safari or Firefox has
it; …" (`render::gpu::NO_WEBGPU`; `//app:no_webgpu_test`). It names
Firefox, which on Android has not shipped it. WebGPU also needs a secure
context, which `https://ezfs.fly` is.

What emulation cannot show (`//deploy:served_test` flies on Chrome with
a phone's screen and touch, on a desktop GPU): a phone's GPU and its
memory, how hot it runs, the frame rate the fidelity settles at (the
user's own phones, with `?telemetry`), iOS Safari's own WebGPU and its
limits, Safari's full-screen and home-screen behaviour, and the time
the 58 MB first load takes on a real connection.

The web manifest names PNG icons of 192 and 512 pixels (made from
`web/icon.svg` at build time, `web/src/icons.rs`), the 512 also as
maskable, and the SVG: Chrome on Android needs the PNGs to install the
page, and keeps an SVG as it was at install.

## Later: the radio (`t3/voice-atc-design`)

`/atc` over a WebSocket needs a live process. It fits as a Durable
Object behind the same Worker (a route `run_worker_first` adds,
`/atc`), keeping the site one origin and its CSP's `connect-src 'self'`
covering `wss:` to itself; or as this machine behind a Cloudflare
Tunnel on `atc.ezfs.fly`, with that origin added to `connect-src`.
Nothing here needs to change for either.

## Load testing

`//deploy:load` (deploy/load/) plays N players at the site: each asks
for what the page asked for in `//deploy:fetches_test`'s recording, when
the page asked (its first load, then the flight), on its own HTTP/2
connections, with the page's headers (`Origin` to the data origin), and,
if asked, telemetry in the page's format and cadence (a real session
pulled by `pull-telemetry` as the template, under the session name
`10adbeef…`). It reports requests, bytes, statuses, the cache's
answers, time to first byte and to the last by kind of request, each
player's first load, and the quotas the run consumed (counted from its
answers), as a table and as JSON (`~/.local/state/ezfs/load/`).

    bazelisk run //deploy:load -- start --players 20 --ramp 30 --keys live
    bazelisk run //deploy:load -- fly --players 5 --minutes 5 --keys live [--scatter] [--telemetry] [--phone]
    bazelisk run //deploy:load -- telemetry --players 1 --minutes 1
    bazelisk run //deploy:load -- abuse [--only flood]
    bazelisk run //deploy:load -- quota --report <report.json>   # Cloudflare's analytics for the run's window
    bazelisk run //deploy:load -- clean                          # removes sessions 10adbeef…, nothing else

`--keys live` reads the data bucket's newest manifest (an R2 list and a
read) so that objects changed since the recording are asked for as
they are now; `--scatter` gives each player objects no other player
asks for (a region nobody has flown: every object a miss); `--plan`
prints the plan and the budget and sends nothing. Against the
stand-in: `--site http://localhost:<port> --data http://localhost:<port>`
with `//deploy:serve`, not budgeted. `//deploy/load:standin_test` runs
the generator against it; `//deploy/load:cases_test` runs the hostile
cases against the Worker's script in Chrome.

A live run prints its estimate against a day's budget, 20% of each free
quota (Workers requests a day; R2 Class A and B a month, a thirtieth a
day), the day's earlier runs counted from a ledger
(`~/.local/state/ezfs/load/ledger.jsonl`), and is refused beyond it
without `--allow`. Bytes are capped at 400 Mbit/s over all players
(`--max-mbps`; this machine's line does over 2 Gbit/s), so that a run
measures the site. `abuse` trips this address's limits; nothing else
runs from here for 70 s after it. Telemetry a run writes is removed
when it ends (`--keep-telemetry` to keep it); sessions of others are
never touched.

### What it found (2026-12-05, from San Jose, one address)

Live unless it says otherwise. The site was build `7b1a4469aaa4918f`.

| Run | Requests | Result |
|---|---|---|
| 1 player starts, cold | 922, 56.6 MB | 6 Worker requests; 791 of 898 objects missed the cache (R2 reads); object TTFB p50 72 ms hit, 138 ms miss |
| 5 start at once | 4,610, 283 MB | objects all but 9 hits, TTFB p50 16 ms, p99 81 ms |
| 20 start in 30 s | 18,440, 1.13 GB | no error; objects all hits, TTFB p50 16, p99 48 ms; the network added at most 0.05 s to a first load |
| 50 start in 60 s | 46,100, 2.83 GB | no error; the same; the largest files (clouds 8.9 MB) held back by our own byte cap, p99 0.8 s |
| 5 fly 5 min, the recorded path | 7,050, 375 MB | 401 misses (each new object once), then hits |
| 5 fly 3 min, scattered | 5,970, 270 MB | 5,628 misses of 5,850 objects: TTFB p50 136, p90 168, p99 241 ms, max 1.6 s; first load 0.4 s later |
| telemetry, one page (an iPhone's session as template) | 175 | 36 refused by the WAF's rule after 114, at 4.5 s |
| abuse | 499 | below |
| Worker's CPU (Cloudflare's analytics) | | p50 1–2 ms, p99 3.5 ms a request: a third of the Free plan's 10 ms |

On the stand-in (`//deploy:serve` with the real release, this machine,
loopback): 200 players starting at once, 184,400 requests and 16.5 GB
in 18 s (10,000 requests and 7.4 Gbit/s a second), no error; 100
players flying ten minutes, 181,900 requests, 12.5 GB, no error. What
these measure is the generator and the file server, not Cloudflare:
they show the load test itself is not what gives first.

Starts and flights never failed and never slowed: every number above is
the edge's, a cache hit in 16 ms or an R2 read in about 140 ms, and the
first thing to give from here was this machine's own byte cap. Nothing
we can reach from one address limits players; the free tiers do.

Hostile cases (`abuse`, live): GET, not JSON, not UTF-8, not a record,
another format, a bad session name, `n` past the cap, a bad kind: 400
in about 55 ms, no R2 operation. A body over 256 KiB, its length said or
streamed: 413 in 25 ms. A late record of a session never begun: 404, one
list. Another build's code: 409 in 9 ms. Eight new sessions: six kept,
then 429. 150 posts at once: 72 reached the Worker, 78 refused by the
WAF. A flood of 320 records in 40 s from one address: **all 320 kept**:
the Workers rate limiting binding is per location and eventually
consistent ("requests can exceed your configured limit",
/workers/runtime-apis/bindings/rate-limit/#accuracy) and did not refuse
one. In Chrome (`cases_test`) every case holds.

### What a player costs

From the recording (per player) and the runs above:

| | Worker requests | R2 Class B (misses) | Bytes |
|---|---|---|---|
| A page load | 6 (manifest, code, wasm, sound's three) | up to 898, at a cache that has not seen them; 0 at a warm one | 57 MB |
| An hour's flight, desktop (phone) | 0 | up to 5,400 (6,450) over new ground; 0 over ground the cache has | 160 MB (230 MB) |
| An hour of telemetry (opt-in) | 3,600 and the start's 130–440 | | |
| … its R2 Class A | 2 a record (a list and the put): about 7,500 an hour; 1 with the fix in worker.js below | | |

Where the free tiers end:

1. **Workers requests, 100,000 a day: about 16,600 page loads a day**,
   or 27 hours of telemetry. Past it the Worker's paths (`/app/*`,
   `/web/*`, `/sound/*`, run first) answer 429 until 00:00 UTC
   (/workers/static-assets/billing-and-limitations/): the page cannot
   load its code, for everyone. **Workers Paid, $5 a month**, has no
   daily limit (10 million a month, then $0.30 a million).
2. **R2 Class A, 1 million a month**, is spent by releases: this
   month's first two publishes put 451,000 (analytics, 2026-12-05). A
   full upload is 310,000; about three a month are free, then $4.50 a
   million ($1.40 a full release). Telemetry: about 130 session-hours a
   month at two operations a record.
3. **R2 Class B, 10 million a month**: only misses. Players starting at
   one airport share a cache; one cold location's first load is about
   800 reads. Scattered over new ground, about 53 player-hours a day
   (6,300 reads each) before it ends; then $0.36 a million.
   Smart Tiered Cache (step 7 of the setup) makes a miss at a location
   a hit at the upper tier.

A day's load testing used 1,396 Worker requests (1.4% of a day's free),
about 1,600 Class A (0.16% of the month's), 6,830 Class B (0.07%) and
4.9 GB.

### Faults

- **One address can take the site down for the day.** Every POST to
  `/telemetry`, garbage included, is a Worker request, and the WAF's
  rule lets through 100 in 10 s an address: 864,000 a day. The free
  100,000 last under three hours from one address, minutes from
  several; then the page's code answers 429 for every player until
  00:00 UTC. Workers Paid removes the cliff (the same flood then costs
  about $0.26 a day). Serving the code as static assets under a
  build-named path (`/app/<build>/app.js`, a 404 for a page of another
  build) would take the page off the Worker entirely, leaving
  telemetry alone to fail.
- **R2 writes are bounded by the WAF alone.** The binding's 300 a
  minute did not hold (above); a record sent again is written again.
  At the WAF's 600 a minute one address writes 1.7 million Class A a
  day (a list and a put each): the month's free million in 14 hours,
  then about $7.80 a day. A strict limit needs a Durable Object (SQLite
  Durable Objects are on the Free plan) counting the day's writes.
- **The WAF's rule drops real telemetry.** A page's start sends a record
  a stage: the iPhone sessions of 2026-12-05 sent 145–160 records in
  their first 10 s, over the rule's 100. The two newest lost records
  149–151 and 150–161, in their start; the load test's replay of the
  newest lost 36 of 175 to the WAF. Raising the rule (it is 100 a 10 s,
  the Free plan's one rule) or sending the start's stages in fewer
  records fixes it.
- Fixed in `worker/worker.js`: each kept record cost a list of the
  bucket and the put, two Class A; an isolate now remembers the
  sessions it has kept, and their later records cost the put alone.
  Not live until the next publish.

## Sources (read 2026-12-05)

- Workers limits and static assets: developers.cloudflare.com/workers/platform/limits/, /workers/static-assets/, /workers/static-assets/billing-and-limitations/, /workers/static-assets/headers/, /workers/static-assets/direct-upload/
- Workers pricing: developers.cloudflare.com/workers/platform/pricing/
- R2 pricing, public buckets, CORS, lifecycles, S3 API: developers.cloudflare.com/r2/pricing/, /r2/buckets/public-buckets/, /r2/buckets/cors/, /r2/buckets/object-lifecycles/, /r2/api/s3/api/
- Cache: developers.cloudflare.com/cache/concepts/default-cache-behavior/, /cache/how-to/cache-rules/
- Compression: developers.cloudflare.com/speed/optimization/content/compression/
- Rate limiting: developers.cloudflare.com/waf/rate-limiting-rules/, /workers/runtime-apis/bindings/rate-limit/ (its Accuracy)
- Analytics (`load quota`): developers.cloudflare.com/analytics/graphql-api/; the deploy token reads `workersInvocationsAdaptive` and `r2OperationsAdaptiveGroups`
- Token permissions: developers.cloudflare.com/fundamentals/api/reference/permissions/
- WebGPU: caniuse.com/webgpu; web.dev/articles/add-manifest (icons)
