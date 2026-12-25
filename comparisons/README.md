# Comparisons

A comparison is a build target whose files people compare with the files of `main`.
The tag `comparison` marks the target. It is never a test. The tag `manual` keeps it out of `//...`.
A comparison can make pictures or other files.

List the comparisons with this command.

```sh
bazelisk query 'attr(tags, "\bcomparison\b", //...)'
```

| Comparison | Files | Declared by |
|---|---|---|
| `//assets/aircraft/<id>:<id>_comparison` | The model of an aircraft, and its standard views | [`aircraft_model`](../assets/aircraft/aircraft.bzl) |
| `//assets/aircraft/<id>:<id>_sound_comparison` | The [sound of an aircraft](../sound/README.md#compare-with-recordings) at idle and at full power | [`aircraft_model`](../assets/aircraft/aircraft.bzl) |
| `//comparisons:flights_comparison` | A video of a flight, and the time of each frame | [BUILD.bazel](BUILD.bazel) |
| `//comparisons:heatmap_comparison` | The frame rate of the Steam Deck at each place of the region, and with each aircraft | [BUILD.bazel](BUILD.bazel) |
| `//comparisons:levels` | The triangles and bytes of each landmark at each level of detail | [BUILD.bazel](BUILD.bazel) |
| `//gallery:landmarks_comparison` | The scenes about a landmark | `compared` in a [scene](../gallery/BUILD.bazel) |
| `//gallery:weather_comparison` | The scenes about weather | `compared` in a scene |
| `//gallery:scenes_comparison` | All other scenes | `compared` in a scene |

## Draw the pictures

Each picture is one action on the [Steam Deck](../deck/worker/README.md). No browser is necessary.

```sh
bazelisk build --config=rbe //assets/aircraft/pc21:pc21_comparison
```

The pictures are in `bazel-bin/assets/aircraft/pc21/pc21_comparison/`.
To draw one picture, build its target, such as `//assets/aircraft/pc21:pc21_comparison_side`.

## In a pull request

The [presubmit](../.github/workflows/presubmit.yml) compares the merge of a pull request with its parent on `main`. [ci.py](ci.py) does the work of the jobs.

| Job | Function |
|---|---|
| `generate-comparisons` | Finds the comparisons of both commits, makes them, and makes a report of each. A comparison that only one commit has is new or removed. It times the heat map [in turn with `main`](#the-frame-rates-of-the-region). |
| `report-comparisons` | Attaches the reports to the pull request, writes the summary of the job, and sets the label `review comparisons` and the commit status `comparisons`. |

Open the reports from the **Artifacts** tab of the pull request.
The status `comparisons` tells how many comparisons differ [visibly](#what-a-person-can-see). Its link opens the run, which shows the summary.
A merge does not require this status.

The label `review comparisons` marks a pull request with a comparison that differs visibly. Remove the label after you review the reports.
The next commit sets the label again if a comparison differs visibly, and removes it if none does. A failed job does not change it.

If the Steam Deck is asleep or off, the job waits a maximum of five hours. Then it fails.
Wake the Deck and run the failed job again. The pictures that it drew before are in the cache.

## Reports

[report.rs](src/report.rs) compares the files by name.

| File | The report shows |
|---|---|
| `.png` | Both pictures. Select a mode above them. |
| `.mp4` with `.frames.json` | Both videos in step, a line with the time of each frame, and the frame rates. Select a mode above them. |
| `.heatmap.json` | A map of the frame rates, and a map of the difference. Select a mode above them. |
| `.glb` | The model in 3D, and the parts that changed. Drag to turn it. Scroll to zoom. |
| `.sound.json` | Buttons that play the change in turn with a recording and with `main`, two seconds each. Spectrograms and the sound level around the aircraft. |
| `.json` | A table of the values that changed |
| Other text | The lines that changed |
| Other files | The size and the checksum |

| Mode | Function |
|---|---|
| Slider | Shows `main` on the left of a line, and the change on the right. Drag the line. |
| Side by side | Shows `main` beside the change. |
| Highlight | Shows the change in dark grey, with each different pixel in color. Orange is brighter than `main`, blue is darker, and magenta has a different color only. A stronger color shows a larger difference. |
| Blink | Shows `main` and the change in turn at the same place. |

A model has the modes **Side by side** and **Blink**. Both models have the same view in each mode.
Select **Zebra stripes** to see the shape of the skin. A step in a stripe shows a crease. A ripple in a stripe shows a wave.

A table below the model gives its triangles, vertices, draws, and bytes. It also gives the triangles of each part that has more or fewer.
An aircraft has one level of detail. A landmark has more, and `//comparisons:levels` gives the triangles at each.

A flight has the modes **Side by side**, **Slider**, and **Blink**.
A heat map also has the mode **Difference**, which comes first.

Two pictures are the same only if all their pixels are equal. A scene gives the same pixels each time, after any other scene.
`//app:headless_scene_order_test` examines the causes of a difference that were found.
JSON files are the same if their values are equal.
An artifact has the label of its comparison, with dots for the slashes and the colon, which GitHub does not permit.
GitHub limits the size of an artifact, so a long report has more than one page.

### What a person can see

A report does not show a picture that changed by less than a person can see. A report with only such pictures has no page.
The summary counts these pictures in the column `Not visible`, with the largest color difference of one pixel.
They do not count for the status and the label. `Same` counts only equal files.

ΔE is the distance between two colors in CIELAB. A report shows a picture that exceeds one of these limits:

| Limit | ΔE | Reason |
|---|--:|---|
| Each pixel | 2.3 | A just noticeable difference. Thus the report shows a small object that vanishes. |
| The mean of each square of 16x16 pixels | 1.0 | Approximately one 8-bit step in all pixels. The eye sees a fainter change if it is wide. |

[visible.rs](src/visible.rs) has the source of each limit. The limits are for pictures only, not for the video of a flight.
A new file, a removed file, and a picture with a new size are always in the report.

### Statistics

The largest difference comes first. The summary shows these statistics of the changed files:

| Statistic | Picture | JSON or other text |
|---|---|---|
| Pixels changed | The part of the pixels that differ | The part of the values or lines that differ |
| Difference | The mean distance between the pixels. 100 % is from black to white. | The same part |

For a sound, the first statistic is the part of the cases that changed. The second is the mean difference in pressure.
A new file, a removed file, and a picture with a new size have a difference of 100 %.

## A flight

A flight shows how smooth the game is on the Steam Deck. One action makes its two files.

| File | Contents |
|---|---|
| `<flight>.frames.json` | The time of each frame. The game flies the flight two times, as fast as the Deck can draw it. The file has the median of each frame. |
| `<flight>.mp4` | The same flight, 60 frames for each second. Each frame waits for its data. Thus the video has the same pixels each time. |

The action has the Deck [to itself](../deck/worker/README.md#an-action-alone). It takes approximately one minute.

The report plays the video **At the frame rate of the Deck**: a frame stays until the Deck had the next frame ready.
Clear this box to see all frames. Drag the line in the chart to see one frame.

Two flights are the same if their pixels are equal and their times are near. The limits are in [flight.rs](src/flight.rs):
2 % for the mean time, and 5 % for the time that 99 % of the frames are below.

A game in a window also waits for the display. These times do not include that.

## The frame rates of the region

A heat map shows how fast the Steam Deck draws each place of the built region.
A cell is two tiles of the terrain quadtree at level 11 with buildings, side by side. It is 10 km from north to south.

From the middle of each cell, [time_cells.rs](src/time_cells.rs) flies to the north, 750 ft above the ground. It times 8 frames in each of two flights.
If the two differ by more than 5 %, something disturbed the Deck. The timer then flies again, until two flights agree.
It loads the data first, and does not wait for the display. The render scale is 0.75, the time is noon, and the sky is clear.

The region has no aircraft in it, so the times show the places, and a change to an aircraft does not time the region again.
A flight with an aircraft is slower. The map has a cell for each aircraft alone, from the chase camera and from the cockpit.
Such a cell has only the sky behind the aircraft.

A spot is a view that no cell has, for example low beside the towers of San Francisco. The spots are in the [BUILD file](BUILD.bazel).
The map has the number of each spot, with a tip in the direction of the view.

The region with its spots has one action, and each aircraft has one. The actions have the Deck [to themselves](../deck/worker/README.md#an-action-alone). Together they take less than six minutes.
The GPU slows its clock while a cell loads. The timed frames are at this slow clock, 1040 MHz of a maximum of 1600 MHz.
Use the frame rates to compare places and commits. A continuous flight is faster.
If a person uses the Deck, only the action that runs starts again.
[join_cells.rs](src/join_cells.rs) makes one file of their results, with the towns and motorways.

The same version can be 7 % faster at a different time of the day, because the state of the Deck changes.
Thus the presubmit does not compare the region with the times of an earlier build. One action times `main` and the change in turn, two flights each.
[differing.py](differing.py) gives the action the files that `main` has different. If the files are the same, the action does not run, and the report has only the aircraft.

It times one of three cells, and all spots, because a view in turn takes twice the time. It needs less of the Deck than a map of all cells.
**The report can miss a slowdown in one small area**, if the area has no timed cell and no spot. The same cells are timed each time.
Before you merge a change to one place, time that place or [all cells](#before-and-after-in-one-build).

The aircraft alone have their own actions, and their times come from two builds.

To work on the speed of one view, time only that view. Give the name of a spot, or a place in a cell.
Repeat the flag for more views. The build prints the time of each view, the GPU time of each pass, and the triangles of each draw:

```sh
bazelisk build --config=rbe //comparisons:heatmap_comparison_region_cells --//comparisons:only="Downtown SF" --//comparisons:only=37.75,-122.43
bazelisk build --config=rbe //comparisons:heatmap_comparison_aircraft_pc21
```

A change to a shader takes approximately 15 seconds. A change to Rust code takes approximately 40 seconds.

To time a view with a different address, use the flag `view` with a name and the address.
The address has `lat`, `lon`, and `heading`. It can also start with a spot or a place in a cell.
For example, find what the bridge decks and the landmarks cost:

```sh
bazelisk build --config=rbe //comparisons:heatmap_comparison_region_cells --//comparisons:only="Downtown SF" --//comparisons:view="no decks=Downtown SF&decks=off" --//comparisons:view="no landmarks=Downtown SF&landmarks=off"
```

The build also makes a picture of each of these views, for example `bazel-bin/comparisons/heatmap_comparison_region_cells.pictures/downtown-sf.png`.
The picture is the first frame that is timed. It has the same pixels each time.

One view repeats less well than the mean of all. Use the full map to compare commits.

### Before and after in one build

Two builds of one view can differ by 5 % with no change, because the clocks of the Deck change. One build that times both versions in turn shows a much smaller difference.

1. Keep the timer and its shaders as they are before the change.

   ```sh
   bazelisk run --config=rbe //comparisons:keep
   ```

2. Change a shader or the Rust code of the simulator.
3. Time both versions in turn, here 16 times each.

   ```sh
   bazelisk build --config=rbe //comparisons:heatmap_comparison_region_cells --//comparisons:turns=16 --//comparisons:only="Downtown SF" --//comparisons:only=37.75,-122.43
   ```

The build prints the change of the frame time and of the GPU time, and the passes that changed.
After `±` is the noise: in 95 % of the builds the true value is in these limits. A smaller change is `not proven`.
Two equal versions differed by 0.2 % or less in each view, with a noise of 0.2 % to 0.4 % for 16 turns. More turns show a smaller change.
A slow view takes approximately 15 seconds. The flag needs `only` or `view`.

The build also makes a picture of each view with each version, `<view>.kept.png` and `<view>.now.png`, and tells if they are the same.

The views of the region have no aircraft. To time a view with the Cessna 172 and its lights, build `//comparisons:aircraft_views` with the flag `view`:

```sh
bazelisk build --config=rbe //comparisons:aircraft_views --//comparisons:turns=16 --//comparisons:view="town=lat=37.30&lon=-121.86&heading=310&agl=500&camera=chase&time=07:00"
```

To time such a view on the [Mac](#on-the-mac), build `//comparisons:aircraft_views_mac`.

To time all cells in turn, keep the timer, change the code, and build the map:

```sh
bazelisk build --config=rbe //comparisons:heatmap_comparison_region_cells --//comparisons:main_timer=//comparisons:kept --//comparisons:every=1
```

This takes approximately ten minutes of the Deck.

[turns.rs](src/turns.rs) tells how it excludes the clocks from the difference.
`comparisons/kept/` holds what `keep` wrote. Git ignores it. Both versions read the data of the world as it is now.
If you change the arguments of the timer, run `keep` again.

### On the Mac

The GPU of the Mac is of a different kind. A shader that is faster on the Deck can be slower there.
Time the same views on the [Mac](../mac/worker/README.md), at the size of its display:

1. Keep the timer for the Mac before the change.

   ```sh
   bazelisk run --config=rbe //comparisons:keep_mac
   ```

2. Change a shader or the Rust code of the simulator.
3. Time both versions in turn.

   ```sh
   bazelisk build --config=rbe //comparisons:mac --//comparisons:turns=16 --//comparisons:only="Downtown SF"
   ```

The action waits until nobody uses the Mac. The timer is the native program, which uses Metal through `wgpu`, as Firefox does.
The Mac does not tell its clocks, so the noise includes their changes.
Two equal versions differed by 1 % or less in each view, and by 0.5 % or less in the GPU time, with 16 turns.

The GPU of the Mac works on more than one pass at a time. Thus the times of its passes overlap, and their sum is more than the GPU time.
Some thin edges are not the same in each picture. Two equal versions differed in 324 of 5.2 million pixels in one view.

| In the report | Meaning |
|---|---|
| Orange | The time of a frame. A darker color is slower. Both maps have the same scale. |
| Red and blue | A frame takes more time or less time than on `main`. |

Put the pointer on a cell to read its place, its frame rate, its GPU time, and the passes that changed the most.
A table below the map gives the mean GPU time of each pass.
The file of the timer has the passes and the draws of each view, in `passes` and `draws`.

Two heat maps are the same if their times are near. The limits are in [heatmap.rs](src/heatmap.rs):
1 % for the mean of all cells, and 15 % for one cell.
Three maps of one version differed by 0.9 % or less in the mean, and by 9 % or less in one cell.

The [cost map](../costmap/README.md) predicts these values from counts, for more heights and times of day. It does not use the Deck.

## What draws a picture again

A picture is in the cache until one of its inputs changes. The cache makes a change to one thing fast.

| Change | Pictures drawn again |
|---|---|
| One aircraft | The views of that aircraft, and its two cells of the heat map |
| The Cessna 172 | Its views, and the scenes that show an aircraft |
| A query of a scene | The picture of that scene |
| The PC-21, or a menu or control of the game | The flights |
| The [timer](src/time_cells.rs) of the cells | The heat map |
| A shader, the simulator, or the data of the world | All pictures, and the heat map |

- Each aircraft has its own [drawer](defs.bzl), which reads only the files of that aircraft.
- A scene without an aircraft uses the [stand-in](stand_in/), an aircraft that does not change.
- `drawer_inputs_test` fails if a drawer reads the files of a different aircraft.
- The test permits the playable models of the [parked airliners](../landmark/parked/README.md). A picture changes only if their outside changes.

A picture fails if the program cannot read a file, or if the picture is not ready in 60 seconds.
The message gives the files, or the parts that the picture waited for.

## Add a comparison

- For a scene, add it to [the gallery](../gallery/BUILD.bazel).
- For other pictures, use `picture_comparison` from [defs.bzl](defs.bzl). A picture has the query of a [page address](../app/src/start.rs).
- For a flight, add it to `flights_comparison` in [BUILD.bazel](BUILD.bazel).
- For a heat map, add its query to `heatmap_comparison` in [BUILD.bazel](BUILD.bazel).
- For other files, put the tags in `COMPARISON` on a target that returns the files. Make it visible to `VISIBLE`.

## The program that draws

The programs that draw and time the comparisons read the shaders from a file. A change to a shader compiles no Rust.
The game has its shaders in the program. [shaders_test](tests/shaders.rs) fails if the two sets are different.

[draw.rs](src/draw.rs) is the native program without a window, menus, controls, or sound. It uses [`//app:stage_native`](../app/src/stage/README.md).
It stays in memory between actions and keeps its data and shaders. Each aircraft has its own process, because a process loads one aircraft.
