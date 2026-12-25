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

## Set a default

Bazel reads `user.bazelrc` in the root of the checkout, if the file exists. Git ignores this file.

Write one of these lines in the file:

| Line | Effect |
|---|---|
| `common --config=buildbuddy` | Each build uses the remote cache and this machine. |
| `common --config=rbe` | Each build also uses BuildBuddy machines. The disk cache is not used. |

## Remote execution

1. Run `bazelisk build --config=rbe //deploy`.

The remote machines run the actions in the `ubuntu:24.04` image, which is also the image of the GitHub Actions runner.
The platform is `//tools/buildbuddy:linux`.

The actions in this image run as root, and Chrome refuses to start as root with its sandbox.
A build or test action that opens only our own pages thus starts Chrome with `--no-sandbox` on these machines.
`CHROME_ENV` in [browser.bzl](../../gallery/browser.bzl) permits this. It has no effect for a user that is not root.
A different user does not help: some BuildBuddy machines have no user namespaces, and Chrome then finds no sandbox.
`chrome_properties` in the same file sets the size of `/dev/shm` and the estimates of processors and memory.

An action with the constraint `//platforms:steam_deck` runs on the [Steam Deck](../../deck/worker/README.md).
An action with the constraint `//platforms:steam_deck_alone` runs there with no other action at the same time.
An action with the constraint `//platforms:m1_pro_mac` runs on the [Mac](../../mac/worker/README.md).

## Downloads

BuildBuddy gets each pinned download from its source and keeps it by its hash (`--experimental_remote_downloader`).
A later build gets the file from BuildBuddy, also when the source is not available.
If BuildBuddy cannot get a file, Bazel downloads it directly.

## Limits

The remote executor cannot get the listing of a directory larger than approximately 4 MB, the gRPC message limit.
This is approximately 40,000 files in one tree artifact. An action with such an input fails with "could not get input tree".
Write a large tree artifact in subdirectories, as `landmark/vegetation/regional.rs` does.
