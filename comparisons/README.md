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
| `//assets/aircraft/<id>:<id>_comparison` | The standard views of an aircraft | [`aircraft_model`](../assets/aircraft/aircraft.bzl) |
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

## Add a comparison

- For a scene, add it to [the gallery](../gallery/BUILD.bazel).
- For other pictures, use `picture_comparison` from [defs.bzl](defs.bzl). A picture has the query of a [page address](../app/src/start.rs).
- For other files, put the tags in `COMPARISON` on a target that returns the files.

## The program that draws

[draw.rs](src/draw.rs) is the native program without a window, menus, controls, or sound. It uses [`//app:stage_native`](../app/src/stage/README.md).
It stays in memory between actions and keeps its data and shaders. Each aircraft has its own process, because a process loads one aircraft.
