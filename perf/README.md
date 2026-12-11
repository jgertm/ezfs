# Performance data

This directory holds the device benchmark reports and the trend files. Only tools write them.
Do not write or edit a file here by hand.

| File | Writer | Format |
|---|---|---|
| `<device>-<mode>.json` | The benchmarks ([gallery guide](../gallery/README.md#performance)) | `perf::Report` (`src/`) |
| `costmap/trend.jsonl` | `costmap render --trend` | [Cost map trend file](../costmap/README.md#trend-file) |
| `deck-flights/<time>-<commit>.json` | `//deck/flights:run` | [Timed Deck flight report](../deck/flights/README.md#report) |
| `deck-flights/trend.jsonl` | `//deck/flights:run` | [Timed Deck flight trend file](../deck/flights/README.md#trend-file) |
| `deck-flights/model.json` | `costmap fit` | The Deck's cost model (`costmap/src/model.rs`, `Model`) |

The trend files are small and append-only. Git keeps them with the commits that they measure, and a review shows each new line.
Raw frame logs and maps stay outside the repository, in `~/.local/state/ezfs/`.

## Trends

Run `bazelisk run //perf:trends` to draw the trends as one static page. The default page is `~/.local/state/ezfs/cost-map/trends.html`.
The page shows each measure commit by commit, in commit-date order:

- the gallery's scene records, from each commit that changed `gallery/reference/gpu/*.json`,
- the cost map's aggregates,
- the timed Deck flights, route by route,
- and the device benchmark reports, from each commit that changed them.

The page flags a latest value that is worse than the median of the five values before it.
For counts, the limit is 2% of that median. For Deck timings, the limit is two times the run-to-run spread.
Build and test times are not recorded by commit. The page does not show them.
