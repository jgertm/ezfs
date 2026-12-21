# Cost map

The cost map shows what a frame costs at each place of the built region.
The tool sets the simulator to a grid of views on the no-op GPU device and reads the counts of each complete picture.
Counts are the same on every machine. The Deck's cost model changes them into predicted Deck time and fidelity.

## Make the maps

1. Sample the region. The default box is the box of the site's building tiles.

   ```sh
   bazelisk run -c opt //costmap -- sample --out /tmp/costmap/coarse.jsonl
   ```

2. Sample the hottest cells again on a finer grid.

   ```sh
   bazelisk run -c opt //costmap -- sample --refine /tmp/costmap/coarse.jsonl --out /tmp/costmap/fine.jsonl
   ```

3. Draw the maps. Give the Deck's model for the maps of predicted Deck performance.

   ```sh
   bazelisk run //costmap -- render --data /tmp/costmap/coarse.jsonl --data /tmp/costmap/fine.jsonl \
     --model perf/deck-flights/model.json --out ~/.local/state/ezfs/cost-map --trend perf/costmap/trend.jsonl
   ```

4. Open `index.html` in the output directory. Select a measure, a height, and a time of day.

To compare two data files, run `bazelisk run //costmap -- diff --before A.jsonl --after B.jsonl --out <dir>`.
Red cells cost more after the change. Blue cells cost less.

Use `--bounds south,west,north,east` and `--spacing` for a different region or grid.
Use `--levels` to choose the fidelity levels, as `scale:detail:reach`. The default is the three detail rungs, which the Deck maps need.
The tool runs one simulator on each thread. The free memory limits the number of threads.
Each simulator uses approximately 1.2 GB. Use `-c opt` for a full pass. One view takes approximately 1.5 s on one thread.
On 14 threads, the coarse pass of the Bay Area takes 93 minutes: 320 cells at 12 km, three detail rungs.

## Deck model

`costmap fit` takes the display rate from the display line of the Deck reports.
A report without that line gives the slowest display of 60 Hz or more for which each held rate is a whole fraction.
The fit predicts the settled level with the controller itself (`render::scale`) at that display rate.
Use `--display` to predict the settled levels for a different display rate.

## Measures

Each cell shows the worst of its headings.
The colour scale of a map goes from the lowest to the highest value on that map. A dark line shows the coastline.
A measure that has the same value in every view has no map. Full-screen passes are examples.

| Measure | Meaning |
|---|---|
| `deck/fps`, `deck/scale`, `deck/rung`, `deck/reach` | The level that the fidelity controller settles at on the Deck, and the frame rate there |
| `deck/frame_ms`, `deck/gpu_ms`, `deck/cpu_ms` | The Deck's predicted time for a frame at full fidelity |
| `deck/pass/<pass>` | The Deck's predicted GPU time of one pass |
| `triangles`, `draws` | All passes |
| `shadow/triangles`, `shadow/draws` | All shadow passes |
| `pass/<pass>/triangles`, `pass/<pass>/draws` | One pass |
| `draw/<pass>/<draw>/triangles` | One kind of draw in a pass, such as buildings, trees, or terrain |
| `memory_mib`, `tiles`, `refused` | Memory the frame uses, terrain tiles drawn, and tiles not drawn because an arena is full |

## Data file

The data file has one JSON object on each line. `sample` writes it. `render`, `diff`, and `sample --refine` read it (`src/sample.rs`, `Sample`).

| Field | Content |
|---|---|
| `lat`, `lon` | The middle of the cell, degrees |
| `cell` | The box of the cell: `south`, `west`, `north`, `east`, degrees |
| `agl` | The height above the ground, m |
| `time`, `date`, `utc` | The local solar time (`noon`, `night`, or hours), and the UTC date and time of the view |
| `level` | The fidelity level: `scale`, `detail`, `reach` |
| `pass` | `coarse`, or `fine` for a refined cell |
| `views` | One object for each heading: `heading`, `query` (the address of the view), `m` (the measures), `frames`, `seconds`, `complete` |
| `ground` | For one sample of each cell: `n`, and `n` by `n` values of `height` (m above mean sea level) and `water` (0 to 1), rows from the south |

## Trend file

`render --trend` adds one line to `perf/costmap/trend.jsonl`. `//perf:trends` reads it. The measures of single draws (`draw/...`) are not in the trend.
A line has `time`, `commit`, `dirty`, and `maps`. Each key of `maps` is `<measure>@<height>m@<time>`.
Each value gives the `mean`, the `p95`, and the `worst` cell, and the number of `cells`.
For `deck/fps`, `deck/scale`, and `deck/reach`, a lower value is worse. Their `p95` is the 5th percentile.

## Limits

- The no-op device returns zero for each value that the program reads from the GPU. GPU culling does not occur.
- An incomplete picture after 6000 frames gives a lower bound. Its view has `complete: false`.
- The model predicts levels between sampled detail rungs by interpolation in scale times detail.
- The background shows the ground of the loaded terrain tiles, and the towns, motorways, and built-up land of the moving map's tiles.
