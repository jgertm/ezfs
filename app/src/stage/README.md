# Scene page

The scene page draws the picture alone. The gallery uses it for stills and clips.
`//app:stage` is the app crate with `--cfg=stage`. The build omits the menus, the touch controls, the tutorial, and the fighter lessons.
The files in this directory replace those modules with empty functions.

`//web:stage_site` holds `web/stage.html`, `//app:stage`, and the scene data. It has no build stamp, sound, About page, or icons.
`//server:stage` serves that site. A site without the shipped page serves the scene page at `/`.

A change to an omitted module does not change the scene page code. Bazel then reuses each gallery draw from its cache.
A change in `session` that the flight step calls does change the scene page code.

## Native scene program

`//app:stage_native` is the native program with `--cfg=stage`. It has no window controls, menus, or sound.
The [comparisons](../../../comparisons/README.md) draw their pictures with it.

## Lifecycle page

The lifecycle page is the shipped page with the scene page code. It has the loader, the loading screen, the watchdog, and the HUD.
`//web:lifecycle_site` holds that page with its own build stamp. `//server:lifecycle` serves it at `/`.
A change to an omitted module does not change a test that uses this server.

## Choose a server for a browser test

- Use `//server:stage` for a test of the picture or of the data that the page fetches.
- Use `//server:shaders` for a test of one shader. That site holds only the shaders and the wave tiles.
- Use `//server:lifecycle` for a test of the shipped page that reads no menu, touch control, or tutorial.
- Use `//server:packed` only for a test that reads a menu, a touch control, the tutorial, or the About page.
- Add a test of the scene page to `//app:drawing_test` or `//app:probes_test`.

## Add a function to an omitted module

1. Add the function to the module of the shipped page.
2. Add a function with the same signature to the file in this directory if the frame calls it.
3. Run `bazelisk build //app:stage //app:stage_native`.
