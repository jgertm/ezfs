# Public site

Cloudflare serves the simulator at `https://ezfs.fly`.
The Worker serves the application and receives opt-in telemetry. The data bucket serves immutable assets at `data.ezfs.fly`.
Use the [local server](../README.md#run-a-local-flight) for development.

## What goes where

| Location | Contents |
|---|---|
| Worker static assets | The page, scripts, WebAssembly program, and entry files for the build |
| `ezfs-data` | Content-addressed scene data, download objects, build manifests, and deployment records |
| `ezfs-telemetry` | Private telemetry records under `t/<session>/<n>` |

The [release builder](src/release.rs) lays out the files and writes the manifest.
The page requests data by digest. Unchanged objects can serve several builds.
A build identifier keeps incompatible application files separate. A request for incompatible code can receive HTTP 409.
The page can reload to obtain a consistent build.

## Configure the account

1. Add the `ezfs.fly` zone to Cloudflare.
2. Set the registrar nameservers to the nameservers assigned to the zone.
3. Enable R2 for the account.
4. Create the `ezfs-data` and `ezfs-telemetry` buckets in Standard storage.
5. Assign `data.ezfs.fly` to the data bucket.
6. Permit CORS requests from `https://ezfs.fly` to the data bucket with the GET and HEAD methods.
7. Set the CORS maximum age to 86400 seconds.
8. Keep the telemetry bucket private.
9. Set its lifecycle rule to delete objects under `t/` after 30 days.
10. Create an account token with Workers Scripts Write and Workers R2 Storage Write.
11. Add Account API Tokens Read if the token must inspect its own permissions.
12. Save the account identifier in `~/.config/ezfs/cloudflare_account_id`.
13. Save the token in `~/.config/ezfs/cloudflare_api_token` with mode 0600.
    The variables `CLOUDFLARE_ACCOUNT_ID` and `CLOUDFLARE_API_TOKEN` replace these files when they are set.
14. Run `bazelisk run //deploy -- check-token`.

The deployment tool derives R2 credentials from the account token.
Keep credentials outside the repository.

## Publish a release

1. Preview the release with `bazelisk run //deploy -- publish --dry-run`.
2. Publish it with `bazelisk run //deploy -- publish`.
3. For the first release, assign the `ezfs.fly` custom domain to the `ezfs` Worker.
4. Enable caching for all paths on `data.ezfs.fly`.
5. Set the edge and browser caches to respect the origin cache headers.
6. Configure the zone rate limit for `/telemetry` at 100 requests per IP address per ten seconds.
7. Set the block time to ten seconds.
8. Enable HTTPS and HSTS for the domain and its subdomains.

Publish first compares the release with the addresses that the simulator requests.
A [build step](../app/headless/asked.rs) records these addresses in two flights without a browser.
If the release lacks an asset or an object for an address, publish stops before the first upload.
Run `bazelisk run //deploy -- served` to make this check alone.
Publish checks the token, uploads missing objects, and deploys the Worker with its bindings.
If R2 answers an upload with a 5xx status or gives no answer, publish sends that object again.
It sends the object again up to three times, after pauses of 1, 4, and 16 seconds.
Each retry writes one line with the key, the status, and the retry number. Publish then states the total number of retries.
A 4xx answer or a fourth failure stops publish. The error gives the key, the status, and the answer from R2.
A retry is safe because the key of an object identifies its content.
Publish uses the manifests for retained builds without a bucket listing. Run `sweep` to find missing or unreferenced objects, then use `publish --list` to restore missing release objects.
It verifies the served build, content, CORS response, and policy headers.
It reads from the public site each file that no verified deployment served. These are the objects that publish put and the assets that changed.
An object key names its content, and the bucket keeps each object that a kept build lists. Thus an object that a verified deployment read stays correct.
A deployment that `--check-objects` sampled does not count as verified for this purpose.
Use `--check-all` to read every file. `sweep` finds an object that the bucket lost after a check.
If a part of the site differs from the release, publish checks that part again for one minute.
If a request fails, publish sends that request again in the same minute. A failed request is not evidence about the release.
A difference that stays restores the previous Worker deployment. A successful release removes objects outside the retained builds.

If the site stays out of reach, the new version stays live. Publish records the deployment as not verified and exits with an error.
The record lists each part that publish did not check. Run `bazelisk run //deploy -- verify` to check the site again.
`verify` reads the files that publish had to read. Use `--check-all` to read every file.
A complete check clears the list. A difference makes `verify` fail. Then use `rollback`.
The tool records each deployment in the data bucket under `_deployments/`, and updates the `web-deployed` tag.
Each place that publishes, verifies, or rolls back reads the same records. The data origin serves them to the public, as it serves the manifests.
The tool moves records from `~/.local/state/ezfs/deploy/deployments/`, where it kept them before, to the bucket.
The tag stays in the checkout that published. The workflow does not push it.

Use `bazelisk run //deploy -- rollback` to restore the previous deployment.
Use `--dry-run` to exercise the procedure against local directories.

## The report

Each line of the report gives a stage, a mark, and a result ([report.rs](src/report.rs)).

| Stage | Content |
|---|---|
| `preflight` | The addresses that the page asks for, and the permissions of the token |
| `load` | The upload of the new objects |
| `takeoff` | The deployment of the Worker |
| `inspect` | The check of the live site |
| `clean up` | The removal of the objects outside the retained builds |
| `record` | The record of the deployment, and the tag |

| Mark | Meaning |
|---|---|
| `✓` | The step is complete. |
| `·` | The step is in progress. |
| `!` | Read this line. The tool continues. |
| `✗` | The command failed. |

A verified publish ends with a logbook entry. It shows the previous build, the new build, and the upload.
The report has color on a terminal. Set `CLICOLOR_FORCE=1` for color in a log, or `NO_COLOR=1` for no color.

## Publish from GitHub Actions

The `deploy` job of the [postsubmit](../.github/workflows/postsubmit.yml) publishes each push to `main` on GitHub.
Start it by hand from the Actions tab with "Run workflow".
It runs one publish at a time.
The GitHub runner starts the build and the publish on a BuildBuddy remote runner with `bb remote`. The actions run on BuildBuddy machines ([BuildBuddy](../tools/buildbuddy/README.md)).
The workflow gives the Cloudflare secrets to the remote runner as secret environment variables. BuildBuddy keeps them out of its logs and caches.

1. Add the repository secret `BUILDBUDDY_API_KEY` with the BuildBuddy API key.
2. Add the repository secret `CLOUDFLARE_ACCOUNT_ID` with the account identifier.
3. Add the repository secret `CLOUDFLARE_API_TOKEN` with the account token.

Publish from one place at a time.

## Build manifests

A build manifest lists the object keys of one build. Its key is `_manifests/<time>-<build>.json.gz`.
The content is gzip-compressed JSON with the fields `build`, `time`, and `keys`. The tool also reads a manifest that is not compressed.
The tool keeps a copy of each manifest in `~/.local/state/ezfs/deploy/manifests/`.

Publish does not list the bucket. The manifests of the retained builds (`--keep`) state which objects the bucket contains.
Two rules keep the manifests correct:

- Publish writes a manifest only after it uploads all the objects that the manifest lists.
- Publish deletes a manifest before it deletes the objects that only that manifest lists.

An interrupted publish can leave objects that no manifest lists. These objects are strays.

## Sweep the bucket

`bazelisk run //deploy -- sweep` lists the full bucket and compares it with the manifests of the retained builds.
It reads 513 key ranges in parallel. `--serial` reads one page at a time.

| Result | Meaning | Correction |
|---|---|---|
| Stray | An object that no retained build lists | Run sweep with `--remove` |
| Missing | An object that a retained build lists and the bucket does not contain | Run `publish --list` |

Sweep changes nothing without `--remove`.
With `--remove`, it keeps strays that are less than one hour old (`--spare-minutes`), because a publish in progress can own them.
`publish --list` lists the bucket to find its contents, then uploads the objects that are missing.

## The first load

The page loads code, shaders, the aircraft, and the scene indexes before the picture is complete.
The camera determines which tiles it needs. Later flights can reuse immutable objects in the browser cache.
Phones can have different GPU memory limits and canvas sizes.

| Test | What it measures |
|---|---|
| `//deploy:fetches_test` | Requests and data volumes for the built site |
| `//deploy:first_load_test` | Startup on a controlled network connection |
| `//deploy:live_start_test` | A read-only launch of the public site |

## Telemetry

Add `telemetry` to the address to enable telemetry. The Worker stores accepted records in the private bucket.
The [Worker](worker/) checks the fields it needs for storage and enforces size and rate limits.
The pull tool checks the complete record. It writes session files in the local server format.

1. Run `bazelisk run //deploy -- pull-telemetry`.
2. Inspect the most recent session with `bazelisk run //tools/telemetry -- --last`.

## Load tests

The [load tool](load/) exercises page startup, sustained flight, and telemetry.
Use its help to select the duration, number of players, and test origin.
Measure request counts, cache behaviour, and data volume with the selected release.
Use the generated report with the quota command to inspect the matching analytics period.
