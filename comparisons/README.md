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
| `//comparisons:flights_comparison` | A video of a flight, and the time of each frame | [BUILD.bazel](BUILD.bazel) |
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
| `generate-comparisons` | Finds the comparisons of both commits, makes them, and makes a report of each. A comparison that only one commit has is new or removed. |
| `report-comparisons` | Attaches the reports to the pull request, writes the comment, and sets the commit status `comparisons`. |

Do these steps if the comment shows a difference:

1. Open each report from the comment, or from the **Artifacts** tab.
2. Tick **I reviewed the reports** in the comment.

A merge requires the status `comparisons`. It passes if nothing differs, or if the owner of the repository ticked the box.
The tick stays valid for later commits of the pull request. Remove the tick to block the merge again.
[review.yml](../.github/workflows/review.yml) counts the tick.

If the Steam Deck is asleep or off, the job waits a maximum of five hours. Then it fails, and the merge stays blocked.
Wake the Deck and run the failed job again. The pictures that it drew before are in the cache.

## Reports

[report.rs](src/report.rs) compares the files by name.

| File | The report shows |
|---|---|
| `.png` | Both pictures. Select a mode above them. |
| `.mp4` with `.frames.json` | Both videos in step, a line with the time of each frame, and the frame rates. Select a mode above them. |
| `.glb` | The model in 3D, and the parts that changed. Drag to turn it. Scroll to zoom. |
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

Two pictures are the same if all their pixels are equal. A scene gives the same pixels each time, after any other scene.
`//app:headless_scene_order_test` examines the causes of a difference that were found.
JSON files are the same if their values are equal.
An artifact has the label of its comparison, with dots for the slashes and the colon, which GitHub does not permit.
GitHub limits the size of an artifact, so a long report has more than one page.

The largest difference comes first. The comment shows these statistics of the changed files:

| Statistic | Picture | JSON or other text |
|---|---|---|
| Pixels changed | The part of the pixels that differ | The part of the values or lines that differ |
| Difference | The mean distance between the pixels. 100 % is from black to white. | The same part |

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

## What draws a picture again

A picture is in the cache until one of its inputs changes. The cache makes a change to one thing fast.

| Change | Pictures drawn again |
|---|---|
| One aircraft | The views of that aircraft |
| The Cessna 172 | Its views, and the scenes that show an aircraft |
| A query of a scene | The picture of that scene |
| The PC-21, or a menu or control of the game | The flights |
| A shader, the simulator, or the data of the world | All pictures |

- Each aircraft has its own [drawer](defs.bzl), which reads only the files of that aircraft.
- A scene without an aircraft uses the [stand-in](stand_in/), an aircraft that does not change.
- `drawer_inputs_test` fails if a drawer reads the files of a different aircraft.

A picture fails if the program cannot read a file, or if the picture is not ready in 60 seconds.
The message gives the files, or the parts that the picture waited for.

## Add a comparison

- For a scene, add it to [the gallery](../gallery/BUILD.bazel).
- For other pictures, use `picture_comparison` from [defs.bzl](defs.bzl). A picture has the query of a [page address](../app/src/start.rs).
- For a flight, add it to `flights_comparison` in [BUILD.bazel](BUILD.bazel).
- For other files, put the tags in `COMPARISON` on a target that returns the files. Make it visible to `VISIBLE`.

## The program that draws

[draw.rs](src/draw.rs) is the native program without a window, menus, controls, or sound. It uses [`//app:stage_native`](../app/src/stage/README.md).
It stays in memory between actions and keeps its data and shaders. Each aircraft has its own process, because a process loads one aircraft.
