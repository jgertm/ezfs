# BuildBuddy

BuildBuddy Cloud gives a remote cache, remote execution, and a page for each build at app.buildbuddy.io.
The free plan gives 100 GB of cache transfer each month and up to 80 cores.

| Config | Effect |
|---|---|
| `--config=buildbuddy` | Use the remote cache. Get pinned downloads through BuildBuddy. Show the build at app.buildbuddy.io. Download only the outputs of the requested targets. |
| `--config=rbe` | Also run actions on BuildBuddy machines. |

## Set up a machine

1. Get an API key from the organization settings at app.buildbuddy.io.
2. Write the key to `~/.config/ezfs/buildbuddy_api_key` with mode 600.

`credentials.py` gives the key to Bazel as a header. The key is not on the command line.
The helper uses `$BUILDBUDDY_API_KEY` first, which a BuildBuddy remote runner sets.

## Remote execution

1. Run `bazelisk build --renderer=software --config=rbe //deploy`.

Give `--renderer=software` with `--config=rbe`. The gpu renderer uses the keeper as its remote executor, and Bazel accepts one remote executor.
The remote machines run the actions in the `ubuntu:24.04` image, which is also the image of the GitHub Actions runner.
The platform is `//tools/buildbuddy:linux`.

## Downloads

BuildBuddy gets each pinned download from its source and keeps it by its hash (`--experimental_remote_downloader`).
A later build gets the file from BuildBuddy, also when the source is not available.
If BuildBuddy cannot get a file, Bazel downloads it directly.

## Limits

The remote executor cannot get the listing of a directory larger than approximately 4 MB, the gRPC message limit.
This is approximately 40,000 files in one tree artifact. An action with such an input fails with "could not get input tree".
Write a large tree artifact in subdirectories, as `landmark/vegetation/regional.rs` does.
The `ubuntu:24.04` image has no `curl`, and its actions run as root. Tests that run the deploy tool, which calls `curl`, fail remotely.
Tests that start Chrome also fail remotely, because Chrome refuses to run as root without `--no-sandbox`. Run these tests without `--config=rbe`.
