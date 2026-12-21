# GitHub Actions tools

See [Publish from GitHub Actions](../../deploy/README.md#publish-from-github-actions) for the deploy workflow.

## Disk cache treemap

`cache_treemap.py` draws the Bazel disk cache as a treemap in one HTML page.
The area of a box is the size of its cache entries. The boxes are grouped by package, then by target.
All external repositories are one group.
Run it on a local disk cache and the execution log of a build. The deploy workflow uses the BuildBuddy cache, which shows its use on the page of each build.

The tool gets the status of each entry from two sources:

- The execution log (`--execution_log_json_file`) gives the action and target that made each output digest. It also tells if the action was a cache hit.
- The modification time of the entry. Bazel sets this time when it reads or writes the entry. An entry older than the start mark was not used.

| Status | Meaning |
|---|---|
| Read from the cache | A cache hit of this build read the entry |
| Written by this build | An action of this build made the entry |
| Used, no action in the log | The build used the entry, but no action in the log names its digest. Action cache entries are in this group |
| Not used | The build did not use the entry. A complete build removes it |

The tip of a box also gives the time of the actions of its target in this build.
The time of a cache hit is the time to get its outputs from the cache.

Run `bazelisk test //tools/ci:cache_treemap_test` to test the tool.
