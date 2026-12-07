<img src="assets/icon.svg" width="64" height="64" alt="">

# ezfs

ezfs is a flight simulator for the browser and for native systems.
The browser uses WebGPU. The native program uses Vulkan or Metal.
The two programs share the flight model, the renderer, and the aircraft data.

[Open the simulator](https://ezfs.fly).

## Run a local flight

1. Install [Bazelisk](https://github.com/bazelbuild/bazelisk).
2. Start the server from the repository root.

   ```sh
   bazelisk run //server -- --address 127.0.0.1
   ```

3. Open <http://127.0.0.1:8765> in a browser with WebGPU.

Bazel downloads the compilers and the source data.
To serve other devices on your network, omit `--address 127.0.0.1`.
For a list of server options, run `bazelisk run //server -- --help`.

## Build and test

| Task | Command |
|---|---|
| Build the server and its site | `bazelisk build //server` |
| Restart the local server after a source change | `tools/ibazel run //server` |
| Run the automated tests | `bazelisk test //...` |
| Measure the flight model | `bazelisk run -c opt //flightlab:bench` |

The browser tests and the gallery use a remote GPU by default.
See the [build rules](CLAUDE.md#running) for worker access and the software renderer.

## Flight controls

Press `?` to show the controls. Open the pause menu to select an aircraft, change the weather, or set up a gamepad.
Use the [flight settings](app/flight-settings.md) to share a flight by address.

| Control | Key |
|---|---|
| Pitch forward or back | W or S |
| Roll left or right | A or D |
| Apply left or right rudder | Q or E |
| Increase or decrease throttle | R or F |
| Apply the wheel brakes | Hold Space |
| Change the camera | C |
| Pause or resume | P |

The [bindings table](input/src/bindings.rs) supplies the controls shown in the simulator.

## Native program

Run `bazelisk run -c opt //native -- --windowed` to fly in a window.
See the [native guide](native/README.txt) for sound, gamepads, and benchmarks.
See the [Steam Deck guide](deck/README.txt) for installation.

## Development

- For image tests, clips, or GPU benchmarks, see the [gallery guide](gallery/README.md).
- For the build queue and worker rules, see the [project rules](CLAUDE.md).
- For build profiles, see the [profile tools](tools/agents/README.md).
- For releases and telemetry, see the [deployment guide](deploy/README.md).
- For the world seed and noise streams, see the [randomness guide](noise/README.md).

## Rendering

`render/` draws a frame as a list of passes, `PASSES` in
`render/src/gpu.rs`, each into render targets declared beside it
(`TARGETS`). Seven run once (the tables, each in bands of rows, a command buffer each), when the renderer starts or its shaders
change; the rest every frame:

By day the ground's and the buildings' shaders are drawn without what
is on below a photocell's switch (the street lights and their pools,
the land's points, the lit windows), which is then nothing: a variant of
each made with `DAY` (`DAY_DRAWS`), drawn when the sun is at least 3
degrees up beyond the arc to the horizon and the clouds leave the
ground at least 12.9% of the clear sky's light (`Renderer::day`,
`clouds::sky_share`, each layer taken at its whole optical depth): the
clear sky gives the ground 1,000 lx or more there, the switches turn
on below 64.6 lx. `//app:day_test` draws the picture both ways at the
last minutes before the bound, in a clear sky and under overcast, and
finds it the same. The start makes the variants of the time it starts
at, and asks for the others at its end, made aside while the ground
comes ("Making the pipelines"), so that dusk draws with them at once,
with no hitch. Until they are made the scene is drawn with the variants
it has, and a picture is neither complete nor settled
(`Renderer::waiting_for_pipelines`). A native program makes both at the
start, where a pipeline is made there and then. In the hybrid scene
on the user's Mac they took user-4 from 50.9 to 47.4 ms, downtown-low
from 45.3 to 44.4 and the runway from 19.5 to 18.2.

| Pass | When | Draws | Into |
|---|---|---|---|
| transmittance | once | how much light gets through the air from each height at each angle: its colour, and the columns of air, aerosol and ozone it crosses | 2 × 256×64 |
| multiple scattering slices | once | the multiple scattering's sums over a slice of its directions each, a row of eight, in 32-bit floats: 160 steps of the march a pixel, where the whole is 1,280 | 2 × (4 × 64×32) × 8 |
| multiple scattering | once | light scattered more than once, Hillaire's Ψms, at sixteen wavelengths: its slices summed | 4 × 64×32 |
| irradiance slices | once | the irradiance's sums over a ring of its directions each, in 32-bit floats: 256 steps a pixel, where the whole is 2,048 | (5 × 64×16) × 8 |
| irradiance | once | the light the sky sheds on level ground, by height and sun angle, at sixteen wavelengths and as colour: its slices summed | 5 × 64×16 |
| water sky | once | the sky seen from water at each height, for a light at each angle, by direction | 1024×384 |
| water reflectance | once | the share of an even sky a rough sea reflects, by view and slope | 64×32 |
| sky view | when it would change, see below | the sky around the camera, and the sea-level ground below the horizon | 192×108 |
| aerial perspective | every frame | the haze in front of the camera: 32 slices of 32×32 rays, light added and, beside it, light let through | 2048×32 |
| cloud weather | every frame | how much of the sky each cloud layer covers, on a grid 300 km across about the camera | 512×512 |
| sun shadow | every frame | how far above the ground a point must be to see the sun, over a heightfield around the camera, and how much of the sun the clouds let through to the ground there | 256×512 |
| aircraft shadow | every frame | the aircraft from the sun, depth only | 512×512 |
| shadow cascade 0 to 4 | every frame | the landmarks from the sun, one cascade each: the parts drawn whole into the depth, then the faint ones into the share of the light let through | a layer each of 5 × 2048×2048, 16-bit depth and a byte |
| scene | every frame | terrain, the aircraft, the sky where nothing else is, landmarks laid over what is behind them, the lights that are points, then the stars; and how far in front of the camera each is | 4x multisampled 16-bit float colour, 32-bit float depth and 16-bit float distance, colour and distance resolved |
| clouds | every frame | the clouds in front of what the scene drew, a ray for each block of 4 by 4 pixels: the light they add and how much they let through, their distance and the scene's, and the samples taken, as pairs of 16-bit floats in whole numbers | a quarter of the picture's size each way, 4 × 32-bit |
| cloud resolve | every frame | the clouds at every pixel, from the frames before reprojected and this frame's rays; then copied for the next frame | the picture's size, 4 × 32-bit |
| meter | every frame | the scene's log-average luminance and the illuminance at the camera, read back for the exposure | 1 pixel |
| tonemap | every frame | the scene with the clouds laid over it, through night vision and the tone curve | the canvas |

**The sky-view table is kept while it holds, a stated approximation.**
It is made again only when the camera's height, the planet under it or
the sun's elevation or light has changed enough to move some texel's
luminance by more than half a percent, or the horizon, where its rows
are gathered, by more than 10 µrad (a fortieth of a pixel of the user's
canvas); by day, the sun at least 3 degrees up, and without clouds,
whose light it does not bound: at dusk, at night and under clouds it is
made every frame. The thresholds (`render/src/sky_view.rs`): the sun's
elevation within 0.0008 of itself in degrees, up to 0.025 degrees; the
height within 0.15% (ln h), from 0.1 m up. //render:sky_view_reuse_test
holds them to the tolerance against the sky integrated on the CPU at
every texel's direction, from the ground to 40 km, the sun from 3
degrees to the zenith, in clear air and three hazes (the most, 0.5%,
in urban haze at 1.5 km with the sun 4 degrees up);
//app:sky_view_kept_test holds the renderer's own table to it on the
GPU (the most, 0.26%). The table keeps the exposure, the camera's
radius and the planet's it was made with, which its readers use. By
the rule, a frame in ten makes it in a climb at 5 m/s from 10 m to 3 km
(two in five below 300 m), one in 300 in cruise, as many in a turn, and
two in five taxiing with the camera 3 m up; on the user's Mac it
cost 1.9 to 2.6 ms a frame (pacific-windy, golden-gate, downtown-low in
the hybrid scene, 2026-12-01). A cut, a scene set and the air changed
make it afresh, so the gallery's stills are drawn from tables made for
them.

All the tables are 16-bit floats. Every pass is a full-screen triangle
in a fragment shader but the scene's and the shadow maps. That,
and the meter's 8-bit pixel, were for WebGL2, which had no compute
shaders and could not read a float target back; since it was removed
they are free to change, and have not been yet.

- **Light is in physical units.** The scene shaders work in linear light:
  luminance in cd/m², illuminance in lux, surface colours as reflectances,
  in the three channels of linear sRGB. `render/shaders/common.wgsl` is
  the one place surfaces are lit.
- **The atmosphere** is Hillaire's, "A Scalable and Production Ready Sky
  and Atmosphere Rendering Technique" (EGSR 2020), with Bruneton's (2017)
  parametrisation of the transmittance table and his irradiance table,
  in `render/shaders/atmosphere.wgsl`. It was chosen over Bruneton's
  four-dimensional scattering tables because its tables are small, the
  per-frame ones cost a few tens of thousands of texels, and it holds
  from the ground to space without the precision problems of a 4-D table
  near the horizon. The air is spherically symmetric about the centre of
  a sphere fitted to the WGS 84 ellipsoid at the camera (its Gaussian
  radius of curvature), with sea level as its ground and its top 100 km
  above; the tables are indexed by height above sea level. What it is
  made of comes from the build (`sky/src/atmosphere.rs`, World below)
  and the weather: Rayleigh scattering by air of the day's density,
  ozone, and the haze's aerosol. The "once" tables are made again when
  the weather changes. The multiple scattering and irradiance tables
  are indexed by the square roots of height and of the sun's cosine
  either side of the horizon, so that their texels gather where their
  light changes fastest: near the ground, and as the sun goes down.
  Marches take steps that grow as the square of their number, short
  near the eye where the haze is.
- **Sixteen wavelengths.** Light through the air is carried at sixteen
  wavelengths, 400 to 700 nm every 20, and turned into the three
  channels of linear sRGB only where it leaves the air: the sky's
  light, the haze's, the sun's colour where it reaches a surface. At
  sunset the light crosses forty times the air it crosses at noon;
  three wavelengths, the method of Bruneton (2017), make the sun's
  disc at the horizon four times too bright and the
  twilight sky purple where it is blue, because the colour of light
  that has crossed that much air is not the colour of its three
  samples. Sixteen samples turned into colour by weights fitted to such
  light come within 0.2% in luminance and 0.0008 in u'v' of the whole
  spectrum from the sun 10 degrees up to 6 below, in clear air and
  haze; Spectral accuracy, below, says how this was chosen and is
  checked.
- **Light the haze lets through** from a surface is in three channels
  while the haze's transmittance is at sixteen wavelengths. Within each
  channel the wavelengths are weighted as the light a grey level
  surface at the far end sends back, lit by the sun and the sky there:
  at sunset reddened sunlight, of which the haze takes out the shorter
  wavelengths of each channel more.
- **The sun and the moon** are where `sky` puts them at the flight's
  time, lifted by refraction in the air at the camera. Their light
  reaches a point through the air to it (`lighting` in common.wgsl), is
  cut off by the earth's horizon there, and is dimmed for the part of
  the sun an eclipse covers. The moon's disc is shaded by the
  Lommel-Seeliger law and its brightness follows its phase; moonlight
  lights the world like a second, dim sun.
- **Sky light.** The ambient light on a surface is the sky's
  irradiance at its height and sun angle from the irradiance table, plus
  light from the ground below; a mirror sees the sky-view table. The
  sky's own light at night, airglow and faint stars, is the dark sky of
  Krisciunas and Schaefer (1991), brighter towards the horizon where a
  line of sight crosses more of the glowing layer, dimmed by the air
  along it, and lighting the air itself so that the horizon of a
  moonless night is not black.
- **The stars** are the 9,096 of the Yale Bright Star Catalogue, each a
  blur of a few pixels with the illuminance of its magnitude, its colour
  from its B-V index, dimmed by the air and outshone by the sky by day.
  They are placed by precession, nutation and the earth's rotation, and
  moved by their proper motions to the flight's date.
- **Water** (`render/src/water.rs`, `render/shaders/water.wgsl`) is a
  rough sea seen from far enough that a pixel spans many waves, as
  Bruneton, Neyret and Holzschuch (2010) draw it: a microfacet surface
  whose facets are the slopes of the waves. The slopes are Gaussian,
  wider upwind than across, with the mean squares Bréon and Henriot
  (2006) fitted to the sun's glitter over the world's oceans, which
  agree with Cox and Munk's (1954) within their errors; the wind is the
  weather's (`wind=` in the page's address, the weather menu). Each
  facet reflects by the Fresnel equations, with the index of sea water
  from Quan and Fry (1995), and hides others by Smith's masking.
  - *The sun and the moon* are mirrored by the facets that send them to
    the eye, the same function for each: their glitter, which spreads
    with the wind and stretches towards the eye as the light gets low.
    Its energy is held to the analytic integral in a test.
  - *The sky* is mirrored by eight facets, the nodes of a Gaussian
    quadrature over the facets seen that send the eye's ray into the sky
    (four along the line of sight, from a table made in `water.rs`, two
    across). Each reads the sky from the water: a table made once with
    the atmosphere's own scattering, for water at any height from sea
    level to 10 km and either light at any angle, so that it is the sky
    a camera on the water would see, horizon and sunset colours
    included, wherever on earth the water is. The sum is scaled to the
    exact share of an even sky that the sea reflects, from a second
    table. The night sky's own light is added along each facet's ray as
    `along` adds it to the sky.
  - *Light from below*: what goes into the water and is scattered back
    out, by Gordon et al. (1988) from the absorption and backscattering
    of sea water (Pope and Fry 1997, Morel 1974) and of phytoplankton
    (Bricaud et al. 1995, Morel and Maritorena 2001) at the world ocean's
    median chlorophyll, 0.2 mg/m³: the deep blue of open ocean.
  - *Waves* (`render/src/waves.rs`) are drawn where the picture can
    show them, and the statistics carry what it cannot. Their spectrum
    is Elfouhaily et al.'s (1997) for the weather's wind and the fetch,
    the distance the wind has blown over water to each point: a map of
    it is made with the heightfield, from the tiles' water, so the bay's
    sea is short and young and the open Pacific's long. The spectrum's
    shape is theirs; how much slope it holds is held to Bréon and
    Henriot's measurement. Eleven octaves of wavelength, 512 m down to
    25 cm, are each a tile baked in the build (`waves::tiles`,
    `//assets/waves:tiles`): 256 texels square and eight of the band's
    longest waves across, every plane wave of the octave that is
    periodic over it (some 300) at the spectrum's amplitudes, with
    phases from the stream `WAVE_PHASE`, twice over, spread evenly and
    aligned with the wind, which the shader mixes for the spreading
    where it is. A pixel reads three texels of a band instead of
    summing 32 waves. Each band's tile is turned from the wind by its
    own angle, a multiple of the golden angle, so no two bands repeat
    along the same lines: a band's tile repeats every 16 of its
    shortest waves, under the coarser bands' waves, and the sum of the
    bands a pixel draws never repeats. The tile is read in regions of
    the noise lattice a tile across, each from a place of its own and
    turned by an angle of its own within 0.2 rad, mixed over a sixteenth
    of a region at its faces so as to keep the variance: a tile holds
    its waves on a lattice of wavevectors, and read 16 tiles to a region,
    unturned, the sea seen from above was wallpaper, the tile repeating
    and every region's waves on one lattice (2026-12-01:
    `//gallery:sea_spectrum_test` holds it). The turn moves the slope
    variances along and across the wind by at most sin² 0.2 of their
    difference. A band slides downwind at its group speed and its phase
    turns, the dispersion relation to first order about the band's
    middle, within 1.5% downwind; so the same place at the same time
    has the same waves from any camera (`waves::tests`), and the
    waves' groups travel. A band is drawn where a
    pixel is under an eighth of its shortest waves and fades out by a
    half, and what is drawn is taken out of the slope variance the
    pixel is shaded with: where nothing is drawn the sea is exactly the
    statistical one, and the mean light of a patch of drawn waves is
    the statistics' within 8.5% for the sky and 7% for the sun at
    every distance (`waves::tests`, the means of twelve patches). The
    drawn waves shade brighter than the statistics: with every band
    drawn, at 20° below the horizon the sky 7% and the sun 2 to 6%, at
    45° the sky 1% and the sun 3%; a simplification, from the drawn
    slopes being a sum of finitely many waves, not quite Gaussian, and
    from the shadows the drawn waves cast on each other, which the
    rough surface each point is shaded as does not know of. The eye sees more of the faces of
    waves turned to it and none of their backs: each point's slope along
    the line of sight is moved to the slope that has the same share of
    what is seen.
  - *Whitecaps* cover the fraction of the sea Monahan and
    O'Muircheartaigh (1980) measured for the wind, on the crests of the
    drawn waves, where the sea, drawn and not, is highest; with Koepke's
    (1984) effective reflectance, 22%, falling into the red as Frouin
    et al. (2001) have it.
  - `//app:water_test` holds the drawn sea to the drawn sky it mirrors,
    integrated over the slopes by brute force, in a calm and in 20 kt.
  - *Its own draws.* A tile's triangles are drawn by three shaders:
    land with the land's alone, open water (every vertex all water)
    with the water's alone (`render/shaders/water_pass.wgsl`), and the
    shore's, part of each, with the terrain's with the water's in it
    (terrain.wgsl, `SHORE`). A tile that is partly water has its
    triangles sorted into the three when it is first drawn at the
    strides of its quadrants (`terrain::split_triangles`, `Shores` in
    render/src/gpu.rs): three draws a tile, no triangle drawn twice. A
    GPU gives every fragment of a shader the registers its longest path
    needs; with the water's code in the terrain's shader every fragment
    of land and sea paid for it, whatever it drew. On 2026-11-30, on the
    M1 Pro at 3024 by 1724, the open Pacific (`pacific-windy`) took
    275 ms a frame so and 34 ms drawn this way; switching the water to a
    flat colour at run time had saved nothing. The water's parts can be
    timed apart with `-- time --step` (not the survey, whose steps are
    too short for a shader made again), each left out of its shaders
    (`WATER_VARIANTS`): `mirror=1` (one of its eight samples of the
    sky), `mirror=even` (the sky a constant), `foam=off`,
    `water=noclouds`; and switched as it runs, `water=flat`,
    `waves=off`, `mirror=4` or `2`, and `waves=1` to `7` of its bands.
    On 2026-12-01, on the M1 Pro in the hybrid scene, the water was 18
    to 19 ms of `downtown-low` and `ksfo-final`: its waves 9 to 10, the
    mirror's sky 3, the foam 1.5, the sun's glitter 1, the rest of its
    shading under 7. The mirror's 3 ms are its eight reads of the 3-D
    table of the sky from the water, scattered across it: placing the
    samples without their arc cosine and square roots made it slower,
    not faster; the shadowing between facets costs nothing; and the
    eight samples of a pixel are almost never within a texel of each
    other (of some two million pixels of water, about five), so one
    read at their mean is not the same. Reading the water's and the
    waves' tables from a storage buffer rather than a uniform changed
    nothing. Of the rest of its shading (`water=noshadows`, `noseen`,
    `fixedfetch`, `fixedreflectance`, each left out of its shaders), its
    own shadows were 1 to 2 ms (2 by downtown), the slopes moved to the
    ones the eye sees 0.6 to 0.8, the fetch's lookup and the reflectance
    table under 0.5 each; mipmapped tiles of the waves, read at the
    level of the pixel's footprint, saved 0.3 ms at most. The water's
    fragment, its waves and its shading in one, was at the GPU's
    register limit: one more value held through it (`registers=probe`)
    cost 0.8 to 1.3 ms, and one more through the waves and the mirror
    had once cost 3 to 4 (water.wgsl, `water_surface`). So the sea's
    state, the drawn slope, the drawn waves' slope variances and the
    whitecaps' share, is worked out in a pass of its own before the
    solid pass, over the open water alone, into 10 bytes a pixel of
    16-bit floats (a slope to 2^-11 of itself, under a thousandth of the
    sea's spread of slopes); the solid pass shades from one read of it
    (`render::gpu::sea_split`, in the hybrid scene). On the M1 Pro at
    the board's views that and the corners' turns from their tangent
    made the frame 1.6 to 2.6 ms faster (2026-12-01). Drawing the land's
    depth first in that pass, so as not to work out the sea it hides,
    was no faster. A pass for the whitecaps alone would not do: their
    elevations come from the same reads as the slopes. The pass is
    skipped where no open water is drawn, which in the gallery is one
    scene of 125 (`tahoe-starlight`): nearly every view of the Bay Area
    has the bay or the ocean in it.

    After the split (main, 2026-12-01, the M1 Pro at the user's canvas,
    `ksfo-final`, `downtown-low`, `pacific-windy` at 31.3, 35.3 and
    22.1 ms), each part as the frame's time without it:

    | part | switch | ms |
    |---|---|---|
    | the waves: the sea-state pass's bands | `waves=off` | 9.2, 7.1, 7.8 |
    | the shading, all of it | `water=flat` | 11.5, 8.0, 7.0 |
    | the mirror's eight samples less one | `mirror=1` | 4.8, 4.8, 4.2 |
    | the foam's share and its elevations | `foam=fixed` | 1.8, 1.4, 1.2 |
    | the water's own shadows | `water=noshadows` | 0.9, 1.3, 1.1 |
    | the sun's and the moon's glitter | `water=noglitter` | 1.0, 0.6, 0.7 |

    Neither fragment is at the register limit now: one more value held
    through the sea's pass (`registers=probesea`) or through the
    shading (`probewater`) costs nothing. The slope moved to the one
    the eye sees was worked out in the shading, which was at the limit
    (`probewater` +0.2 to 0.6 ms), and is now worked out in the sea's
    pass: the limit is gone, the time the same.

    What was tried and did not pay, each exact: the blend's corners in
    a form of their own where the zone is crossed on one axis alone
    (0 to 0.4 ms slower, `wip/straight-corner` the like for the first
    corner: 0.2 to 0.4 ms, within the drift); the waves' tiles
    mipmapped and read at the footprint's level (0.3 ms at most); the
    tables from storage buffers rather than uniforms (nothing); the
    mirror's samples read once at their mean (not the same picture:
    its eight samples almost never share a texel), or placed without
    their arc cosine and square roots (slower); the bands' range from
    one log2 and their regions' keys from the CPU (1.7 to 2.0 ms
    slower: it took the water's one fragment, as it then was, over the
    register limit); the sea's whole
    elevation variance worked out after the bands rather than held
    through them (nothing).

    What would pay and changes the picture, for the user to choose
    (each the frame's time saved at the three views, after the split
    but the faint bands, measured before it):

    | lever | ms | what it changes |
    |---|---|---|
    | the mirror with four samples (`mirror=4`) | 1.8, 2.1, 1.7 | the sky mirrored by rough water, a little noisier |
    | with two (`mirror=2`) | 2.8, 3.2, 2.6 | more so |
    | with one (`mirror=1`) | 4.8, 4.8, 4.2 | the mirror one facet's sky: rough water as if smooth |
    | each region's nearest corner alone (`waves=onecorner`) | 3.3, 2.7, 2.7 | seams where regions meet |
    | the faint bands left unread while they hold under 1% of the drawn slope variance (`faint=1`, `t3/faint-bands`) | 1.9, 0.6, and 2.6 slower at `pacific-windy`; 1.4 at `bay-low-glitter`, 1.0 at `user-4` | the finest drawn waves left to the statistics where faint; reads a pixel 28 to 13 at `ksfo-final` |
    | the foam's share a constant (`foam=fixed`) | 1.8, 1.4, 1.2 | no whitecaps where the sea's crests are |
    | the corners' hash a cheaper one (`waves=cheaphash`, before the split) | 0.5 to 0.6 | another pattern of regions, not the `noise` crate's |
- **Clouds** (`render/shaders/clouds.wgsl`, `cloud_weather.wgsl`,
  `cloud_march.wgsl`, `cloud_resolve.wgsl`, `composite.wgsl`; World,
  "Clouds"). The clouds are a field of cloud water, the `clouds`
  crate's, in the manner of Schneider's Nubis (Schneider and Vos, "The
  Real-time Volumetric Cloudscapes of Horizon Zero Dawn", SIGGRAPH 2015
  course "Advances in Real-Time Rendering"; Schneider, "Real-Time
  Volumetric Cloudscapes", GPU Pro 7, 2016; "Nubis: Authoring Real-Time
  Volumetric Cloudscapes with the Decima Engine", SIGGRAPH 2017; "Nubis,
  Evolved", SIGGRAPH 2022) and lit as Hillaire's (2016, 2020): marched
  at a quarter of the picture's size each way, a ray for each block of
  4 by 4 pixels a frame, kept from frame to frame at the full size, and
  laid over the scene where it is tone-mapped.
  - *The noise* is two periodic 3D textures the build makes from
    `noise` (`clouds::tables`, `//assets/clouds:noise`, pinned by its
    SHA-256 in `//assets/clouds:noise_test`), loaded by the page with
    their mipmaps: the shapes, 128 texels to a side, red Perlin-Worley
    and green to alpha sums of inverted Worley noise each twice as fine;
    and the detail, 32 to a side, three such sums finer still. They
    repeat; each layer sees them from a place of its own, and the
    weather map, which does not repeat, decides where cloud is.
  - *The weather map* (`cloud_weather.wgsl`), drawn every frame, is each
    layer's cover on a grid 512 texels and 300 km across about the
    camera (`clouds::field::WeatherGrid`); the kind and the heights are
    the METAR group's. The march reads it between texels, and so does
    the crate, from the same texels.
  - *The field* is `clouds::field` function for function, from the same
    setup packed into a uniform (`render/src/clouds.rs`), and
    `//clouds:wgsl_test` holds the shader to the crate on the GPU,
    weather map and all: what the instruments report is what is drawn.
    A column is where the shapes' red at the layer's base clears the
    threshold the cover sets; a cumulus's crown rises as its strength,
    a dome with a flat base; the billows push its top and its sides out
    and in; the detail erodes its edges, in wisps low down and billows
    high up (Nubis's height gradient), on the GPU only. The columns are
    read through a tricubic B-spline in eight filtered reads (Sigg and
    Hadwiger, "Fast Third-Order Texture Filtering", GPU Gems 2, 2005):
    a tower's outline is a contour of its column, and a linear filter's
    crease at each texel, or a smoothed filter's flat, is a terrace on
    every flank. What the eye sees has the spline; the light and the
    shadows, which see clouds as softly as their samples are apart, read
    the columns linearly, and the shadows leave out the billows.
  - *The march* (`cloud_march.wgsl`) follows each ray through the spans
    of it within a layer, up to the scene's pixel it goes through: long
    steps through clear air, shorter ones near a column (the linear
    filter's strength says how near) and short ones in cloud, all a share
    of the distance; a long step that finds cloud is made again in short
    ones from the last sample that found none, the surface found by
    halving three times, and the samples into the cloud go on from it.
    Distant spans offset their first step from pixel to pixel and turn
    to turn (interleaved gradient noise moved on by the golden ratio,
    Jimenez 2014), so the resolve averages where samples land on a thin
    edge. Spans starting within 36 m begin at their entry with short
    steps. This covers the fog between the eye and nearby geometry, even
    when the scene clips the ray within its first step. In cloud, a short
    step grows up to three times as less of what is behind still shows.
    Inside a cloud,
    where the column is far enough past the threshold for the linear
    filter's to give the same, the spline is not read.
    At most 128 samples a ray, four more where it comes into a cloud,
    and the cloud's noise read at the level of detail a sample sees.
  - *The light*: the sun and the moon through the clear air to each
    sample, dimmed by the cloud towards them: four samples in a cone
    that widens away from the sample, each softer than the one before,
    and one far along it for the shadow of other clouds (Schneider
    2016); two and the far one where less than 0.7 of what is behind
    still shows. A ray ends where less than 0.03 does.
    Light scattered many times as Wrenninge, Kulla and Lundqvist's
    octaves ("Oz: The Great and Volumetric", SIGGRAPH 2013), each with
    half the extinction, scattering and asymmetry of the one before; a
    phase function of two Henyey-Greenstein lobes, the forward one
    making the silver lining of a thin edge before the sun; Beer-Powder
    (Schneider 2015): a sample's light times twice the share of it its
    own density keeps, 1 - exp(-2 σ 40 m), which darkens edges and
    creases seen with the sun behind, let go of towards the sun. Light
    from everywhere else is taken as even: from above, what the cloud
    above lets through diffusely; from below, what the cloud below
    reflects and the ground. Hillaire's energy-conserving integral over
    each step.
  - *Kept from frame to frame* (`cloud_resolve.wgsl`). Each frame each
    block of 8 by 8 pixels has one ray, through the pixel whose turn it
    is in an 8 by 8 Bayer matrix, and through a place within that pixel
    of its own each turn (the R2 sequence). Every pixel is what the
    frames before found there, reprojected: the pixel's ray to the
    clouds' distance there in the frame before is a place, and where
    the frame before's camera saw the cloud now there, which the wind
    has carried since, is where it is read, through a Catmull-Rom filter
    held within the four nearest texels (Karis, "High Quality Temporal
    Supersampling", SIGGRAPH 2014), which neither blurs what it moves
    nor lets its overshoots grow. A texel of the frame before is taken
    only where the scene behind it is at the distance the pixel's is
    now, or was and is behind the clouds it holds: what comes out from
    behind something nearer, or moves in front, is not ghosted. On its
    turn a pixel's own ray joins the mean of its rays, of all of them
    while the camera is still and of the last seven or so while it
    moves. The resolve weights history distances by how much cloud each
    sample found. Near a moving foreground edge it discards history whose
    transmittance differs substantially from the current compatible rays.
    During a crossing, the current rays get more weight as the camera's
    travel grows relative to the distance of the visible cloud. Fast
    turns also give the current footprint a share of up to 30%.
    The spatial filter weights rays by screen position and by the
    scene distance they marched to. It rejects large depth jumps before
    normalizing the weights and searches up to two blocks away when the
    bilinear footprint has no compatible rays. An unsupported estimate
    cannot seed history. The picture settles in 512
    turns, eight rays a pixel (`Renderer::clouds_settled`), which a
    still waits for. A still picture that is complete, with nothing
    moved since the frame before, has its turns marched back to back,
    sixteen to a frame, each with its own uniform and submit as a frame
    of its own would have them, so that it settles in 32 frames
    rather than 512: the same rays, and the same clouds kept
    (`View::clouds_back_to_back`). The clouds are kept as exposed light,
    so a still keeps none of them from before its picture is complete,
    nor across a change of its exposure: they are gathered again from
    their first ray at each exposure on the way, the meter reads only
    frames whose clouds have settled, and the still's clouds hold
    nothing of the exposures the meter passed through. Kept across them,
    they carried the old exposures' light, rescaled or, once settled,
    not even that, and a still's clouds and exposure depended on how
    many frames the way took. A clear sky runs none of the
    clouds' passes, and their targets are a texel each, in memory and
    in what a frame writes; settled, while the camera, the exposure and the
    time stay exactly as they were, the clouds kept are kept as they
    are, and the march's turns count from when keeping began, so that a
    still is the same picture whenever it is taken. With the camera or
    the weather jumping, the clouds kept are dropped, and on every cut
    the page makes (`repicture`, and another scene in the loaded page,
    `rescene`): the gallery's scenes follow each other in one page, and
    two of the same weather and place would otherwise carry one's
    clouds into the other. A still that has rested is redrawn when the
    weather's clouds change (`resting`'s print has them).
  - *Aerial perspective*: the haze between the camera and a cloud is
    the haze volume's at the cloud's distance, weighted by what it hides.
  - *Over the scene.* The tone curve's pass and the meter take each
    pixel's texel of the clouds and lay it over the scene's light. With
    no cloud nothing at all changes.
  - *What clouds do to the rest.* The sky's light on everything is what
    the layers above let through, with the sunlight they spread
    (`cloud_light`): the two-stream transmission of a conservative
    layer, 1 / (1 + 3/4 (1 - g) τ) for droplets' g = 0.85 (Bohren,
    "Multiple scattering of light and some of its observable
    consequences", Am. J. Phys. 55, 524, 1987), for the share of the sky
    each covers. The sun's own light on the ground, the water and the
    landmarks is dimmed by the clouds' shadow, marched from the
    heightfield's ground towards the sun every frame in the sun-shadow
    pass, six steps of the columns; on the aircraft by the CPU's march,
    once a frame. The haze volume and the sky are lit through the layers
    above each point on average: the direct light dimmed as the layers
    dim it, and the light they spread added as even light, so that under
    an overcast the haze is the deck's grey and far land fades into it.
    The ground the sky's table draws beyond the terrain is lit the same
    way. A mirror, the sea's and a surface's, sees the clouds' base as
    much as they cover the sky. The light meter reads the clouds over
    the scene and the sun through them at the camera, so the exposure
    follows a flight into cloud and out.
  - *What they cost* (`//gallery:gpu_time`, now `//gallery:bench_worker`, the worker's RTX 3060, 1280
    by 720, each scene with its clouds and without): see Performance,
    "The clouds' cost".
- **Haze.** Terrain and aircraft are seen through the aerial-perspective
  volume: what the air scatters into the line of sight is added and what
  it scatters out taken away, per channel. The haze itself is weather
  (World, below).
- **Shadows.** The terrain's shadows come from a heightfield around the
  camera, two levels of 256×256 heights 60 m and 480 m apart (15 and
  123 km across), made from the loaded tiles (`app/src/heightfield.rs`)
  whenever the camera has moved 2 km, and marched towards the sun every
  frame over the curved earth. It stores the clearance a point needs
  above the ground to see the sun, and the ground's height, so the same
  table shades the ground, the aircraft, and the landmarks and buildings
  by their own height above the ground under them (`above_ground`,
  common.wgsl). Until 2026-11-29 a landmark's was its height above the
  ground under the camera, which put the houses of a valley below a
  hillside camera in the hill's shadow, sky-lit only. The aircraft casts its shadow, on itself and the
  ground, from a shadow map fitted to the sphere that holds it. This is
  instead of cascaded shadow maps of the terrain, which would draw its
  quarter of a thousand tiles and two million triangles again every
  frame. What it misses: terrain finer than 60 m does not cast shadows,
  nor terrain more than 46 km towards the sun.
- **The landmarks' shadows** (`render/src/shadow.rs`,
  `render/shaders/landmark_shadow.wgsl`, `landmark_shadow` in
  common.wgsl) fall on the ground, the water, the aircraft, other
  landmarks and themselves, from five cascaded shadow maps: cubes about
  the camera reaching 25 m, 150 m, 900 m, 5.4 km and 24 km along each
  axis, 2048 texels across, so 2.4 cm to 23 m a texel, the landmarks
  drawn into each from the sun. A point is shaded from the finest
  cascade that holds it, nine compared taps of its depth a texel apart,
  blended into the next over the outer part of each and to nothing over
  the outer part of the last.
  - *Still as the camera moves.* A cube's size depends on nothing that
    turns with the camera, its axes on the sun and the earth, and its
    centre moves in whole texels, reckoned in the earth's axes in f64:
    a point of the world lands on the same place in a texel from every
    camera, and the edges a map draws do not crawl
    (`the_texels_stay_where_they_are_as_the_camera_moves`). Cubes about
    the camera, not about the slices of the frustum they serve: with the
    cockpit's 70 degrees the sphere about a slice is the larger.
  - *Thin parts.* In the camera's picture a part thinner than a pixel is
    widened to one and drawn as much fainter; in a shadow map, the same
    to a texel (`widened` in `parts.wgsl`, shared by both). A part drawn
    whole goes into the depth; a faint one, which a depth cannot hold,
    into a second layer, the share of the sunlight let through,
    multiplied over every faint part in front of the nearest whole one
    and tested against it. So a pole's shadow on the deck from 2 km is a
    faint band, as the pole is a faint line, and like the pole it
    neither flickers nor pops. A faint part takes out of its own light
    what it let through itself, or it would shade itself.
  - *Who casts.* The page hands the renderer every landmark near enough
    for its shadow to be in a cascade, in sight or not, at the level of
    detail its distance asks for, which is the level it is drawn at when
    in sight (`app/src/landmarks.rs`). At upload the renderer groups nearby
    triangles and bounds their positions and widths. A shadow pass is
    submitted when a group's shadow can reach the camera frustum inside
    the cascade and its projected coverage can affect that pass. A caster
    towards the sun from the cube can still shade a visible receiver.
    Each cascade draws the surviving landmarks together, once for whole
    parts and once for faint parts. Camera and shadow draws share vertex
    and index storage. A single caster uses its own range directly.
    When membership of a multi-caster pass changes, the GPU copies four
    bytes per index into draw order. The next frame with the same list
    reuses it. Changes to the camera position only update the offsets
    while membership stays the same. A landmark of many placed instances
    (the trees) is bounded in runs of 32 instances, judged run by run;
    the runs that cast are copied, when they change, into one buffer of
    instances per cascade and kind of draw, and every landmark of the
    same prototype (all the Bay Area's broadleaf tiles share one) is one
    draw from it: each instance names its landmark's slot, which places
    it. Before, each tile's runs were a draw of their own, 292 shadow
    draws in `palo-alto-towers`; now 14.
  - *Not shading oneself.* What is in the maps, the landmarks, is pushed
    back from the sun as it slopes away from it when drawn, and looked
    up a texel out along its normal as far as it slopes from the
    sunlight (Holbert's normal offset). The terrain, the water and the
    aircraft are in no map and are looked up where they are.
  - *Flicker,* measured with the clips (Clips, above), with the
    aircraft hidden, against the same scenes with these shadows off:
    the share of pixels that flicker is the same to a few tenths of a
    percent (`kpao-ramp` rolling along the hangars 9.4 and 9.7,
    `dumbarton-low` over waves 7.3 and 7.5, `kpao-above`,
    `kpao-downwind` and `dumbarton-south` 1.29, 0.36 and 0.22 with and
    1.29, 0.36 and 0.25 without).
- **The aircraft's shadow**, on itself, the ground, the water and the
  landmarks, is from its own map. The landmarks' shadows fall on it.
- **Landmarks** (`render/src/landmark.rs`, `render/shaders/landmark.wgsl`,
  `materials.wgsl`; Landmarks, below) are meshes a generator made, lit
  by `lit` like everything else, with the sun's and the sky's light and
  the haze worked out at their vertices as the terrain's are, in the
  shadow of the hills, of the aircraft and of the landmarks.
  - *Thin parts fade by what they cover.* A pole is 0.25 m thick and
    from 20 km the whole bridge is a tenth of a pixel. Every vertex
    carries the cross-section it is part of; where that comes to less
    than a pixel as seen, the vertex shader widens it to a pixel, across
    the line of sight only, and the fragment is drawn as much fainter.
    Under a sixteenth of a pixel a part fades out and is gone, and from
    there a level of detail may leave it out. So nothing pops and
    nothing shimmers; a far bridge is a faint line, as it is to an eye.
    The draw blends, after the sky, and still writes depth. A widened
    part is brought forward in depth by as far as its widening would
    put it under level ground, or the ground would hide half of it.
  - *Materials* are a small library shared by every landmark: asphalt
    with painted lines, concrete, painted steel, galvanized steel, with
    published reflectances and weathering from the `noise` lattice
    (stream `WEATHERING`). A mesh names a material at each vertex and
    gives two texture coordinates in metres, along and across; painted
    lines are drawn from a table of offsets, stripes and colours by the
    share of each pixel they cover.
    Regional decks take a concrete riding surface from the carriageway's
    OpenStreetMap surface tag. Dumbarton uses the inventory's item 108A
    (monolithic concrete). The decision applies to the traffic strip only.
    The same measured or mapped stripes follow the deck in either material.
    San Mateo's two concrete carriageways and the asphalt on the Golden Gate
    and Richmond crossings illustrate the distinction. An unspecified road
    still uses aged asphalt. [FHWA coding guide, item 108](https://www.fhwa.dot.gov/bridge/mtguide.pdf).

    Golden Gate steel uses the district's International Orange, converted
    approximately from its published CMYK. The Bay Bridge's grey western
    steel and white eastern steel, Richmond's grey trusses and San Mateo's
    painted girders use estimated reflectances. KGO and Sutro retain their
    surveyed band boundaries and aviation orange and white. Coit retains its
    modelled concrete flutes and its white floodlight. Paint gloss, concrete
    tone and broad variations in the coats are estimates for all of them.
    [District colour specification](https://www.goldengate.org/bridge/history-research/bridge-features/color-art-deco-styling/).
  - *Roads* are not landmarks: they are drawn by the terrain's shader
    (Roads, below).
  - *Ambient occlusion, baked.* The sky's light on a vertex is the share
    of the sky it sees past the landmark itself: under a deck, little;
    in the corner of a girder's web and flange, at a column's foot,
    between rows of hangars, less. The build works it out for every
    vertex of every level of detail from that level's triangles
    (`landmark/src/occlusion.rs`): 128 rays on a fixed spiral over the
    hemisphere the surface faces, as many in each part as the cosine
    law gives it, through a bounding volume hierarchy; of those that go
    upwards, the share that leaves the landmark. A floor under a deck
    10 m wide and 10 m up sees 0.553 of the sky, as the view factor of
    an endless strip says (`under_a_deck_little_of_the_sky_is_seen`).
    It is kept in the mesh, a byte a vertex (`landmark::mesh`), and the
    generator's own estimate, a deck taken as endless and level, is
    only its first draft. About two minutes of the build for the bridge,
    once.
- **Exposure** follows a light meter, as an eye adapts
  (`render/src/metering.rs`). The meter, read back a few frames late,
  gives the picture's log-average luminance and the illuminance where the
  camera is. The eye adapts to the first, but never to less than the
  middle grey that the second gives by ISO 2720, so that black space
  behind the earth or a night sky does not set it, nor a frame full of
  white paint. By day that luminance is exposed to the tone curve's
  middle grey. By night the picture darkens as the eye's sensitivity
  stops keeping up with the light: by the threshold-versus-intensity
  curves of rods and cones of Ferwerda et al. (1996), three quarters of
  their darkening taken, so that a moonless night is darker than a
  moonlit one, both darker than day, and the moonless one is still in
  sight on a display. Flying, the exposure follows over a fraction of a
  second; in a still picture it jumps there, and the page says the
  picture is settled only once it has. The meter reads light as it was
  exposed, and a frame drawn far from the right exposure loses the dark
  of a night in the scene's 16-bit floats, so each reading is taken
  with the exposure and the number of the frame it is of: the exposure
  has settled when a frame drawn at it reads as asking for it, and
  readings of frames from before the picture last changed are dropped.
  The meter reads the picture with the lights drawn as points (Night)
  at their mean over their flashes, and the land's lights at their mean
  rather than as the sparse points they are drawn as: every surface
  writes the luminance it shows, exposed, beside its distance in a
  second target, every light adds its core and glare at its mean, the
  aircraft's own included, and the meter reads that, so the same
  picture reads the same at any exposure and at any moment of a flash.
  A turn of the view by a pixel would otherwise change which of the
  land's lights fall on the meter's grid. What the lights add, and the
  ground the aircraft's landing and taxi lights light, is written apart
  too, and its mean over the middle of the picture, the fovea's 2
  degrees where the eye looks, is added to the floor the light where
  the camera is sets: an eye near bright lights adapts to them however
  dark the rest of the picture is, but by the veil they lay where it
  looks (Holladay's and Stiles's measurements, CIE 146), not as if their
  glare filled the field. Taken over the whole picture, the few pixels
  of a light's core counted some 250 times their share, and the short
  final of `kpao-short-final-night` adapted to 0.49 cd/m², nine
  tenths of it the runway lights', two stops darker than the final a
  kilometre out; over the fovea it adapts to 0.053, the floor's 0.052
  and the lights' 0.001, within a seventh of a stop of the final.
  At night the meter also reads the log-average luminance of the
  brightest 2% of its grid's cells, each cell's mean luminance over 8
  by 8 points of it, worked out in a pass of its own, a fragment a cell
  (`CELLS` in meter.wgsl): not the brightest single points, which set
  the exposure by whether a point fell on a lit window or beside it, so
  that the same light drawn by a coarser level of a city's tiles moved
  the exposure by 8% and a city's light kept far away darkened
  `bay-moonlight` by 4.8 levels. It is an average and not a
  histogram's bin, so that it does not jump as points cross a bin's
  edge and a still picture always settles. It leaves out the light the
  aircraft's own landing and taxi lights throw, whose pool, grazing the
  runway, would set it by how the aircraft sits on its gear, and the
  steady lights' cores and glare, which fall off so steeply that the
  few points of the grid in them would set it by where, to the pixel,
  the light is; both are written apart. The exposure is held down so
  that it is exposed to no more than 1.0, which the tone curve takes
  to 0.62 of white: so a town seen from 20,000 ft at night is not
  white, its warm light's red short of clipping. How much of that is
  taken goes with the darkening of night, none by day, where the sun
  and its glitter are the highlights the curve's shoulder is for.
  So where a still picture settles follows from the scene alone, not
  from how many frames late the readings came back: from the default
  exposure, where every still starts, it steps on each reading of a
  frame drawn at the exposure it has to what that reading asks for,
  until one asks for the exposure it was drawn at, within 0.004 EV,
  about what the meter resolves (`render/src/metering.rs`, `FIXED`),
  or for the one it has just left: the meter reads a hair differently
  at two exposures a hair apart, and at night, the lights' veil read
  apart, a still asked for each of two from the other and never
  settled. The way is the scene's, and so is where it ends. A live
  picture settles while a frame's reading agrees with its exposure
  within 0.02 EV; lights that flash count at their mean over their
  flashes, so flashing keeps no picture from settling. Anything that
  changes what is drawn (the
  glow field, the heightfield's shadows, the marine layer) unsettles
  it until a frame drawn since agrees. Every picture and record of the
  gallery comes out the same, to the byte, drawn again, and drawn in
  a page of its own as in a batch. A change that is a
  cut rather than something seen to happen (a new time of day,
  temperature or pressure from the weather menu, another aircraft, a
  new start with 1 or 2) starts the picture afresh, paused or not: the
  page says at once that it is not settled, readings of the frames
  before are dropped, and the first reading after sets the exposure at
  once, as on a page just opened (`repicture` in `app/src/lib.rs`).
- **Night vision.** In dim light colour fades and turns blue, as the rods
  take over from the cones (Krawczyk, Myszkowski and Seidel, 2005), in
  `render/shaders/tonemap.wgsl`. It changes colour, not brightness.
- **Tone curve.** `render/shaders/tonemap.wgsl` maps the exposed scene to
  the display with Stephen Hill's fit of the ACES reference rendering and
  output transforms, then encodes it as sRGB. Below 2.1 stops under
  middle grey the fit's toe, which reaches black 6 stops under, is
  replaced by a straight line through it, so that night is dark and not
  black.
- **The scene's target** holds light already multiplied by the
  exposure, which keeps the sun's disc within what 16-bit floats hold and
  a night sky above where they lose precision, and compressed as
  c / (1 + max(c)) (Karis, 2013), so that the four samples of a pixel
  average as they will be shown. The sky's discs, the sun and the moon,
  shaded once a pixel, are mixed with the sky by how much of the pixel
  they cover in that form too: a disc thousands of times brighter than
  white has an edge, not a block of white pixels.
- **The hybrid scene** (`samples=hybrid`, the default since 2026-12-01;
  `render::Tuning::hybrid`; `samples=4` draws the whole scene with four
  samples a pixel as before, `samples=1` with one). On the M1 Pro at 3024 by 1724,
  four samples a pixel cost the terrain's shading nine times one
  sample, flat-shaded terrain three times, the pavement thirteen, where
  a full-screen pass cost the same (2026-11-30, `-- time` steps
  `samples=1`, `narrow=`, `detail=`, `prepass=on`): every triangle that
  covers any sample of a pixel shades it, and the terrain's triangles
  are a few pixels each, so the dear shaders paid for every edge. The
  hybrid draws the solid surfaces (the pavement, the terrain, the open
  water, the shore, the sky and the stars) with one sample a pixel,
  their depth kept; then, over a four-sample depth primed from it by a
  full-screen draw, what is thin or has edges the eye follows (the
  buildings, whose cover is a sample mask, the aircraft, the
  landmarks and the bridges); lays that, resolved, over the solid
  surfaces in the compressed form the target stores, colour and
  distance alike; and over that draws the lights, with one sample a
  pixel, as the one scene pass draws them: screened over it, what the
  meter reads of them added, their cores among it, so that the night's
  exposure is as with four samples. Each light's whole quad is shown or
  hidden by what is at its own place: the solid surfaces' depth there
  (the farthest of the 3 by 3 pixels about it, as the glare's splat
  reads the scene's distance), and what the thin pass covers in front
  of it. Hidden pixel by pixel, as the one scene pass does, the ground
  beside a light, nearer than it, cut its veil, which is in the eye:
  with one sample a pixel the meter read three fifths less of the
  runway lights' veils on kpao-final-night's final than with none
  hidden, and the exposure went round four values for good, the
  page never settling (2026-12-01; `//gallery:sequence_test`, its
  evening ramp and then that final in one page). With four samples the
  quads are still hidden pixel by pixel, which reads two fifths less
  (World, "What is still simplified"). `//gallery:hybrid_test` holds
  the hybrid to the four-sample pictures at the user's canvas at
  night (kpao-runway-night, ksfo-final-night), at a skyline
  (downtown-san-francisco), a shore (golden-gate) and wires
  (sutro-tower): a share of pixels and the mean, which at
  kpao-runway-night may move a level, since the wingtip lights' glare
  lies over the wing tips in the hybrid, as in the eye, where four
  samples cut it. On the Mac: kpao-runway
  90.5 ms a frame to 20.5, user-4 191.8 to 57.0, ksfo-final-night 367 to
  75; the cables and the masts as with four samples; the skyline of
  hills, drawn with one, stair-stepped (`:samples_4`, `:samples_1`,
  `:samples_hybrid` and `<scene>.cliphybrid` in the gallery).
- **Depth** is reversed with no far plane: 1 at the near plane, 0.2 m,
  falling towards 0 at infinity, in 32-bit floats. That tells
  centimetres apart at the horizon and lets the GPU reject hidden
  fragments before shading them.
- **WebGPU only, at its default limits.** The device is asked for
  WebGPU's default limits and nothing more (`wgpu::Limits::defaults`),
  whatever the adapter offers: what draws on the RTX 3060 then draws on
  an M1 or any other device with WebGPU, and a pipeline that would need
  more fails on the worker as it would there. The bind groups are data
  (`group_entries` in `render/src/gpu.rs`), and
  `every_pipeline_is_within_webgpu_s_default_limits` counts every
  pipeline's textures, samplers and buffers in each stage, what passes
  between its stages, its targets' bytes a sample and the uniforms'
  sizes against the defaults: 16 textures to a stage is the one that
  binds, and the frame's group holds 14. To keep to it the haze volume
  is one table, the fetch is the marine layer's map's fourth channel,
  the clouds are one packed target, and the tone curve has no use for
  the frame's group.
  A browser without WebGPU, or whose WebGPU has no adapter to give, is
  told so on the page before the terrain or the aircraft is downloaded
  (`NO_WEBGPU` in
  `render/src/gpu.rs`), and nothing else happens; `//app:no_webgpu_test`
  holds the page to that.
- **Shader variants.** The scene's shaders are built a second time to
  count shading, where every fragment writes 1 instead of its colour
  (`COUNT`). The lines that differ are marked `#if NAME` / `#else` /
  `#endif` in the WGSL and chosen when the shaders are assembled
  (`render/src/shader.rs`).
- **Counts and times.** `Renderer::render` returns, for each pass of the
  frame, its draw calls and triangles, the bytes it writes and, on WebGPU
  with timestamp queries, the GPU time it took; for each draw, the size
  of its fragment shader; and the bytes held in render targets and in
  vertex and index buffers. The passes that run once are not in a
  frame's counts; their tables are in its memory. Times come back from
  the GPU a few frames late and are never waited for. The page shows the
  totals; Performance, above, says what is done with them.

Not there yet: ambient occlusion but the landmarks' own, above: none on
the ground, the water or the aircraft; the samples of the scene are averaged
before the tone curve, so an edge against something far brighter, such
as the sun's disc, is not smoothed.

### Making the pipelines

A start in a browser makes some fifty pipelines, each with a shader
module of its own. On an iPhone, the first visit after the shaders
changed spent 70 s on them, all of it on the first one awaited, and a
start that took longer looked stuck at "1 of 66". Three things make it
quicker and its progress true:

- **Each shader carries only what it calls** (`shader::shake`). A draw's
  shader is put together from whole files, `common.wgsl`, the
  atmosphere's and the clouds' among them, and an entry point uses a
  little of them: every top-level declaration its entry points do not
  reach is left out, and the comments, the line breaks kept so that a
  compiler's error points into the files as written. A start's WGSL
  went from 6.5 MB, 130 to 230 kB a pipeline, to 1.5 MB (transmittance's
  code from 122 kB to 2.9 kB; `gpu::tests::what_a_start_compiles`
  prints them). What is kept is the same program: top-level names are
  unique. Every variant the page is given is checked valid as it is
  built (`gpu::prepare`), and `//gallery:compare` drew the same as
  before. WebKit already writes Metal for one entry point's reach
  (Source/WebGPU/WGSL/Metal/MetalFunctionWriter.cpp), but parses and
  checks the whole module, once a module.
- **Pipelines are made aside** (render/src/aside.rs). WebGPU's
  `createRenderPipeline` returns at once but compiles before anything
  after it on the device's queue. In WebKit
  (Source/WebGPU/WebGPU/RenderPipeline.mm) the synchronous path
  compiles each stage's Metal library in turn on the GPU process's
  WebGPU thread and leaves the pipeline state's compile to the first
  draw with it, and the answers to error scopes come only once that
  queue is through; `createRenderPipelineAsync` compiles with Metal's
  asynchronous calls, several pipelines at once, the pipeline state
  with them, and answers each when it is done (WebKit 321042@main,
  2026-09-14: which Safari release first has it is not published).
  wgpu 30 does not call it, and has no way to take a pipeline it did not
  make, so the page takes the descriptor wgpu builds (a
  `createRenderPipeline` of its own on the device for that one call),
  gives it to `createRenderPipelineAsync`, and hands the browser's
  pipeline back to wgpu the same way. The start asks for the pipelines
  in the order a frame draws with them (`frame_order`), only those the
  scene draws, and the loading bar moves as each is made.
- **The other of day and night's variants** are asked for at the end
  of the start, not waited for (`Renderer::make_spare`).

Errors are read from the browser itself (render/src/scopes.rs): wgpu 30
panics on a `GPUInternalError` ("Unexpected error",
backend/webgpu.rs), which Firefox on a Mac gave for one of these
pipelines on 2026-12-05. Every refused pipeline is named, with the
browser's first line and its compiler's error lines (`brief`).

On the GPU worker's Chrome, which is shared and so a noisy proxy, a
cold start's device-to-renderer time was 11.9 to 14.8 s on main and
7.7 to 15.0 s with the above (three runs each; `//app:starting_test`),
the pipelines alone 3.9 to 12.6 s. That proxy says little about a
phone, whose Metal compiler is what took the time.

## World

The San Francisco vegetation prototype follows a 5.55 km corridor from the Presidio
across Golden Gate Park to the Sunset. Surveyed trunks and measured canopy share
terrain heights, spatial streaming and GPU-instanced near and far forms. Source
dates, placement limits and the repeatable flight are in
[the corridor notes](assets/vegetation/README.md).


The simulator is meant to cover the whole earth, so positions and heights
follow geodetic standards, and data in any other reference is converted
when it is built, never used as if it were the same.

- **Positions** are in WGS 84, specifically ITRF2014 at epoch 2010.0, which
  WGS 84 (G2139) matches to centimetres. The simulation runs in its
  earth-centred axes (ECEF).
- **Heights** are above the WGS 84 ellipsoid. Terrain tiles store them and
  the flight model integrates them.
- **Sea level** is the EGM2008 geoid, which lies up to about a hundred
  metres above or below the ellipsoid (32 m below it around San
  Francisco). Altitude, on the altimeter and for air density, is height
  above the geoid. The simulator loads the geoid as
  `assets/geoid/egm2008.geoid`, a 5 arc-minute grid that the build checks
  is within 0.5 m of the published 2.5 arc-minute model everywhere.

Source data is in various datums, and the tile build converts it:

| Source | Datum | Conversion |
|---|---|---|
| USGS 3DEP positions | NAD 83(2011) | Helmert transformation published by the US National Geodetic Survey, about 1.4 m in California |
| USGS 3DEP heights | NAVD 88 | plus GEOID18 gives the NAD 83 ellipsoid height; the same transformation then gives the WGS 84 one |
| ETOPO 2022 positions | WGS 84 | none |
| ETOPO 2022 heights | EGM2008 | plus the EGM2008 geoid height |
| Lidar positions (NOAA Digital Coast) | a UTM zone of NAD 83(2011) | the Transverse Mercator projection undone (Krüger's series, `geodesy::TransverseMercator`), then the same Helmert transformation, inverted (`geodesy::nad83_to_wgs84`) |
| Lidar heights (NOAA Digital Coast) | NAVD 88 by GEOID18 | plus GEOID18, the model NOAA made them with, then the same transformation |
| OpenStreetMap positions | "WGS 84", no epoch | none: good to a few metres at best |
| OpenStreetMap's coastline, as a height | mean high water springs, by convention | none: it bounds what is tidal; the water's edge is where the surveyed ground meets the EGM2008 geoid |
| National Bridge Inventory positions | not stated | none: used to find a bridge, never to place one |

One thing follows from this that is true of the real world too: published
US airport elevations are NAVD 88 heights, and the zero of NAVD 88 is
about a metre below the global geoid on the Pacific coast, so the
altimeter reads about a metre less than the published figure there.

### Gravity, rotation and air

- **Gravity** is the normal gravity of the WGS 84 ellipsoid, from its
  closed form (NIMA TR8350.2), exact at any height and latitude:
  9.780 m/s² at the equator, 9.832 at the poles, falling with height.
  It includes the centrifugal acceleration, so a parked aircraft stays
  put on a turning earth (`geodesy/src/gravity.rs`).
- **The earth turns.** The simulation runs in axes fixed to the earth,
  with the Coriolis acceleration and the earth's rate in the equations
  of motion (`sim/src/dynamics.rs`). An aircraft flying east is lighter
  than one flying west, by the published amount.
- **The atmosphere** is the U.S. Standard Atmosphere 1976, all seven
  layers to 86 km, tested against its tables (`sim/src/atmosphere.rs`).
  A day may be warmer or colder than standard by one offset at every
  height, with heights then being pressure altitudes, which is how
  aircraft handbooks state performance.

### Time and the sky

- **Time** is UTC, kept as seconds since 1970 as POSIX counts them, and
  runs with the simulation. The page starts at the time in its address,
  `date=2026-06-21&time=05:42` (UTC), or now. The ephemerides take it to
  TT with the IERS's leap seconds, and the earth's rotation takes it as
  UT1 (`sky/src/time.rs`).
- **The sun** is placed by Meeus's method of lower accuracy
  ("Astronomical Algorithms", chapter 25) and **the moon** by the
  truncated ELP-2000/82 of his chapter 47, both turned into the earth's
  axes by IAU 1976 precession, the main terms of IAU 1980 nutation and
  Greenwich apparent sidereal time. Seen from anywhere, both are within
  0.01 degrees of JPL Horizons, a fiftieth of their diameters
  (`sky/src/lib.rs`, tested at eight places and dates from 1980 to
  2030).
- **Refraction** lifts the sun and the moon by Sæmundsson's formula,
  scaled by the density of the air at the camera.
- **The moon's light** follows its phase by Allen's law as Krisciunas and
  Schaefer give it, and an eclipse of the sun dims sunlight by the part
  of the disc the moon covers.
- **The stars** are the Yale Bright Star Catalogue, 5th revised edition,
  with proper motions.
- **The air** that scatters light: Rayleigh scattering by the formulas of
  Bodhaine et al. (1999), with today's 420 ppm of CO₂, over the density
  of the day's air (the 1976 standard atmosphere shifted by the
  weather's temperature and pressure); ozone absorption from the
  cross-sections of Serdyuchenko et al. (2014) in a column of 300 Dobson
  units.
- **Haze** is weather (`sim::atmosphere::Aerosol`): one of the ten
  tropospheric aerosol types of OPAC (Hess, Koepke and Schult, BAMS 79,
  1998, Table 3, at 80% relative humidity), which gives its
  single-scattering albedo, the asymmetry of its phase function
  (Cornette-Shanks) and its Ångström exponents below and above 500 nm;
  an amount, given as the visibility at sea level, the WMO's
  meteorological optical range, -ln 0.05 over the extinction of air
  and haze together at 550 nm, which is how OPAC's own visibilities
  are reckoned; and a scale height. The default is a clear day over
  land: OPAC's continental average at 32 km, 1.2 km deep, optical depth
  0.1 at 550 nm. The page's `visibility`, `aerosol` and `haze-height`
  set it (`app/src/settings.rs`), as does the weather menu.
  Sunlight is the TSIS-1 solar spectrum, converted to colour with the CIE
  1931 colour-matching functions: 134.6 klx outside the atmosphere at
  one astronomical unit (`sky/src/atmosphere.rs`; `//sky:data_test`
  checks both files the build makes against the real sky).

### Clouds

The weather's clouds (`clouds/`, `sim::atmosphere::Weather::clouds`)
are a METAR's: up to four layers, each a kind, an amount and a base and
a top, the same everywhere, and apart from them the marine layer, which
goes where the terrain lets the sea's air go. The page's `clouds=` and
`marine=` set them (`app/src/settings.rs`), and the weather menu.

- **Layers.** A group is read as a METAR writes it, `BKN045SC/060`:
  FEW is 2 oktas, SCT 4, BKN 6, OVC 8; the base, and the top after a
  slash as a pilot report gives tops, in hundreds of feet. Bases and
  tops here are above mean sea level: a METAR's are above its
  aerodrome. A layer is cumulus (CU), stratocumulus (SC), stratus (ST) or
  cirrus (CI); without a kind it is stratocumulus below 6 km and cirrus
  above, and without a top a typical depth for the kind
  (`Kind::default_depth`). A layer is cloud in columns: where the
  shapes' Perlin-Worley noise (`clouds::tables`), on the earth-fixed
  lattice at the layer's base straight below a place, clears the
  threshold that the layer's cover there sets, and the cover is the
  weather map's: value noise over cells of kilometres moves it by up to
  a third of the sky about the layer's (`clouds::field`). The threshold
  is the noise's own quantile, so that a cover of c leaves c of the
  noise above it. A column of cumulus is a tower over the condensation
  level, so its base is flat across the layer, and as tall as its
  column is far past the threshold, to the power 0.65: a dome, steep at
  its edge and rounded over its middle, the strongest hundredth reaching
  the layer's top. Worley billows push its top and its sides out and in,
  more on a higher crown and not at all at its base; a finer Worley
  detail erodes its edges in the renderer. Stratocumulus and stratus
  fill their columns from base to top, lumped by the billows. Cirrus
  below overcast averages the shape noise along the local horizontal
  wind (east in calm air), trailing the thinner lower parts downwind
  and slightly across it. The strength threshold leaves gaps between
  the strands, and their ice tapers towards the edges. Overcast sheets
  are continuous. The wind carries the noise from each epoch's start.
  The two epochs of the column noise are mixed about their mean as
  described in Randomness below. A cloud lives about 20 minutes, a
  pattern of cover an hour. Seen from straight above, a water-cloud
  layer covers what its oktas say to within a tenth of the sky, at an
  epoch and between two. Seen at 30 degrees, scattered and broken
  cumulus cover more, their sides showing, and leave gaps;
  cumulus bases are within 40 m of the layer's base; and their tops
  spread over its depth (`field::tests`).
- **Water and light.** Cloud is grey, and takes out σ = 3 W / (2 ρ_w r_e)
  of a beam a metre for W of liquid water in droplets of effective
  radius r_e (Stephens, J. Atmos. Sci. 35, 2123, 1978). The water grows
  with height above the base at 1 g/m³ a kilometre up to 1 g/m³, which
  gives the marine stratus Iacobellis and Cayan (2013) model, 300 m
  thick, its 0.3 g/m³ at the top; their droplets of 10 µm, OPAC's for
  marine stratus, are every water cloud's. Cirrus has Sassen and
  Comstock's (J. Atmos. Sci. 58, 2113, 2001) mean optical depth, 0.75,
  over its depth (`clouds::optics`).
- **The marine layer** is cool air from the sea under the inversion
  that caps it, its top a deck of stratus. Its heights where it comes
  in from the sea are the weather's: by default, `marine=summer`, the
  inversion's base at 427 m, the 12Z mean of Oakland's soundings on the
  days of 1996 to 2011 when marine stratus covered the central coast,
  and a deck 300 m thick, both from Iacobellis and Cayan, "The
  variability of California summertime marine stratus: Impacts on
  surface air temperatures", JGR Atmospheres 118 (2013),
  doi:10.1002/jgrd.50652, table 2 and paragraph 25. Where it goes is
  what their paragraph 51 says decides it: the inversion and the coast's
  terrain (`clouds::marine`).
  - *Spilling.* The cool air is heavier than the air above the
    inversion, and goes where water would if the sea rose to the
    inversion: a priority flood from the sea (Barnes, Lehman and Mulla,
    Computers & Geosciences 62, 117, 2014) gives each point the lowest
    height the sea must rise to to reach it. Through a gap whose floor is
    below the inversion the air pours on; beyond a sill it runs down the
    far side as deep as it was over the sill, its top following the
    ground. Air that comes down warms, but its condensation level is a
    property of the air and stays where it was, so the cloud fills the
    current's top only while that is above the deck's base: it pours
    over a ridge and vanishes part way down the slope.
  - *Burning off.* Over land in the sun the ground heats the air, and
    its condensation level rises by about 125 m for each kelvin
    (Lawrence, BAMS 86, 225, 2005): the deck's base rises with the
    distance the air has come over land, by the sensible heat of a
    summer's day, 150 W/m² with the sun overhead and nothing at night,
    over a layer as deep as the inversion moving at the wind's speed.
    Over the bay a fifth as fast. So the deck thins inland by day and
    comes back at night.
  - *The open sea* it comes from is water the wind has crossed 40 km of
    open water to reach: the Pacific, and so the bay only through the
    Golden Gate. In a calm the sea breeze's direction is taken, 300°.
  - The map is worked out on the heightfield's coarse level, 480 m
    apart and 123 km across (`app/src/heightfield.rs`), when the
    heightfield is made and when the marine layer changes.
- **What the pilot is told** (`clouds::report`): the visibility at the
  aircraft is the meteorological optical range of the cloud's
  extinction there and the haze's together, as the instrument `VIS M`
  shows it; the ceiling, `CEILING FT`, is the base of the lowest broken
  or overcast layer, or of the marine deck there, above the ground under
  the aircraft; and the page's `data-clouds` gives these with a METAR's
  groups at that ground, `0100 OVC009`. They are worked out on the CPU
  from the same field the GPU draws, which `//clouds:wgsl_test` holds
  together, and `//app:clouds_test` checks the page in a cloud.

### Spectral accuracy

Which sixteen wavelengths, and how they become colour, was chosen
against a reference: `sky::scattering` integrates the same atmosphere
on the CPU at any set of wavelengths, and `//sky:spectral_test` runs it
at every nanometre the CIE colour-matching functions are given at (471,
360 to 830 nm; Ψms, smooth in wavelength, every 5 nm between) and at
the renderer's sixteen, from sea level and from 1 km, with the sun at
+10, +5, +2, +1, 0, -1, -2, -4 and -6 degrees, in clear air, in urban
haze of 8 km and in sea haze of 15 km, for the sun's disc, the sky in
eight directions and the light on level ground. Sixteen wavelengths
come within 0.20% in luminance and 0.0008 in u'v' of the whole
spectrum everywhere; the test holds them to 0.5% and 0.0015, about the
smallest difference of colour seen side by side.

- Three wavelengths with Bruneton's conversion, the method before,
  are off by up to 3.9 times in luminance (the sun's disc at the
  horizon) and 0.085 in u'v' (the twilight sky).
- Sixteen with each wavelength standing for a straight line to its
  neighbours were within about 1.4% and 0.004, too much in twilight: the
  light sunlight keeps through the air falls off exponentially with
  shorter wavelength, and a straight line lies above it.
- Sixteen with weights fitted to that light are within the tolerance:
  least squares over a family of transfers exp(-τ) for optical depths
  of air, ozone and aerosol and with Rayleigh's λ^-4, each counted
  relative to its own luminance, the sun's own colour exact
  (`fitted_weights`). The weights are no larger than the straight
  lines', so the tables' 16-bit floats are not magnified.

`//app:sky_test` then holds the page's sunset, twilight and hazy sunset
skies over the bay to the same CPU integration at the sixteen
wavelengths, with finer steps and tables: what the GPU's tables cost.
Within 5% in luminance and 0.002 in u'v'.

### What is still simplified

- **Dumbarton and Newark Slough rail bridges.** Both swing spans stand open.
  The estuary lidar reaches Newark and the eastern fixed spans at Dumbarton.
  At the main pivot, the height of the steel comes from the proportions
  of the original elevation and photographs. The cabins, trestle bents,
  steel sections and weathered colours are approximations. Across the
  553 m gap in the western approach the model has 58 pile heads where
  isolated lidar returns rise above the tidal flat. The heights of submerged piles
  and the complete count of surviving piles are unknown. The navigation
  lights follow the Coast Guard notice below, with estimated mounting heights.

- **Sound** (Sound). The exhaust's figures for the PT6A and the whole of
  the piston exhaust's model are estimates; core noise's spectrum is
  the method's 400 Hz peak for every engine, and the jet's peak Strouhal
  number (0.2) is an estimate. The cockpit's drone and broadband are sized by two
  fitted transfers, not by a model of the structure, the canopy's
  panels or the slipstream striking the windscreen; its drone has its
  fundamental and its harmonics falling 17 dB each where a cabin's fall
  3 to 4: no model of the slipstream on the windscreen or of the
  structure's response is had. The 172S takes the PC-21's transfers
  for want of published levels for its cabin. The steady loading's
  radial distribution is an estimate, and its point forces put more of
  it near the tip's path than a blade does: on the Commander's fuselage
  the near field comes out 2 to 5 dB above the measurement; the
  fuselage's boundary layer, which turns some of it away, is not
  modelled either. The propeller's unsteady loading is only the
  once-a-turn part of a uniform crossflow round a cylindrical cowling:
  the inflow's higher circumferential harmonics (the wing root, the
  intake, the exhaust stacks), which radiate along the axis, and the
  slipstream striking the windscreen and wing are left out. Behind the
  propeller, where both cameras are, the model's tones are therefore
  weak and the broadband dominates; real turboprops are more tonal
  there. Also left out: the formulas' near field (they hold to
  about a diameter, and the cockpit is about 1.5 diameters from the
  disc), noise carried by the structure into the cockpit, a helmet's
  attenuation, the canopy's stiffness below its first resonance (the
  mass law is taken down to 0 dB), the boundary layer's own transmission
  physics beyond its correlation area, the exhaust's jet noise, a
  piston engine's firing (the 172S has its propeller's sound and the
  wind's, no engine of its own), atmospheric absorption (under a
  decibel over the cameras' distances; to add for a flyby) and the
  ground's reflection. The gas generator's speed is derived from its
  power by an estimated law, its compressor's blade count and its
  whine's level are estimates, and so are the blades' thickness and
  the canopy's mass, area and run. Vortex noise is Schlegel's for
  helicopter rotors, good to about 10 dB.
- With four samples a pixel (`samples=4`) a light's quad is hidden by
  the scene's depth pixel by pixel, sample by sample, and the ground
  beside a light, nearer than it, cuts its veil: on kpao-final-night's
  final the meter reads two fifths less of the runway lights' veils
  than are seen, and the night's exposure is 1.1 EV darker than in the
  hybrid scene, which hides each light by what is at its own place
  (Rendering, "The hybrid scene"). The four-sample pass writes its
  depth as it draws, and holds it in four samples, so its lights cannot
  read it; they would need a pass of their own after it, reading a copy
  of the scene's distance.
- The airports a flight can start at (`//assets/airports:airports`)
  are only those of the conterminous United States. The FAA's data
  gives positions in NAD 83 and elevations above NAVD 88; the build has
  GEOID18 for NAVD 88 and the 2011 adjustment of NAD 83 for the
  positions, which hold there. Alaska needs GEOID12B, Hawaii and the
  Pacific territories NAD 83 (PA11) and (MA11), Puerto Rico and the
  Virgin Islands GEOID18's own grid of them, and the airports of other
  countries in the data say nothing of their datums; until each is
  converted, they are left out, not placed in the wrong one.
- At NVIDIA the survey resolves patches of glass, including some that merge or
  split at the 0.6 m sampling interval. The structural grid sets the scale of
  the roof facets. Panel seams, the side glazing and occupied office bays are
  representative. The separate shade structure uses the regional building.
- At Meta the lidar supplies the rooftop canopy heights. The model groups
  neighbouring returns into crowns and uses one garden surface beneath them.
  Individual paths, species and the pattern of office occupancy are approximate.
  Regional buildings supply the older campus across Bayfront Expressway.
- At Shoreline the canopy and seating follow the surveyed surfaces. The model
  omits individual seats, rigging and event lighting. The night view shows
  the venue between performances.
- At Ames the inlet grille resolves vertical vanes at close range. Its fine
  mesh screen, horizontal framing and any working lights are omitted. The FAA
  obstacle record gives the lighting as unknown.
- At the de Young the 2010 survey sets the crown and gallery roof elevations.
  The tower skin joins mapped horizontal outlines. The individual copper
  perforations and facade lighting are unresolved. The Academy’s roof follows
  the same survey, with representative glazing in place of individual panes
  around the building. The park’s tree canopy is absent from the regional terrain.
- At Caltrain stations, platforms follow a straight grade
  between the lidar samples at either end. Canopies are thin open-sided
  sheets. The model omits canopy columns, wires, trains and passenger furniture.
  Platform lamps use representative LED photometry and terminal windows use
  the regional lit-window fraction where the facade has glazing. The elevated
  Millbrae concourse has a surveyed roof and an open underside. The historic
  depots have measured roof surfaces and representative finishes. Their arches,
  signs and individual windows are unresolved. Three mapped roof outlines
  (one at San Mateo and two at Santa Clara) lack a trustworthy height. One
  shelter point each at Menlo Park and San Antonio lacks a measurable roof.
- At the Stanford Dish the 2020 survey fixes the reflector at one tilt.
  Its open grid, feed stays and mount use representative member sizes.
  When the grid falls below the mesh tolerance, a continuous bowl supplies
  the distant silhouette. There is no site-specific floodlighting.
- Landmark wall and roof finishes use the ordinary buildings’ linear colour
  tables for glass, brick, metal, stucco and tile. Quartz and Colusa sandstone
  have their own estimated reflectances. Pane proportions, occupancy at night,
  joint widths and surface weathering are representative. Glass reflects the
  sky and ground using the same lighting calculation as other buildings.
- At 525 University Avenue and 101 Alma Street the mapped floors divide
  the surveyed facade into repeated bands. Balcony edges, piers and the
  window divisions are representative. Night windows use the regional lit fraction. Small rooftop
  fittings are grouped into the penthouse envelope.
- At the Marin County Civic Center the lidar resolves the exterior library
  roof to a diameter of 42 m. The county describes an 80 ft (24.38 m)
  dome. These figures describe different extents in the exterior model.
  The mapped spire completes the 2.87 m above the last lidar echo.
  Each wing repeats a representative arcade bay and skylight. The sand-beige
  stucco frames the recessed glass on the surveyed storeys. The
  bridges across the ravines, ornament and landscaping are simplified.
- At the Ferry Building the model keeps the hall, arcades, tower stages,
  clock faces and flagstaff. Greenish-brown Colusa sandstone surrounds
  the recessed glazing on the 22-bay hall. The clock faces glow at night. The dials omit
  hands and numerals, and the gallery lights use representative luminance.
  Ferry slips, passenger bridges and boats use the surrounding scenery.
- At Candlestick Point the August 2025 lidar resolves the walkways, widened
  fishing heads and rail heights of both mapped piers. Under the Old Pier
  the returns do not separate individual piles. The deck and rail use
  representative weathered materials. The former ballpark is open ground.
  The regional terrain gives the redeveloping site its ground cover and
  omits shoreline riprap, timber planks and the park's trees.
- Mount Diablo's Summit Building uses the mapped stone hall and octagonal
  lookout. January 2019 lidar places the observation roof and exposed beacon.
  The model groups the lookout windows into one band and omits the spiral
  stair, small antennas and railing. The historic white beam turns on the
  night of December 7 local time, through dawn on December 8. Its ten-second
  rotation and nominal ten-million-candlepower beam follow published accounts.
  Its 0.1-second pass and vertical beam spread approximate a period airway
  beacon. The calendar omits exceptional ceremonies.
- At Lick Observatory the April 2020 survey gives the axes and radial
  profiles of five domes, including the Great Refractor, Nickel and Shane
  telescopes. The model shows closed white shells and simplifies shutter
  seams, the several roofs of the main building and their windows. The
  remaining mapped buildings and lights come from the regional layers.
- On Mount Umunhum the April 2020 lidar measures the concrete tower and
  the raised antenna pedestal on its roof. The 2019 structural assessment
  supplies the three bays and projecting pilasters on each face. The
  exterior omits the individually sealed openings and restoration details.
  The former antenna has been removed.

Each of these is a limit on where the simulation is right. None is
hidden in the code: the module named says the same.

- **The college and soccer fields.** The regional terrain still includes
  the banks around recessed fields. Until the terrain is cut, the drawn turf
  clears the highest terrain cell touching the field opening (the track at
  Kezar). The uncut banks can also intersect the lower stands. The table gives metres. The last three columns compare terrain
  and lidar *within the mapped playing field*.

  | Venue | Drawn turf above lidar | Minimum terrain minus turf | Median | Maximum |
  |---|---:|---:|---:|---:|
  | Stanford | 5.11 | −0.08 | +0.01 | +0.26 |
  | California Memorial | 5.22 | −4.87 | +0.04 | +0.53 |
  | PayPal Park | 1.31 | −1.50 | 0.00 | +0.77 |
  | CEFCU | 4.36 | −0.07 | +0.03 | +2.13 |
  | Kezar | 3.61 | −2.98 | −0.04 | +0.07 |

  The venues show empty stands. Event floodlights, team lettering, screens
  in use and individual seats are omitted. Row shading follows the surveyed
  rake. Where the survey does not resolve treads, it uses representative
  backed and bench row depths of 30 and 28 inches from the
  [Architectural Record stadium design study](https://www.usmodernist.org/AR/AR-1931-01-06.pdf).
  The exposed tread fraction, roof weathering, glass mullion and sheet joint spacing, and finish
  colours are estimates. Stadium concrete uses representative formwork joints,
  and Oracle Park’s brick exterior has staggered bed and end joints. The
  suites use the same glazing finish as the unoccupied arenas. SAP Center’s pale single-ply roof is documented by
  its [roof engineer](https://abbae.com/project/sap-center/). SAP Center has a continuous
  metal facade without the separate glazed entrance structures. At CEFCU
  the Spartan Athletics Center opened after the lidar flight. Its footprint
  is mapped, its 9.4 m facade height is estimated from the university
  photograph, and its plaza is assumed level with the surveyed rear access
  road. The model omits the window bays and ramp.
- **Oakland Coliseum.** The August 2025 survey shows a soccer pitch. The
  two goals determine its length and bearing. Its width comes from the
  club's preseason announcement. The model shows the empty venue with
  event lights off. The regional FAA lights supply the two recorded red
  obstructions. The drawn field is 2.50 m above the lidar turf to clear
  the terrain at the edges of the grass opening. At 13,613 sampled square
  metres the terrain minus the lidar runs from −0.43 to +0.75 m, with a
  median of −0.06 m. Bringing the field back down requires a terrain cut.
  The parking aisles outside the Oakland venues lie on the regional ground
  material. The paved lots appear grassy. Individual seats, video displays,
  netting and portable seating are omitted.
- **Oakland Arena.** The roof includes the later central cap. The concrete
  X frames share one apparent width fitted to returns at their crossings.
  The glass wall and the base below the public concourse are continuous
  bands. Entrances, stairs and the indoor court are omitted.
- **Chase Center.** The upper roof, its lower terrace and the metal drums
  follow the lidar. The facade uses fourteen height bands. A mapped wall
  supplies the outline behind overhangs where there are too few returns.
  The two glazed entrances share the contractor's total curtain-wall area
  in equal arc lengths. Their individual panel edges, signage and event
  lighting are omitted. The neighbouring offices are regional buildings.
- **Oracle Park.** The gallery shows the empty ballpark. Sloping sections
  represent banks of seats, with no individual seats, spectators or video.
  The drawn field is 0.92 m too high. Across 10,017 sampled square metres
  of the mapped playing field, terrain minus lidar ranges from +0.06 to
  +0.76 m (median +0.12 m).
  The field shows the mapped clay and grass. Chalk and bases are omitted.
  The five floodlight banks have simplified steel supports. Event floodlights
  are off in the night view.
- **Levi’s Stadium.** The seating and suite roof follow the 2020 survey.
  The drawn field is 0.91 m too high. Across 6,117 sampled square metres
  of the playing field, terrain minus lidar ranges from −0.08 to +0.21 m
  (median −0.02 m). Both stadiums clear the wider field opening and adjacent
  terrain grid corners. To place their turf at its surveyed elevation, the
  regional ground needs the playing surface carved into its height tiles,
  including the transition at the field edge, as for a runway cut into a hill.
  The exterior represents the envelope of the stands. Open steel concourses,
  individual seats, advertising, field lettering, live screens and
  event lighting are omitted. The two dark display housings follow their mapped
  outlines. The 2025 enlargement is outside the 2020 survey. Two regional FAA
  records supply the red obstruction lights.
- **Stanford.** The 2020 lidar resolves Hoover Tower's stepped exterior.
  The eight belfry openings share a measured clear span. One lower roof
  uses its mapped 21.9 m height. The tower has pigmented cement stucco and a red
  clay-tile roof. Three paired openings sit near the head of each shaft face.
  The detailed carved ornament is unresolved. Warm light represents floodlighting;
  the FAA beacon is positioned at the measured top. SLAC's westernmost
  285 m are outside that survey. The gallery continues there at its
  published grade. Roof ventilators and separate service buildings are
  unresolved by the landmark model.

- **Hangar One.** The closed airship hangar follows the September 2025
  scan made during restoration. The metal sides meet a membrane crown where
  the measured vault changes curvature. The panel seams, window strips
  and door tracks are unresolved.
  Night lighting comes from the surrounding airfield.

- **Coit Tower.** From the terrace to the crown the 2025 lidar measures
  52.09 m. A separate 2010 flight measures 52.16 m. The city quotes 210 ft
  (64.0 m) and its preservation report quotes 182 ft (55.5 m). Their base
  elevations are unspecified. The model follows the measured exterior. The
  shallow flutes disappear with distance. It omits the entrance relief, glazing
  and interior. White architectural floodlighting uses representative reflected
  luminance. Individual fixtures and special-event colours are unresolved.

- **Sutro Tower.** The three antenna silhouettes and the legs and platforms
  follow the June 2010 scan. It predates the antenna replacements. The model
  uses regular lattice panels where the scan cannot resolve individual members.
  It omits the small dishes and antenna stays. The leg paint follows mapped
  bands. Paint on the three antennas follows the FAA alternating-band rule.
  The lights follow the installation approved in 2020.

- **Palace of Fine Arts.** The rotunda has its eight open arches and the
  colonnades follow their mapped lintels. Fluting, capitals, sculptures,
  and trees are unresolved. The shaft widths and planter corner offsets are
  representative. The night view approximates light reflected from the buff
  masonry by the architectural footlights. Individual fixture positions,
  output and the russet finish on the paired outer shafts are unresolved.

- **Pillar Point.** From the Half Moon Bay harbour approach the white dome
  stands on the bluff west of the breakwaters. Its approximate position is
  the named cape rounded to a 0.002-degree grid, on the regional 3DEP
  terrain. The pinned NOAA point-cloud tiles stop short of the headland.
  The public coastal review describes a 62 ft shell and an overall
  height of about 109 ft. The shell above its mounting ring is estimated
  at seven eighths of its diameter from a harbour photograph. The pedestal
  fills the remaining height. White follows the Coast Pilot, with an estimated matte
  finish. Smaller structures and lights use the regional scenery. The terrain
  resolves the harbour mouth and outer arms, and only parts of the inner arms.
  It draws a rounded grass slope along the water where the photograph shows
  an exposed cliff, and grass across the stone breakwaters.
  [Harbour photograph](https://www.shltrip.com/Devil_Slide_To_Half_Moon_Bay.html).
  [Coast Pilot 7, chapter 6, paragraph 285](https://nauticalcharts.noaa.gov/publications/coast-pilot/files/cp7/CPB7_C06_WEB.pdf#page=15).
  [Coastal Commission visual review, page 7](https://documents.coastal.ca.gov/reports/2008/5/F19a-5-2008.pdf#page=7).

- **Mount Tamalpais.** The pinned lidar surveys stop short of West Peak.
  Its skyline uses the centre and diameter of the mapped dome on the
  regional terrain. The shell uses the height-to-diameter
  ratio of the published 56.5 ft S57-73 type. The pedestal is assumed to be
  half the mapped diameter from the landscape photograph; trees obscure its
  foot. The regional lights use the FAA obstacle file. The neighbouring
  structures and East Peak lookout are unresolved.
  [Landscape photograph](https://gotbooks.miracosta.edu/gonp/3Dbayarea/html/MtTamalpais.htm).

- **Alcatraz.** The cellhouse roof is a measured transverse section repeated
  along its ridge. The warden’s ruined house has an open courtyard and
  measured wall crests. Its masonry is represented as 45 cm thick. Window
  openings, lettering on the water tank and the lighthouse finial are
  unresolved. Tank braces have representative widths and orientation.
  The hidden tank bottom is a half-ellipsoid fitted to nominal capacity,
  assuming water reaches the eaves. The lighthouse uses its listed white
  flash and nominal range, an assumed half-second pulse and the DCB-24 vertical
  beam from the Coast Guard’s technical manual (table 6-13). Temporary changes
  to the aid are outside this fixed scene. Dock buildings use the regional
  height and roof rules. The regional tile includes Building 64 and the
  powerhouse. Some footprints are represented by their mapped building parts.
  The roughly 10 m terrain grid rounds the cliffs where rock meets the water.
  Its shared grassy ground material also covers Alcatraz’s exposed rock.

- **Ordinary buildings** (Buildings, below). They are not obstacles: the
  flight model's ground is the terrain alone, and an aircraft flies
  through them. Only four level-10 tiles have them yet, over San
  Francisco and the peninsula from Palo Alto to Cupertino. Outside the
  few square kilometres of lidar the build has pinned, a building's
  height is the map's, the FAA's, its levels', Microsoft's or a rule's:
  Microsoft's are low for anything over about 12 m and none is over
  35 m, so a mid-rise the map and the FAA do not know (most of Oakland's,
  Berkeley's and Walnut Creek's) stands too low. Roofs other than flat,
  gabled, hipped and pyramidal are drawn flat; a pitched roof is drawn on
  outlines of four nearly square corners only; `min_height`, the height
  a part of a building begins above the ground, is not read, so a part
  stands from the ground. Landmarks supply mapped towers and masts such as
  Sutro Tower. Buildings the terrain
  has over water, on piers and houseboats, are left out. Walls see the
  whole sky: no light is baked between them, so a street canyon is too
  bright. Lit windows are a fixed share all night. A building's light at
  night is the land's rule for its footprint, shared out within a block
  of the build by floor area; the ground's points beside it leave out
  that rule's share for the footprints the map has, which for
  Microsoft's footprints and the map's parts is not the same set.

- **Richmond–San Rafael Bridge.** The lasers cover the shore approaches,
  half of the western cantilever and part of the dip between channels.
  The unseen half mirrors the measured truss and the eastern twin uses
  the same steel profile above its own charted channel. Grades between
  survey strips are interpolated. The truss members use simple sections.
  The regional piers stand at the drawing’s stations through the truss;
  the generic pier shape stands in for the shafts, steel towers below
  deck and outer approach bents. The night view includes 37 western roadway
  heads and 11 eastern ones. The open-water roadway lights have no
  surveyed mounts. The channel lights follow the fixed-bridge convention;
  the red pier lights are placed two metres above mean high water.

- **Airports' pavement as a mesh** (`landmark_paving`). A side of the
  outline that runs along a line of the lattice and was cut there can
  lose its fringe and be anti-aliased by the four samples of a pixel
  alone: 8 sides of Palo Alto's 37,173 at its finest level, and 12 of
  683 at its coarsest, drawn from 18 km. Far off and seen edge-on, an
  outline whose sides are short against a pixel's footprint along the
  view (170 m at KSFO's far strips from 3 km and 36 m up) was drawn in
  blocks, each side's fringe covering its own side's half of the pixel;
  there each airport's far field draws it instead (below), but for
  what a pixel still resolves across the view. The far field's texels
  are 2 m, and it holds the area paved, light and painted, not each
  mark: the marks it draws are their means. Paint is laid over
  asphalt's look whatever the pavement under it is. The pavement lies
  on the terrain's ground, carved to the lidar's under a surveyed
  airport (Terrain tiles, "Carves"). San Carlos's pavement and Pier 80's apron
  are meshes the same way (`paved`, `landmark/defs.bzl`, lays any
  landmark's `pavement.json`); the tiles of roads hold roads alone. An
  airport's own lamps do not light its pavement. Paint thinner than a
  pixel is drawn 6.5% under its area: San Carlos's taxiway lines 100 to
  300 m from short final cover 43.0 pixels of the picture where their
  triangles cover 46.0 (`//app:paint_test`, which reads the paint's
  cover back with the page's `paint-cover` view). About two points are
  the blur's edge, where the pushed fringe leaves some of a pixel's
  samples uncovered; the rest is not found (the test's notes say what
  is ruled out). The tiles of roads drew the same lines with some 30%
  more paint than the mesh, too much.
- **San Mateo–Hayward Bridge.** Lidar covers the two shore approaches.
  The channel elevation uses the local tide benchmark and the published
  navigation clearance. Vertical curves join that elevation to the shore
  survey. The unsurveyed low trestle follows its measured eastern height.
  The two box girders use their typical section throughout, including at
  their deeper channel supports. The model simplifies the pile caps,
  omits marine fenders, and repeats the measured lamp spacing across the
  water. Sodium fixture photometry stands in for a fixture inventory.
  The FAA lists the bridge as unlit for aircraft.

- **San Francisco–Oakland Bay Bridge.** On the west crossing the 2010
  lidar gives both outer pier caps and W2's crown. W6 takes W2's shaft
  height above its own measured cap. W3 and W5 take the 44 ft additional
  rise in the historical drawings. The central anchorage uses its mapped
  footprint and the published hood elevation. The roadway interpolates
  through the lidar gap. The inner side cables use the measured outer side
  curvature. Truss members and grouped suspenders have simple sections.
  The tunnel mouths have ribs, but the island terrain still fills the bore.
  The eastern tower and its looped cable use drawings. Its tower shaft
  bevels, shear links and deviation saddles have simplified sections.
  The white rectangles visible in daylight between the two eastern
  carriageways are the 10 m wide steel crossbeams joining the boxes.
  The regional skyway and its approaches outside the suspension structure
  follow the ordinary bridge grade and pier rules. The west upper roadway
  lamps use the measured pitch to fill gaps between laser returns. The
  400 east cable fixtures use uniform stations and typical roadway
  photometry. Lower-deck lamps, east approach pole arrays and the west
  *Bay Lights* artwork are omitted. Bridge tiles receive no light from
  these fixtures. Lamp heads and their light on the steel are visible.

- **Golden Gate Bridge.** Each stepped portal part is a rectangular section
  around the mapped outline. Each hanger pair is represented by one member.
  The side cables follow parabolas with a level tangent at the outer tie.
  The anchorage housings are rectangular, with the southern roof below
  the roadway. The deck tiles retain their regional approach girders and
  piers; fine stiffening trusses, the Fort Point arch, reinforcing ribs and
  safety nets have no separate mesh. The 128 lamps use uniform spacing, a
  23 ft 3 in mounting height and amber-lens photometry from
  [PNNL’s bridge lighting measurements](https://www.pnnl.gov/main/publications/external/technical_reports/PNNL-21894.pdf).
  Each angular zone uses its average intensity in azimuth. The two tower
  beacons flash independently through their two-second cycles.
  At night the simulator draws a bridge’s roadway lamps and the parts of
  its landmark they illuminate. The roadway in a regional bridge tile
  stays dark beneath its own lamps. Decorative floodlighting, sidewalk
  lamps and marine navigation lights are omitted.

- **Port of Oakland.** The crane stations and boom attitudes are a snapshot
  of the August 31, 2025 lidar. Rail-mounted machines move, and the Port
  commissioned two new electric cranes at TraPac in July 2026. The survey
  resolves the portal legs, trolley runways, masts, backstays and lowered or
  raised booms. The different manufacturers share the fleet's median frame
  proportions. Where lidar does not resolve both bogies at the ground,
  the model uses the Outer Harbor drawing’s 100-foot rail gauge. This
  applies to all 33 cranes in the 2025 cloud. Individual ropes, machinery
  cabins and ships are omitted. Container stacks are a deterministic plausible
  arrangement, rather than a dated inventory: mapped terminal parcels supply
  aligned storage grids with operating lanes, varied fill and one-to-four
  tiers. Howard Terminal is excluded. Mapped buildings, roads, railway
  corridors and an 85 m shipside apron remain clear. Unmapped yard equipment
  and internal lanes are not surveyed; generated gaps approximate them.
  Stack bases use the fleet’s mean surveyed ellipsoid ground height; local
  yard grading is not resolved. Near containers have individual tiers and
  ribbed muted paint; far stacks use one box each with shared profiles.
  Separate terminal groups let the camera and shadow cascades cull other yards.
  The index nominates the one-box-per-stack level as an aggregate shadow caster;
  the visible near level retains individually colored tiers. The optional
  `shadow_levels` map preserves visible LOD selection for all landmarks.
  `shadow_max_texel` omits containers where their width falls below half a
  shadow texel (beyond the 900 m cascade); the finer cascade blends them out.
  Their full visible geometry remains selected independently. The index builder
  collects per-entry `shadow_level` and `shadow_max_texel` into those maps.
  `CONTAINER_STORAGE` hashes earth-fixed lattice cells through the world seed.
  The apron follows
  the water's edge from the quay to the landside rail. Inland, 3.21 km² of terminal yards still
  show the terrain material. Their three joined outlines are available as
  `oakland.pavement.json`. Carrying them in the road grid exceeded one
  tile’s 2 MiB budget. Ordinary sheds and warehouses belong to
  the regional buildings. At night the roads and industrial land contribute
  their regional lighting. The FAA crane records include regularly spaced
  positions along the rails and maximum operating heights. The regional
  lights include 22 red crane records and one synchronized-red record in the
  extract. The FAA marks one unlit and two unknown. Cranes can move along
  the tracks between the recorded beacon positions. The yards' individual
  high-mast luminaires and their pools of light are missing. [Port inventory](https://www.portofoakland.com/wp-content/uploads/2025/07/FY-2026-Port-of-Oakland-Budget-Summary-Secured.pdf),
  [TraPac commissioning](https://www.portofoakland.com/port-of-oakland-and-trapac-celebrate-new-electric-cranes),
  [SSA yard lighting](https://www.awlighting.com/projects/ssa-marine).
- **Pier 80.** The two similar tall cranes on the south berth use the
  Hyundai/Paceco dimensions. Both north-berth cranes use the Port’s
  Paceco dimensions as a proxy. The survey measures each raised tip
  independently and does not identify individual makes or serial numbers.
  The frame omits wheels, cables, spreaders and lattice diagonals. Ships
  and vehicles move between visits and are omitted. The apron uses one
  asphalt material and the existing regional night lighting.
- **Cow Palace.** Each hall has a constant cross-section along the
  ridge. The model omits the separate box office, roof ribs, entrance
  lettering and event lighting. The pale painted-metal material
  approximates the light roof in the operator’s aerial photograph.
  The base uses median nearby ground.
- **Transamerica Pyramid.** The white quartz-aggregate cladding surrounds a grid of
  pivot windows. Its mean pitch divides the surveyed perimeters of 48
  occupied floors among 3,678 windows. The projecting shafts are solid.
  The model omits individual spire louvers and the open street-level truss. The spire has a representative steady white
  glow. The ceremonial Crown Jewel and special-event colours are omitted
  from the ordinary night scene. The red obstruction lights follow the FAA
  record.
- **Salesforce Tower.** The facade represents the curving envelope. The
  150 ft crown uses the existing emissive facade material at a steady
  luminance. The shaft has reflective curtain glass, 10 ft high in
  a typical 14 ft 9 in storey. The 45 ft structural bays repeat around the
  surveyed perimeter. The shaft stays dark after dusk. The model omits the
  individual sunshades, the perforations in the crown and the changing
  images in Jim Campbell’s *Day for Night* installation.
- **Roofs in unclassified lidar.** For an airport survey without a building class, the surveyor can fit the
  same flat, shed, gabled and arched roofs to single-return non-ground
  returns. Supply the survey's horizontal 95% accuracy and vertical RMSE
  in metres. Half-metre cells must be wholly inside the mapped footprint
  by the horizontal accuracy. The existing fit takes the mean height in
  each occupied cell. At least twelve interior cells and surrounding ground
  are required. The surveyor rejects an occupied-cell centroid displaced
  from the footprint centroid by more than the horizontal accuracy and
  a fit whose RMS residual exceeds 0.15 m (the existing flat-fit noise
  threshold) or whose shape is irregular. It also rejects an eave whose
  extrapolation across the inset could exceed the vertical RMSE and a roof
  indistinguishable from ground. The build reports the way and reason for
  each omission. These checks can omit real pitched roofs, small structures
  and control towers. The classified airport surveys keep their original
  measurements. The KPAO and KSQL comparison exercises both methods on
  every mapped building and checks the accepted shape, eave and top.
- **Gravity** is that of the ellipsoid, not the real earth's: no gravity
  anomalies (a few parts in ten thousand) and no deflection of the
  vertical, although sea level is the EGM2008 geoid.
- **Air.** The wind is steady and the same everywhere, down to the
  ground: no boundary layer, no gusts, no turbulence, no wind shear. No
  humidity. A non-standard day is one temperature offset at every
  pressure altitude and a sea-level pressure that shifts the standard's
  profile in height, as an altimeter set to QNH reckons; it is not
  hydrostatically consistent. Above 86 km the top layer is carried on,
  which is wrong there.
- **Cumulus.** A layer's oktas are taken as the share of the ground its
  clouds cover seen from straight above (`Layer::cover`,
  `field::threshold`). An observer's oktas are of the sky dome, which
  near the horizon sees the clouds' sides as well, so cumulus are drawn
  denser than the report: BKN covers three quarters of the ground under
  the layer, leaving clouds close-packed. The conversion between the
  two, from a published relation, is to come. And the strongest
  hundredth of the columns are cut flat at the layer's top
  (`field::cumulus`, its crown clamped at the ceiling), where a tower
  should dome below it; the columns' sizes (`tables`, Worley cells of
  320 m to 1.28 km) are not yet fitted to a measured distribution.
- **The land's colour** (The land's colour, above):
  - It is 2004's: the fields, the fires' scars and the cities' edges
    of that year, and its seasons, not the date's year's. 2004's spring
    was dry: its April hills are khaki (red over green about 1.0, as
    MODIS saw them on 24 and 26 April 2004), where a wet spring's, as
    2024's, are green (0.7). A climatology of many years' monthly
    reflectance (MODIS's MCD43, behind NASA's Earthdata login) would
    give the usual year.
  - Beyond the Bay Area it is the Blue Marble's 8 km images, points
    9.8 km apart: the colour of a region, not of a valley.
  - Three bands stand for the spectrum: straight between their
    centres and level beyond 645 nm, where vegetation's reflectance
    rises steeply above 700 nm; the colour-matching functions have
    under 0.5% of their weight there.
  - The reflectance is the ground's toward Terra, about straight down,
    not its albedo over the hemisphere, and the ground is lit as matt:
    no hot spot, and forest is as bright seen at a slant as from above.
  - The C-correction's c is fitted over the whole window, every cover
    together; where cover follows aspect, as in the Bay Area's hills,
    whose north faces are wooded and south faces grass, part of what it
    takes out is the cover, not the light. From April to September its
    fit finds nothing, and the sun's shading, small then, stays in.
  - The atmosphere's ground albedo is a fixed 0.15 everywhere and does
    not follow the land's reflectance
    (`sky::scattering::GROUND_ALBEDO`: the multiple scattering, the sky
    below the horizon, the haze, and the light the ground sends up onto
    what is above it), so haze over dark land is too bright: seen in
    `pacific-edge-of-space`, where the coast all but fades into the sea,
    and `bay-area-high`. The land drawn is 0.03 (forest) to 0.12
    (cities) in the Bay Area. It could follow the land's tiles about the
    camera.
  - Salt ponds, tidal flats and salt marsh are what the tiles say
    (Shores, below): the ponds water, drawn blue; the flats and marsh
    land, and coloured now by the Blue Marble's mean of the shore about
    them.
- **The ground's mottling** (`noise` in `render/shaders/terrain.wgsl`)
  is older than the rules for randomness (Conventions, below) and does
  not keep them: its lattice lies in the plane tangent to the earth at
  the airport, not on the earth, it jumps when the camera crosses a
  multiple of 65.536 km from there, and its hash is not the `noise`
  crate's. It is right around one airport. Moving it to the crate
  changes every picture of the ground, so it waits for the ground's
  next change of look.
- **The land's lights seen as points** (`land_octave` in
  `render/shaders/roads.wgsl`) lose light where the vertical lies
  between two axes of the noise's lattice, as at 45 N on the prime
  meridian, seen where a cell is about two pixels across: the 27 cells
  about the point reach along the level plane as little as 0.7 of a
  cell one way, and the tails of the lights' blur beyond it are not
  drawn. There the points average 0.91 of the land's light; elsewhere
  `//render:land_points_wgsl_test` holds them to it within its
  sampling. Fixing it takes more cells a fragment, or a lattice laid
  on the ground; one laid on the faces of a cube about the earth, as
  bright and as strewn, cost the M1 as much as this one does
  (`t3/land-faces-lattice`, 2026-11-30).
- **Aerodynamics** (`sim/src/aero.rs`, `section.rs`, `vortex.rs`):
  - Sections are subsonic: lift and moment get the Prandtl-Glauert
    factor up to a critical Mach number and no more beyond. Sound to
    about Mach 0.6. There is no shock stall, wave drag or shift of the
    centre of pressure, so **transonic and supersonic flight are not
    modelled**; a supersonic aircraft needs a new variant of
    `section::Section`, which is where it goes.
  - The lifting line holds for wings of moderate to high aspect ratio
    and little sweep. Low aspect ratios are corrected in lift slope
    only (Helmbold). A delta or a strongly swept wing needs a
    lifting-surface method.
  - The wake is rigid along the body's x axis: it does not move
    relative to the tail with angle of attack, and a stalled wing's
    wake does not blanket the tail.
  - Section parameters are for one range of Reynolds number. There is
    no unsteady lift beyond a first-order lag on circulation and on
    separation.
  - Ground effect takes the ground as a level plane at the height of
    the terrain under the centre of gravity, and mirrors strips in
    groups of three.
  - The slipstream is a tube of fixed radius straight behind the
    propeller. A fuselage pushes sideways flow aside for the wing but
    not flow from below, and casts no sidewash on the fin.
- **Propulsion** (`sim/src/propulsion.rs`): the propeller's induced
  velocity is uniform over the disc, without swirl in its own inflow,
  and its tips have only the sections' compressibility rule: no wave
  drag past their critical Mach number, which a turboprop's tips reach
  (the PC-21's are at Mach 0.74 standing still and 0.85 at its top
  speed, so its propeller comes out too efficient and the fit makes up
  for it). The piston engine runs at best-power mixture always; its fuel
  flow is that of a leaned engine in cruise. The turboprop is one lagged
  state, with a ground idle and a ground fine pitch chosen by weight on
  the wheels: no beta range under the pilot's hand and no reverse, no start, no torque, ITT
  or gas generator limits beyond its power limits, and its low-speed
  power limit is a straight line in airspeed between two fitted speeds.
  A governed propeller keeps its blades where they are when the fuel is
  cut, rather than feathering. Fuel burnt does not lighten the aircraft
  or empty the tanks (Loading, below); an engine can be starved
  (`Controls::cutoff`) but not stopped or started otherwise: with the
  fuel back on it relights at once, without a starter or a light-off,
  and the gas generator's speed (Ng) is not modelled, only its power
  (`State::core`). The turboprop's power turbine and gearbox have no
  friction, so cut off its propeller runs down only as the air brakes
  it (from 1,320 rev/min at ground idle to 280 in two minutes) and
  never quite stops. The PC-21's governor's gain and rate are
  estimated: going to full power its propeller overshoots to 2,110
  rev/min, 6 % over the 2,000 limit, for a second before the blades
  catch it; the PT6A-68B's overspeed governor, which would hold it
  nearer, and its setting are not in our sources. The flight model has
  one engine and one propeller: a twin needs a state and a shaft for
  each (the renderer draws two rotors already, `MAX_ROTORS`).
- **Rotors as drawn** (Aircraft, "The model that is drawn"): the blades' triangles
  are built at the low pitch stop and stay there; the governor's pitch
  (`State::blade_pitch`) turns the flight model's blades, not the drawn
  ones, nor the disc, whose blades are flat plates at the drawn pitch.
  The disc is flat, in the plane of rotation: seen nearly edge on (more
  than about 87 degrees off the axis, which the chase camera never is)
  it is too thin, the blades' own depth along the axis left out. With
  four samples a pixel (`samples=4`), not the hybrid scene, the clouds
  are laid over the disc. Only a node driven by `propeller` turns blurred
  (`scene::sweep`); a rotor of another kind needs its speed named
  there.
- **Landing gear** (`sim/src/ground.rs`): a strut is a linear spring, or
  two in series for a two-stage one, with linear damping, not a gas
  spring. Retractable gear carries load only down and locked; its drag
  goes in proportion to its position, without the doors'. A gear-up
  landing is a crash. A wheel's brake is one friction coefficient
  (`mu_brake`), fitted to a landing roll, that serves for the parking
  brake too: a real parking brake holds by its torque up to the tyre's
  static friction, which is higher. So the PC-21 at ground idle on its
  parking brake slides down a slope steeper than about 16%. Facing up
  one steeper than about 15% its brakes hold and it sits back onto its
  tail, its main wheels being 0.37 m behind its centre of gravity and
  1.46 m below it in its flight model. The 172 holds
  on the steepest runway there is, Courchevel's 18.6%
  (`//session:takeoff_test`).
- **Controls** (`sim/src/controls.rs`). A surface is where the forces
  on it balance, at once: it has no inertia, the control system no
  friction or breakout (NASA TN D-3726 measured about 6 lb in pitch, 2
  in roll and 20 in yaw on the light aircraft it tested; a pad's stick
  has an angular deadzone that stands in for it in roll and pitch,
  Controls, "Sticks"), the elevator
  no weight to swing under g and no bobweight or downspring, and an
  actuator no rate limit. A boosted control's actuator holds whatever
  its moment allows at once. The hinge moments are linear in the
  surface's angle of attack and deflection, with no change at the stall
  of the surface or the wing, and their compressibility is Prandtl and
  Glauert's to the critical Mach number and held there: the shock
  induced changes of a transonic surface's hinge moments, which is why
  fast aircraft have powered controls, are not modelled. A linkage's
  differential travel (the ailerons') changes its gearing only at the
  centre, and the float is taken with the gearing there. The roll
  spoilers' and the trim tabs' own hinge moments, a tab's own lift
  (but its float of the surface is flown), and the airframe's twist
  under aileron load (aileron reversal) are left out. Every hinge
  moment coefficient but the 172's elevator's and ailerons', every
  gearing, the PC-21's servo tab ratio and its booster are estimates
  (each aircraft's flight.toml and README); the 172's wheel travel is
  what owners measure, not a document's. The keys' and gamepad's force
  goes to the nose wheel's steering as it went before, as the pedals'
  share of their travel. The PC-21's automatic yaw compensation is a
  law of our own (tab angle in proportion to torque over dynamic
  pressure), as its real one is not published; its gain and both
  aircraft's rigging are set by `flight_rig` for one cruise (and the
  PC-21's climb), and the conditions they are rigged in are estimates
  for the PC-21. Geared (Flettner) tabs are flown as part of their
  surface's hinge moments, not each on its own, and the tab that moves
  with an airbrake is drawn but not flown. An airbrake is drag only,
  with no pitching moment of its own.
- **The 172's pitch and yaw** (`assets/aircraft/c172sp/handling_test.rs`,
  its README's Handling). Against the derivatives NASA Langley and the
  University of Kansas identified from flight, each at its own loading,
  the model's tail is too stiff in pitch (Cm_alpha +85 % against
  Langley's), its elevator too strong (+56 %), its fin too stiff in yaw
  (Cn_beta +78 %) with too little side force (-39 %); its pitch and yaw
  damping are right. Flight's own trim curves, which need no inertia,
  agree with its identified figures, so the gap is the airframe's, not
  the identification's. Taken apart, the model agrees with a handbook
  build-up and with NASA's full-scale tunnel test of a high-wing single
  (TN D-7149): the wing's and tail's lift slopes, the downwash at the
  tail (dε/dα 0.32, DATCOM 0.31) and the fuselage's moment (Munk's, which
  matches the tunnel's tail-off measurement; Multhopp's, about half of
  it, does not and was tried and taken out). The propeller's power
  makes the tunnel's airplane less stable (0.07 of the chord in
  -dCm/dCL from no thrust to climb), and the model hardly at all (0.004):
  the wing's turning of the slipstream is not modelled; at cruise it is
  worth a few per cent of the chord, by the tunnel's figures and by
  Langley's own idle-against-cruise runs, not the gap. The elevator's
  and rudder's effectiveness are Lowry and Polhamus's (NACA TN 3911) for
  their chord ratios, extrapolated past the chart; the fin's sideslip is
  DATCOM's sidewash correlation's (`Aircraft::sidewash`). The tests hold
  each gap at its present size.
- **Loading** (`sim/src/loading.rs`). Loads are point masses at their
  stations (a pair of seats or tanks two half masses). So the two sides
  always carry the same: a pilot alone in the 172S's left seat, which
  in the real airplane weighs the left wing down by about 180 N m (a
  77 kg pilot 0.24 m left of the centreline, half the engine's torque
  in cruise), and fuel burnt from one tank, are not modelled. The inertia of a
  loading is the reference loading's with its loads swapped for the new
  ones, so the empty airframe's own inertia never enters, but the
  reference's is Roskam's for a 172 at 2645 lb and the stations' heights
  and spans are estimates. The empty weight and arm are those of the
  handbook's sample airplane. Fuel is a load the pilot sets: the engine's
  burn does not lighten the aircraft or empty the tanks.
  `Aircraft::loaded`, which the handbook tests use, scales the inertia
  with the mass instead.
- **Integration** is semi-implicit Euler at 250 steps a second.
- **Instruments.** The airspeed shown (`ias`, and the HUD's) is
  calibrated airspeed, what an instrument without errors would show: the
  pitot-static system has no position error. A real one does, and it is
  largest slow and with flap: the 172S's indicator reads 51 knots at 57.6
  KCAS with 10 degrees of flap (POH figure 5-1). A handbook's KIAS must be
  converted with its calibration table before a test flies to it, as
  `handbook.rs` and `//session:takeoff_test` do.
- **The sky** (`sky/`, `render/shaders/atmosphere.wgsl`):
  - The haze is the same everywhere, falling off with height
    above sea level rather than above the ground, one layer of one
    OPAC type: no free-tropospheric or stratospheric background
    aerosol (OPAC's 0.018 of optical depth), no humidity growth of
    the particles, and its albedo and asymmetry are OPAC's at 550 nm
    at every wavelength.
  - The atmosphere is a sphere fitted to the ellipsoid at the camera, not
    the ellipsoid. Along a line of sight to the horizon from anywhere up
    to 100 km the two part by under 0.03 degrees of dip, under a pixel.
  - Light through the air is carried at sixteen wavelengths, within
    0.2% of the whole spectrum (Spectral accuracy, above), but surfaces
    are in three channels: their reflectance is taken as even across
    each channel, and the light a surface sends through the haze as a
    grey surface's would be. Light that is not the sun's (the moon's,
    the stars', the night sky's) is weighted across the wavelengths as
    sunlight is.
  - Scattering is single, plus Hillaire's approximation of all higher
    orders as isotropic. The ozone layer has Bruneton's triangular
    profile, not a measured one; above 86 km the air's density is the
    standard atmosphere's top layer carried on.
  - The ground the sky sees, for light it sends back up and below the
    horizon where no terrain is drawn, is a sphere at sea level of
    reflectance 0.15, not the terrain.
  - Refraction bends only the sun's and the moon's directions, and is the
    formula for an observer looking up through the whole atmosphere; it
    is held at its value one degree below the level for what is seen
    lower, as from an aircraft. Sunlight is not bent on its way through
    the air, and the sun's disc is neither flattened at the horizon nor
    darker at its limb.
  - The night sky's own light is Krisciunas and Schaefer's dark sky of
    22.0 V mag per square arcsecond at the zenith, grey: no Milky Way, no
    zodiacal light, and no airglow varying with the solar cycle. The air
    it lights is taken as lit evenly by it, and as scattering all it
    takes out. Light pollution is the sky's glow over the land's own
    lights (Night, below), within 64 km of the camera.
  - The moon is lit by the sun alone: no earthshine on its dark part, and
    no lunar eclipse. Moonlight has the sun's colour. Its brightness law
    leaves out the surge within 7 degrees of full. The moon casts no
    shadows.
  - A solar eclipse dims the sunlight everywhere by what is covered as
    seen from the camera, not by what is covered as seen from each point.
  - Stars are placed without annual aberration (20 arcseconds) or
    refraction, and their colours are black bodies.
  - Time before 1972 takes TAI - UTC as 10 s, and UT1 as UTC: errors of
    seconds in time, a few arcseconds in the sky. Polar motion is left out.
- **Clouds** (`clouds/`, `render/shaders/clouds.wgsl`,
  `cloud_march.wgsl`; World, "Clouds"):
  - Layers are the same everywhere, as a METAR's are: no fronts, no
    weather from data, no layer that lowers towards the coast. Only
    cumulus, stratocumulus, stratus and cirrus: no cumulonimbus, no
    towering cumulus, no altostratus or altocumulus by name, no rain,
    snow, virga or icing, and nothing of the cloud acts on the flight
    model: no updraughts under cumulus, no turbulence in them.
  - The water in a cloud grows at one rate for every kind, from one
    droplet size, and cirrus has one optical depth; a cloud's shape is
    noise held to its kind by a profile in height, not the outcome of
    convection: cumulus do not grow, rain or die by their own physics,
    only by the epochs of the noise.
  - The noise textures repeat, every 128 texels (5 km of columns for
    cumulus, 1.5 km of billows, 96 m of detail); each layer and epoch
    sees them from elsewhere, and the weather map, which does not repeat,
    decides where cloud is. A cumulus's tower stands along the camera's
    vertical, not each place's: 12 m of lean at the top of a 1.5 km tower
    50 km away. The weather map is 300 km across; beyond it a layer is
    its mean cover everywhere.
  - The CPU's field, which the visibility, the ceiling and the sun at
    the aircraft come from, has no erosion: the drawn cloud is less at
    its edges than the reported one, the same inside it. And the CPU's
    sun at the aircraft is marched through the whole field, the GPU's
    light through the columns read linearly: the two differ at an edge.
  - The light is approximated: the march towards the light is four
    samples over 240 m and one at 1.5 km standing for a kilometre (two
    and that one where less than 0.7 of what is behind still shows), and
    sees nothing else; the moon's light is marched along the sun's path;
    the light from around a sample is worked out again only every 30 m
    of height or 300 m of the ray, and taken as even, from the layers above and below on average and not
    from the clouds there; and there is no light from one cloud onto
    another but through those averages. A layer does not shadow another
    except through the sun-shadow table where it falls on the ground.
  - The light from the layers above on the sky, the haze, mirrors and
    the ground's diffuse light is the layers' average, not where the
    clouds are: a hole in a broken layer does not brighten the sky's
    light on the ground below it, though the sun through it does.
  - Cloud shadows on the ground come from the heightfield's ground,
    60 m apart within 7.7 km of the camera and 480 m beyond, 61 km out,
    marched without the detail: their edges are softer than the clouds'.
    Beyond the heightfield the ground is lit by the layers' average.
  - The marine layer is worked out over the heightfield's coarse level
    around the camera, 123 km across and 480 m apart: a gap narrower
    than a couple of points is not seen, and beyond the level there is
    no marine layer at all, so from high up its deck ends 61 km off. Its
    sea is water the wind has crossed 40 km of, so on a wind off the
    land it has none. The heating that burns it off is one figure for
    every land and every coast, the bay's water counts a fifth of land,
    and its inversion and thickness are one day's, not a forecast.
  - The clouds are kept from frame to frame (`cloud_resolve.wgsl`): a
    pixel's own ray comes every 16 frames, and in between it is what
    the frames before saw there, moved with the camera and the wind but
    not as the clouds change: a cloud changing faster than in a quarter
    of a second lags. Where the camera has just come to see past
    something nearer, or turned to see what it has not seen, the clouds
    are this frame's quarter-size rays spread over the pixels until each
    pixel's own ray comes, up to 16 frames: in a fast turn a band at the
    side it turns to is softer. A thin cloud before another is moved by
    one distance for both, and lags a little as the camera passes it.
    Where something near moves across the clouds, a propeller, what it
    uncovers is this frame's rays around until the pixel's own ray
    comes: faint lighter blades trail it.
  - The march's steps begin a share of a step in that changes from
    pixel to pixel and turn to turn, which the accumulation averages
    out; on a still the thin edges of near clouds keep a faint grain.
  - The noise is bytes and a GPU's filter weighs texels to its own
    precision, a part in a few hundred of a texel; the CPU's field
    filters the same bytes exactly: the instruments' visibility at a
    cloud's edge may differ from what is drawn by a few percent.
- **Water** (`render/src/water.rs`, `render/shaders/water.wgsl`):
  - Waves are normals on a flat surface, not displaced geometry: the
    horizon is a straight line however high the sea, a crest does not
    hide what is behind it except as the seen-slope remap stands for it
    on average, and from a few metres the surface does not rise and
    fall. Displacing it would take the terrain's water drawn as a mesh
    of its own, fine near the camera and coarse away (a projected grid
    or a quadtree of its own), evaluating the same bands in the vertex
    shader, with the land's skirts and the aircraft's shadow made to
    meet it; the shading would stay as it is.
  - Waves shorter than 25 cm are never drawn, only shaded statistically:
    no single capillary ripple or sparkle close by.
  - No swell: waves from distant storms are not a function of the local
    wind, and there is no data for them. With weather from data, swell
    would come as a height, period and direction and be added as a
    narrow spectrum of its own (Ochi and Hubble, 1976).
  - The water is deep: waves do not feel the bottom, though the south
    bay is a few metres deep, where they would be shorter and steeper
    (TMA, Bouws et al., 1985); the tiles give no depth.
  - The spectrum is Elfouhaily et al.'s, its short-wave part multiplied
    by the Pierson-Moskowitz cut-off as published implementations do (as
    printed it grows without bound towards long waves), and scaled to
    Bréon and Henriot's slope variance: below 3 m/s the spectrum alone
    would have up to twice as much. The waves' directions are folded to
    travel downwind; the spectrum's spreading is the same both ways. They
    move by the dispersion relation with standard gravity everywhere,
    0.14% off the true speeds at the equator and poles, so that a
    wave's phase is the same wherever it is worked out.
  - The fetch is counted on the heightfield's coarse level, 480 m
    apart, over the tiles' water, straight upwind, and out to 2,000 km;
    beyond the level, 61 km from the camera, the sea is fully developed,
    where nothing is drawn anyway. Waves are drawn for the wind at 10 m,
    which is the weather's one wind down to the ground.
  - The statistics' slopes are a Gaussian fit: Bréon and Henriot's
    skewness and peakedness are left out (a few percent of the glitter).
    The drawn waves' slopes are a sum of some 300 waves a band, near
    Gaussian, and the mixing of two regions at a face leaves out the
    slope of the mixing itself, small over 16 of the band's longest
    waves. A band's waves move as one wave of its middle wavenumber
    would, to first order: those across the wind keep half their speed
    and more, too slow.
  - Drawn waves shade the sky they mirror darker than the statistics
    do close to the horizon and brighter looking down: over a patch of
    them, 10.3 m/s, -24% at 3° below the horizon, -13% at 6°, +5% at
    20° (the waves summed as plane waves before the tiles: -22%, -10%,
    +8%). `seen` moves the slopes towards the eye for the crests in
    front, but the drawn waves' shadows on each other and the
    statistics' masking are not the same at grazing views; the
    patch's test holds 20° and 45° only, and `//app:water_test` holds
    the page to within 15%.
  - Above about 15 m/s the slope and whitecap fits are carried beyond the
    winds they were measured in. Whitecaps are where the sea is highest,
    taken as Gaussian, not where waves break; they neither drift nor
    fade behind a breaking crest, and foam is the same white at every
    age, Koepke's average. A calm sea keeps Bréon and Henriot's
    intercept, σ² = 0.004, the roughness their calmest seas had; no other
    floor is added.
  - Every water is open ocean of 0.2 mg/m³ of chlorophyll, at 35 ‰ and
    15 °C: the tiles do not say which water is a turbid bay, a lake or
    the sea, so San Francisco Bay is drawn blue, not its real greenish
    brown, and lakes salt. The water is deep: no bottom shows through.
    The light from below is taken as even in direction under the surface.
  - Nothing but the sky is mirrored: no terrain, no aircraft, and no
    stars as points. Near a shore or under hills the water mirrors sky
    where it would mirror land. To have the terrain, the scene would
    need its water drawn in a pass after the rest, reading the resolved
    scene and its depth (screen-space reflection, which misses what is
    off the picture), or a second drawing of the terrain mirrored in the
    sea's plane, which doubles the triangles, a budget of about 1.4
    million more; both blurred by the slopes as the sky is.
  - The quadrature mirrors a sky that varies with direction to within
    about 10% of the integral over the slopes (2% for the glow about the
    sun); the total share of the sky is exact but for taking the slopes
    as even with their spread along the line of sight (under 1%).
  - Facets that would mirror the water itself are counted as hidden, as
    single-scattering microfacet theory has it: light bounced from wave
    to wave is lost, a few percent of the reflection in strong wind.
  - The sky the water mirrors is that of the atmosphere's sphere at the
    camera, as everything else's is, with the water's height above sea
    level; the sun's and the moon's light on the water is worked out at
    the terrain's vertices, as the land's is.
- **Shores** (`tiler/src/hydro.rs`; Terrain tiles, "Water"):
  - There is no tide. The sea stands at mean sea level, taken as the
    EGM2008 geoid, which on this coast is true to a decimetre or two.
    What the tide covers and uncovers is drawn as it is at mean sea
    level, always.
  - A tile's sample is ground or water and nothing else. Tidal flats,
    salt marsh and salt ponds are landmarks to a pilot, and are drawn
    as grass, grass and blue water. OpenStreetMap has them
    (`wetland=tidalflat`, `wetland=saltmarsh`, `landuse=salt_pond`; in
    the bay only 112 flats are mapped, so mud would rather come from
    "on the sea's side and above sea level"), and the shore file could
    carry them. Drawing them needs a kind for every sample: a third
    plane in the tile format (`terrain/src/codec.rs`), a rule for
    halving a plane that cannot be averaged, four more bytes in the
    terrain's vertex, and colours in `terrain.wgsl`, the ponds' from
    their salinity, which nothing mapped gives.
  - A still water's level is one survey's, on the day it flew: a
    reservoir is drawn as full as it was then. A water whose outline
    holds no surveyed sample, smaller than 10 m or outside the survey,
    is left out (712 of 11,679 in the bay area), as are 8 whose
    outlines do not close.
  - A tidal slough or river mapped as an outline on the land's side of
    the coastline, and not tagged tidal, keeps the level the survey
    flattened it at, which at low tide is up to a metre below the sea
    it opens into: a step in the water where they meet. Only 53 waters
    in the bay area are tagged tidal. Raising such water to sea level
    needs to know that it connects to the sea, which the outlines do
    not say and a search over the grid would.
  - A running water takes the survey's heights under the map's outline.
    Where the outline is wider than the water was, it runs up the bank
    or over the foot of a levee.
  - The `world` set knows none of this: its water is ETOPO's ocean and
    the lakes of a table, 600 m to a sample, and everywhere outside the
    bay area a lake is land.
  - Three islands of the Delta, 78 km², are dry ground metres below
    sea level with nothing a sample wide between them and the river:
    right as drawn, but the flight model's ground has no levee there
    either.
- **What buildings are made of** (`building::look`; Buildings, "What
  they are made of") is chosen by region, from `assets/buildings/
  styles.json`, a region a box of latitude and longitude with its
  shares. There is one region, `default`, everywhere: its homes' walls
  and roofs are the Pacific census division's (EIA's RECS 2024), its
  low-sloped roofs fitted to what Berkeley Lab measured over San
  Francisco and San Jose; elsewhere they are not right, and a region of
  its own is an entry in the file. Estimates still: how colours share a
  material, offices', flats' and sheds' walls (EIA's CBECS gives
  commercial walls by region, not read yet), the materials' colours but
  shingles' and a cool roof's, and how large a house is. A dataset of
  roof albedo per place that would check the roofs where they are, CC
  BY 4.0, covers San Francisco only: Yi et al., Sci. Data 12:789
  (2025), one 1.47 GB GeoTIFF at 0.6 m (Figshare 27850965), learned
  from Berkeley Lab's own 2009 roofs, so no independent check of them;
  not pinned.
- **Landmarks** (`landmark/`, `surveyor/`, `modeller/`; Landmarks,
  below). One bridge is drawn; nothing is flown into yet: a landmark
  has no collision shape, and an aircraft flies through it.
  - A landmark's shadow reaches 24 km from the camera and no farther,
    fading out from 19 km to 23 km along the cascade's axes: a deck 12 m wide is under a pixel from
    there. What casts into a cascade is what can shade it, at any
    distance: its cube swept towards the sun as far as a shadow from a
    caster's top can reach the lowest ground there is, and with the sun
    under two degrees without end (`app/src/casters.rs`). The bridges
    cast into the three finest cascades only.
  - The shadows' edges are as sharp as a cascade's texels and its
    filter make them, three or four texels: 7 cm close by to some 80 m
    at 20 km. The sun's own penumbra, a hundredth of the distance from
    what casts the shadow, is not drawn: a deck's shadow on the water
    15 m under it should blur over 14 cm, and is as sharp as the
    cascade. Within 150 m the cascades' texels are up to three of the
    cockpit's pixels, and an edge along a texel row steps.
  - The sky a landmark's vertex sees is reckoned from the landmark
    alone: the terrain hides none of it, nor do other landmarks, and
    the ground and the water under a deck are lit by as much sky as in
    the open, as is the aircraft under one. The light from the ground on
    a deck's underside is not lessened either. The bake is per vertex,
    so it is as coarse as the mesh: a long face with no vertices between
    its ends is shaded from them.
  - A part's thinness in a shadow map is reckoned square to its axis
    and the sunlight, as in the picture; a faint part behind another
    faint one, from the sun, is shaded by it as well as the other way
    round.
  - A bridge's lights are its roadway heads, under the ends of its
    poles' arms, and the channel's navigation lights of 33 CFR 118.65
    under its longest span, taken to be the channel (Night, below).
    Nothing of a landmark, its lights included, is mirrored in the
    water.
  - What a bridge's description does not hold is filled by the rules of
    `landmark/src/girder.rs`, each marked as a rule in the plan the
    build writes: the piers no survey saw (74 of the Dumbarton's 84),
    the depth and shape of the girders, the shape of the piers, which
    are two round columns under a beam whatever the real ones are, and
    of the poles. There are no bearings, joints, signs, fenders, or
    railings one can see through, and the main unit's steel boxes are
    one body. A line painted on the road that is not parallel to the
    axis is refused, not drawn bent.
  - The road on the ground meets a bridge's deck where the survey
    found the deck to end (Roads, below), and the deck is eased to the
    ground there over its last 10 m: the lidar's deck is moved by a
    few decimetres where the terrain, smoothed over 10 m samples, is
    off the real causeway. The road's width and lanes before the deck
    are the rule's for its class, not the deck's.
  - The list of landmarks is one file; it is laid out to become pages
    along the terrain index's tree (`landmark/src/index.rs`) and is not
    one yet.
  - A level of detail is chosen from the distance to a box about the
    whole landmark, so a long bridge seen end on is drawn finer at its
    far end than it need be.
  - No lidar has the middle 440 m of the Dumbarton Bridge, the channel
    span included: every survey of the bay stops about a kilometre
    from each shore. The deck's height there is interpolated and may
    be 1.75 m off; its piers there are not known at all.
  - The 2010 Dumbarton bridge check reads NAD 83(NSRS2007) as
    NAD 83(2011) (`surveyor/src/datum.rs`): up to about a decimetre
    along the ground and a couple of centimetres in height. The
    National Geodetic Survey publishes the difference as grids
    (NADCON 5). The bridge check only uses
    the heights of a near-level deck; the surveyor refuses to place
    anything by it.
  - OpenStreetMap's positions have no epoch and no stated accuracy.
    They say where to look for a deck in the lidar and what runs over
    it; where the lidar has a hole, the mapped line is all there is,
    moved sideways by what the survey found at the hole's ends (1 m
    here).
  - Mean sea level is taken as the EGM2008 geoid where a bridge's
    clearance above mean high water is checked: true to a decimetre or
    two on this coast.
- **Roads** (`road/`, `paver/`, `render/shaders/roads.wgsl`; Roads,
  below). Drawn, not driven on: no vehicles, and the flight model's
  ground knows nothing of them.
  - **Bridges are the map's and the rules'** (Bridges, below): every
    deck is a girder or slab deck, whatever it is; towers, cables,
    trusses, arches and movable spans are not made, and 182 decks are
    named so in their summaries (the Golden Gate, Richmond-San Rafael
    and Carquinez bridges among them, and El Camino Real's concrete arch
    over San Francisquito Creek). Lidar sets the heights of 19 decks,
    those the pinned tiles of the 2025 survey cover; the others' are
    rules. The terrain is 3DEP's bare earth at 10 m, which smooths an
    embankment's crest by a metre or more, so a deck that must clear a
    freeway is carried on over its approach until a 6 % grade comes
    down to the drawn ground, on fill where it is no higher than 3 m
    over it and on piers where it is higher, which some real
    embankments are. An embankment's end at the abutment is upright,
    not a spill slope, and its sides are grass, not what the ground
    beside it is. Where the road on the ground ends at a junction
    first, the deck comes down steeper at its end: 494 decks have grades
    over the rule's 6 %. Decks cast the sun's shadow only to 900 m from
    the camera and only from parts at least a texel thick; the sky's
    light under a deck is not lessened, on the ground or on the deck
    below. Small streams are not drawn as water: the map has them as
    lines with no width, and many, San Francisquito Creek among them,
    run dry in summer. Where a ramp leaves a viaduct the viaduct's
    barrier runs on across the ramp's roadway. Bridges are made for the
    box of the `bay_area` terrain only.
  - **Widths are rules** for all but 0.5% of ways (the `width` tag);
    lanes are tagged on nearly every motorway and on a tenth of
    streets. A rule's width is a design standard's, and built roads
    fall short of it: where a freeway's carriageways are mapped nearer
    each other than the standard's shoulders allow (State Route 84 at
    the Dumbarton Bridge, 12 m apart and 17 m wide by rule) they
    overlap, and the one drawn on top hides the other's inner edge. The
    parking lanes that make a street 34 ft wide are an assumption with
    no source read (`road/src/rules.rs`).
  - **Paint is by rule from the class and the number of lanes**: every
    lane the same width, the centre in the middle, a double solid centre
    line everywhere, lane lines of the fast pattern on motorways and
    trunks and of the slow one elsewhere. No turn lanes, tapers, gores,
    stop lines, crossings, arrows, words, raised markers or kerbs. Paint
    stops for the width of any road that joins or crosses, which is
    more than a real junction takes out of a through road's lines.
  - **A road is a line with a width**: no squares, car parks or other
    areas (`area=yes` and everything mapped as an outline are left
    out), no widening at junctions, and a divided road is two lines
    with whatever the terrain has between them, not a median. Raceways
    are left out.
  - **A road lies on the ground as drawn**, so across a slope it is
    tilted as the hillside is, not cut level into it, and its length is
    measured on the ellipsoid, not up and down the grades. A tile's
    table has one length for a degree of latitude and a straight line
    between its southern and northern lengths of a degree of longitude:
    right to 0.01% in the finest tiles and 1% in the coarsest, where a
    road is under a pixel wide.
  - **Lesser roads go early.** A class is drawn to where a pixel is half
    the sample spacing of the coarsest level that holds it: streets to
    19 m, service roads and tracks to 9.5 m, paths to 4.8 m, a third to
    a half of a pixel wide and not the sixteenth at which they would
    vanish of themselves. Holding them further out would make the
    coarse tiles megabytes. A city from 15 km and more lacks its grain.
    And a class appears late where its tile does: detail pops in as
    finer tiles arrive, the terrain's own rough edge.
  - **Railways** are one track to a way, in ballast, with two rails:
    no ties, no points, and light rail that runs in a street is drawn
    in ballast all the same. Trams and cable cars are left out.
  - **One jurisdiction to a build**: every way of the extract is taken
    to be California's. An extract that crosses a border needs the
    jurisdiction per way, from the boundaries the map has.
  - **Towards the horizon**, where a pixel is longer on the ground than
    2.8 terrain samples, a road is no longer a line but its share of
    the ground, in cells of four samples and coarser: a grey tint that
    is right on average and has no edge. At a tile's edge that share is
    read from one tile only.
  - **OpenStreetMap's positions** are good to a few metres, and nothing
    moves a road onto the lidar's or the terrain's own idea of where it
    is: a road beside water can lie partly in it, and is then drawn
    only as far as the ground is dry.
  - **At night** roads are lit by rule (Night, below); paint has no
    retroreflection, and there are no cars' lights.
  - **Airports** (Landmarks, "Airports"). Palo Alto and San Carlos have surveyed buildings and pavement.
    - Its lights are drawn at night (Night, below), their places by
      rule; the fixtures' bodies are not drawn: edge lights, the boxes
      of the glide slope indicators.
    - Not made, because no source has them: taxiway edge lines, the
      marks of the tie-downs (the map has their places, not which way
      they lie), signs, the segmented circle the record says the
      airport has and nobody places, fences (mapped, and there is no
      material that is neither a wall nor nothing), parked aircraft,
      vehicles, trees. The touchdown zone markings of a precision
      runway are not generated; Palo Alto's has none.
    - The outlines of the runway's numerals are the generator's own,
      to the proportions of the FAA's figure, which is a drawing and
      not data. The lights' places are rules of the FAA's circular,
      AC 150/5340-30J, which `landmark/src/aerodrome.rs` cites
      paragraph by paragraph; no survey of the fixtures was had.
    - All the pavement is taken to be of the runway's surface: lidar
      does not tell asphalt from concrete. It is found by how little
      of the lidar's pulse it sends back, so pavement much lighter
      than the runway's is missed and dark bare soil joined to
      pavement would be taken for it. Roads and car parks inside the
      airport's mapped outline that join its pavement are drawn as
      pavement; the public roads outside are not drawn.
    - Rubber where aircraft touch down, oil under the tie-downs, cracks
      and patches are not drawn: the pavement has the shared
      materials' mottling and its paint is worn unevenly, both by
      earth-fixed noise.
    - A building whose outline is not nearly a rectangle gets a level
      roof, whatever the lidar has. So does a roof that fits no simple
      shape, at the height nine tenths of it are below: the control
      tower is its mapped outline 12 m high, with no cab, gallery or
      aerials. Walls have no doors
      or windows. A wind cone hangs level to the east whatever the
      wind. The beacon's mast is a pole, whatever it is.
    - The pavement is on the terrain the simulator draws, which here is
      3DEP's at 10 m and is within half a metre of the lidar's runway
      (`//assets/airports:kpao_test`). It is not the lidar's surface:
      a kerb, a crown or a drain 10 m samples do not hold is not there.
      At San Francisco that terrain steps a metre and more between
      neighbouring samples along the runways, so the pavement's 1.6 m
      level is on the finest lattice, 493,744 triangles where a smooth
      ground would allow a coarser one: until the runways are cut into
      the terrain, the near half of the airport seen from a final costs
      several times what the view needs.
    - An aircraft parked at the pavement's edge, not wholly on it, is
      no hole in it and stays out of the pavement, in its own shape.
    - The pavement is a mesh of each landmark's (`landmark_paving`):
      where two airports' pavements overlap, both are drawn, blended
      one over the other.
    - What the airport costs is timed only on the GPU worker, which
      others share (then `//gallery:gpu_time`, now `//gallery:bench_worker`; Performance). With the clouds
      in, the least of three runs' medians with the GPU at full clock
      (2026-11-27): the start on the runway takes 4.6 ms of its RTX
      3060 a frame at 1280 by 720, where the airport's own sheet of
      shapes took 6.5; the cockpit's view 4.3 against 5.7, and 2.7
      against 3.5 at 640 by 480. At 640 by 480 on the runway the scene's
      pass took 2.7 ms either way in those runs, and 1.4 against 2.5 in
      earlier ones: the worker's times are not finer than that. No
      device's benchmark in `perf/` has the airport in it yet.
    - FAA positions are read as NAD 83(2011): the record does not say
      which adjustment of NAD 83 a survey used (`landmark/src/faa.rs`).
- **Shadows**: terrain finer than the heightfield's 60 m casts none, nor
  terrain more than 46 km away towards the sun; the terrain is in none of
  the shadow maps, so a levee or a building's lidar ground casts no
  shadow of its own; the moon casts none. Buildings' shadows: Landmarks,
  above.
- **Exposure**: the eye's quick adaptation is modelled, its slow dark
  adaptation over tens of minutes is not. How much of Ferwerda's
  darkening of night is shown, three quarters, is a choice for a display
  of 100 cd/m² (`render/src/metering.rs`), as is where the tone curve's
  toe begins. The eye adapts to the picture as a whole: a town far
  brighter than the bay and the sky beside it is not seen with an eye
  adapted to each in turn, as a real one would. It adapts to a flashing
  light at its mean, not to each flash as it comes, which an eye does in
  part; it adapts to the lights' veil in the middle of the picture,
  where the eye is taken to look; and it keeps the lights, the aircraft's own and their glare, out
  of the night's cap on the brightest. The landing light on a landmark
  is counted among the brightest, being rare.
- **Night** (Night, below):
  - *Where the lights come from.* Mapped `lit` tags establish whether a road of a
    supported class has lamps. Elsewhere the build uses the buildings
    around the way and a fixture schedule for its class. Municipal heads
    use the midpoints in Albany's street-lighting evaluation, ramps use
    Caltrans's interchange design, and all heads share Caltrans's 3,000 K
    white. Each lit way contributes light to nearby mapped buildings,
    parking and commercial land. Their relative weights and Tucson's
    estimated ratio of other light to street light are estimates for places
    without local inventories. The independent VIIRS test checks the
    resulting radiance of five suburbs and downtown San José. It is all
    one white, and all of it Lambertian light from the ground: a
    building's walls and windows, and light sent up directly by
    fixtures that are not full cutoff, are not modelled, and nor are
    cars, signs and floodlights as such.
  - *One jurisdiction.* The street lights' table is one for the
    picture, the jurisdiction of the tiles of roads that arrived (a
    tile says whose rules made it).
  - *Pools of light* are on the ground the road lights and within the
    reach of its cell (two samples of the tile beyond the pavement);
    they light the ground as matt, light no landmark and cast no
    shadow; a head's light is not stopped by anything. Where a pixel
    is long they become their mean over the road's band, drawn as the
    land's points at a reflectance of 0.1, not the ground's own.
    Freeways are unlit between their interchanges, as Caltrans's are;
    cars' headlights, which light a freeway seen from the air, are not
    modelled.
  - *Lights drawn as points* are the airport's, the bridge's, the
    obstacles' and the aircraft's own: a road's heads are seen only by
    the light they shed, which is right for full cutoff heads seen
    from above and wrong for an eye below them, on the ground or
    flying lower than the heads. Their glare is CIE 146's for one eye
    of 25, the same for every viewer, and is hidden where the light is,
    not where its veil falls: a veil is in the eye. A light in haze has no halo of its own
    scattered light. Flashes are drawn by Blondel and Rey for at least
    0.1 s (`lights::fixture`).
  - *The land's points* are a statistical pattern on the noise lattice,
    not the real windows and lamps; seen from close by they lie on the
    level ground, not on walls or at a lamp's height.
  - *The sky's glow* is single scattering of the land's light, which is
    taken as Lambertian and blurred over about four times a point's
    height; light that leaves the ground near the horizontal and
    carries far, and light scattered more than once, are left out: so
    the low air over the dark marsh beside a lit town stays dark, and
    the glow near the horizon ends at an edge sharper than a real one
    (`kpao-short-final-night`, `kpao-runway-night`). Only land within
    64 km of the camera counts, at 1.2 km.
  - *Apple Park* uses circular sections of the measured roofs. Four equal
    floor heights and 1.8 m deep, 0.3 m thick shading blades approximate
    the glass facades. Glazing has uniform warm interior luminance
    (12, 9.5, 7 in the renderer's linear RGB luminance units); room
    occupancy, individual luminaires and glazing transmission are unresolved.
    The park has simplified crowns at lidar peaks and an equal-area circle
    for Duck Pond. Paths use the ordinary map layer. Underground rooms,
    park pavilions and the individual solar modules are omitted.
  - *The KGO towers* have the taper and orientation measured in lidar.
    The lattice uses regular X-bracing, with leg diameter one twenty-fifth
    of a base side and braces half that diameter. Each concrete pedestal
    is as wide as its measured height. Paint colours are approximate.
    The narrow service embankment uses the ordinary terrain.
  - *Obstacles* generally stand where the FAA's file puts them (20 ft to a mile),
    their lights at the heights its height above ground gives, on the
    drawn ground; intermediate levels of lights are a rule, Figure A-6
    of AC 70/7460-1N not having been read; flood-lit obstacles have no
    light drawn. The FAA promises no archive of the file: it is pinned
    to a cycle the Internet Archive also holds, the same bytes, and if
    both go the build stops at the download
    (`third_party/faa_dof/MODULE.bazel` says how to repin).
  - *The aircraft's lights* are at the regulation's least intensities;
    the landing and taxi lights' places and beams are rules; the
    landing light lights the ground and landmarks but not the aircraft
    itself, and the aircraft's lights cast no shadow. The cockpit has
    no panel, so two keys stand for the five switches.
  - *Where there is light*: only the bay area's tiles of roads have the
    land's light. Elsewhere on earth nothing is lit but obstacles,
    airports and bridges with lights in the build, which today are in
    the bay area too.

## Aircraft

The simulator flies the Cessna 172S in `assets/aircraft/c172sp/` and the
Pilatus PC-21 in `assets/aircraft/pc21/`, chosen from the aircraft menu
(L) or with `aircraft=` in the page's query. Each one's flight model is
`flight.json`, which the build makes from `airframe.toml` (the geometry)
and `flight.toml` (what geometry cannot give), and its shape is a glTF
binary that the build makes from `model.py` with a pinned Blender. `assets/aircraft/README.md` is the contract for
these files and says how to add an aircraft; `tools/blender/README.md`
describes the model build.

### The flight model

Built up from the airframe's geometry, as X-Plane's is, not from tables
of coefficients, so that an aircraft can be flown from its dimensions.
`sim/src/aero.rs` has the whole account; in short:

- **Strips.** Wing, tailplane and fin are cut into spanwise strips. Each
  meets its own local flow (the aircraft's motion and rotation there,
  the velocity the other strips induce, the propeller's slipstream) and
  has a section model good at any angle of attack: thin-aerofoil theory
  while the flow is attached, a flat plate once it has separated, and a
  separation state between them that lags the angle of attack. Flaps
  and control surfaces shift a strip's zero-lift angle, moment and
  stall.
- **Induced flow.** Every strip is a horseshoe vortex (Phillips and
  Snyder's numerical lifting line). Induced drag, the spanwise loading,
  which part of the wing stalls first, and the downwash at the tail,
  with the time the wake takes to get there, follow from the geometry.
  Near the ground each horseshoe has a mirror image: that is the ground
  effect. Tested on bare wings against Prandtl, Glauert and
  Wieselsberger (`sim/tests/wing.rs`).
- **Propulsion.** A blade-element propeller with a momentum inflow, on a
  piston engine whose power follows manifold pressure, speed and air
  density, or on a turboprop: a flat-rated gas generator that lags the
  power lever, limited by airspeed and by its inlet's pressure and
  temperature. A propeller is fixed-pitch, or governed to a speed between
  its low pitch stop and feather. Thrust, torque, slipstream over the
  tail, P-factor and gyroscopic moments come out of it, along whatever
  axis the shaft has; static RPM is what the propeller holds the engine
  to. The state carries the propeller's speed and how far it has turned
  (`State::engine_speed`, rad/s at the propeller, after any gearbox, and
  `State::propeller_angle`; `State::propeller_speed` is the speed as the
  drawn propeller and the engine's sound take it). The PC-21's governor
  holds 100 %, 1995 rev/min (EASA IM.E.38, the PT6A-68B's data sheet);
  on the ground at idle its blades sit on the ground stop and it turns
  at about 1,320. Cut off, it runs down; the fuel back on, it idles
  again. `the_propeller_follows_its_governor_through_a_run_up_and_a_shut_down`
  (`assets/aircraft/pc21/flight_test.rs`) flies that.
- **Gear and airbrake.** Retractable gear goes up and down at its own
  rate, not with weight on the wheels, and takes its drag with it; an
  airbrake comes out at its rate. Roll spoilers rise with the up-going
  aileron.
- **Controls** (`sim/src/controls.rs`). The keys and the gamepad's
  sticks are the force the pilot applies, not a position: nothing
  pushes back on a key or a thumb. A full key or a full stick is all a
  pilot has, by 14 CFR 23.143(c)'s temporary limits for the controller
  the aircraft has: 60 lbf of pull and 30 sideways on a stick, 75 and
  50 on a wheel with both hands, 150 on a pedal. Each surface goes where
  that force, through the control's gearing (the surfaces' travel over
  the hand's), balances the air's hinge moments on it, taken strip by
  strip in the flow each strip meets, the slipstream included:
  q S c (Ch_alpha alpha + Ch_delta delta + Ch_tab tab), its coefficients
  growing with Mach number by Prandtl and Glauert's rule. So slow, a
  small force takes a surface to its stop, as before; fast, the same
  force moves it less, and a pull gives about the same load factor at
  any speed: the stick force per g, 18 to 20 lbf/g in the 172S and 6
  to 8 in the PC-21, comes out of the model. Hands off, each surface floats where
  its hinge moments cancel: the elevator where its trim tab holds it,
  the ailerons and rudder where their trimmers do and the flow at them
  takes them. A control may have servo tabs, which take a share of the
  hinge moment off the pilot (the PC-21's elevator), a hydraulic booster
  that adds to the pilot's force up to what it can hold (the PC-21's
  ailerons), or, for aircraft to come, be powered, with an artificial
  feel and an actuator the air can blow back. Each aircraft's
  `[controls]` in `flight.toml` says what it has and where each number
  is from. Trimming takes the force off: hold a pull, trim until it is
  gone, let go, and the aircraft stays at that speed. At a fixed
  power, the tab sets the speed, and the speed the climb: at cruise
  1% of the tab's travel is 200 fpm in the 172S and 300 to 400 in the
  PC-21 (`flightlab::trim_sensitivity`; Controls has the step this
  asks for). Trim for level flight solves the steady flight for the
  tab (Controls). Flaps are a control too. The page's `?telemetry` sends the force held about each
  axis, N, in each second's record (`stick`).
  Scripted pilots (the tests', `flightlab`) fly by position
  (`Controls::by_position`): where a control should be, from where it
  floats towards a stop, and the force it takes up to all a pilot has.
- **Rigging.** A real aircraft is rigged to fly hands off in cruise, and
  so is each one here. The propeller rolls it left with its torque and
  yaws it left with its swirl on the fin and its P-factor; the
  aircraft's own trims undo that at the condition it is rigged for. The
  172S has a ground adjustable rudder tab and, for a heavy wing, the
  eccentric bushings at the wings' rear spars; the PC-21 has its
  engine canted 3.5 degrees right and 4 down, a rudder tab worked by an
  automatic yaw compensation with power and speed and from the cockpit,
  and aileron trim. `bazelisk run //assets/aircraft/<id>:flight_rig`
  sets the ground settings (and the compensation's gain) by flying the
  aircraft's `rigging.rs` conditions, reading off the aileron and rudder
  held from where they would float, and moving them by as much, as a rigger bends a tab between
  flights; it writes them into `flight.toml`. Away from that condition
  the tendencies come back: at full power at climb speed the 172S wants
  2.3 degrees of right rudder and rolls left at 2 degrees a second
  without, and the PC-21's pedals stay free but its torque rolls it
  left until trimmed. `lateral_test.rs` of each aircraft holds both.
  `flightlab::lateral` measures it all, and breaks the rolling and
  yawing moments down by source.
- **Nothing is scripted.** Stall, wing drop, spin entry and recovery,
  roll and pitch damping, adverse yaw, dihedral effect and the need for
  right rudder in the climb are consequences of the above.

What geometry cannot give is a short list of parameters in `flight.toml`
(section polars, how far each flap falls short of theory, drag scales,
propeller blade corrections, engine friction), each with its meaning,
range and source. `bazelisk run //assets/aircraft/c172sp:flight_fit`
adjusts the ones marked for it, within their ranges, to the handbook's
figures in `reference/`, and writes the values and a record of the fit
back into `flight.toml`. The tests then hold the 172S's built model to
299 handbook figures (`performance_test.rs`) and to published stability
derivatives and expected handling (`handling_test.rs`), and the PC-21's
to the 18 figures Pilatus and its type certificate publish (its flight
manual is not public); each aircraft's README has the outcome and what
could not be matched.

The step takes about 24 microseconds natively in cruise and 39 near the
ground (`bazelisk run -c opt //flightlab:bench`), half a percent to one
percent of real time, and allocates nothing.

### The model that is drawn

- **Loading.** `model/` reads the `.glb` into plain data: nodes, meshes,
  flat materials and the root's record of where the centre of gravity,
  the ground and the pilot's eyes are. Nothing about the Cessna is in
  code.
- **Placing.** The flight model's position is the centre of gravity and
  the model's origin is the manufacturer's datum, so the model is drawn
  with its `reference_cg` at the simulation's position. The cockpit
  camera sits at the model's `pilot_eye`. The chase camera is placed in
  units of the aircraft's reach, the radius of the sphere about its
  reference centre of gravity that holds the whole model
  (`model::reach`): 1.85 of them behind, 0.59 above, looking at a point
  0.084 above the centre of gravity, which is where the 172S (5.96 m)
  has always been seen from: 11 m behind and 3.5 m up. Every aircraft is
  framed alike: the PC-21 (6.92 m) from 12.8 m behind and 4.1 m up.
- **Moving parts.** Each frame the app poses the model's nodes from the
  flight: elevator, ailerons, spoilers, rudder and trim tab from the
  controls, the nose wheel from the pedals, the propeller from engine
  angle (`State::propeller_angle`), the wheels from the distance rolled, retractable gear, its doors
  and an airbrake from where the flight model has them, and the gear
  legs from how far the flight model's springs are pressed in. The elevator and the flaps are drawn where the
  flight model has them, not where the stick and the lever are.
- **Standing.** The flight model's gear springs start where the model's
  wheels hang with no weight on them and are as stiff as it takes to
  carry the aircraft where the model is drawn, so parked it stands with
  its tyres on the ground; tests hold both files to that.
- **Drawing.** One draw call: every vertex carries its node and its
  material. Surfaces are lit with the metallic-roughness model of glTF
  (GGX specular and Lambert diffuse from the sun, the sky and the ground
  as ambient light and as a reflection); `lit` in
  `render/shaders/common.wgsl` is the one place that does it. A model may
  have 64 nodes and 32 materials.
- **Shadow.** The aircraft casts its shadow on the ground and on itself
  from a shadow map of its triangles, square over the sphere that holds
  it (`aircraft_shadow` in common.wgsl), but for its rotors' blades,
  whose shadow is their disc's (below).
- **Rotors.** A propeller is drawn as what an eye sees of it turning.
  `model::rotors` finds every node that spins and has blades (a node
  whose triangles, seen along its axis, cover some radii only in part;
  a wheel is whole) and measures its blades from the mesh: their count,
  the hub, the tip, and in 24 bands from root to tip each blade's width
  seen along the axis, where its middle is (a scimitar blade's sweeps
  round), its pitch (how its surface rises along the axis across it)
  and its material. Nothing about one aircraft's propeller is in code;
  `//model:rotors_test` holds the measurement to the published figures:
  the PC-21's five blades, 2,388 mm across, 12 degrees at the 30 in
  station, and the 172's two, 76 in across, 60 in of pitch at three
  quarters of the radius. Each frame the renderer is told how far each
  node turns in the exposure (`View::aircraft_sweep`): the propeller's
  speed from the state times the exposure, which is the frame's time on
  the display (a still's and a clip's a sixtieth; `shutter=` in the
  address fixes it). What the eye takes in of a frame is the blades over
  its exposure and over the time the display then holds it: their place
  averaged with a triangle two frames wide (`rotor_cover` in
  common.wgsl). A box over one frame alone leaves a ripple that, at a
  blade's spacing or so a frame, steps backwards from frame to frame
  (the wagon wheel); the triangle leaves a tenth of it. The disc is an
  annulus in the plane of rotation (`Draw::Rotor`, aircraft.wgsl,
  `ROTOR`), each point as much covered as the blades over it in that
  time, in closed form: the comb of the blades, each a flat plate at its
  pitch seen along the line of sight, convolved with the triangle and
  with the pixel. At rest that is the blade sharp; turning faster than a
  spacing a frame it is the disc, five blades' width over the circle, a
  tenth to a quarter dark, darker towards the root. It is lit as the
  blade's surface is where it passes. In the hybrid scene it is drawn
  with one sample a pixel into a target of its own after the lights
  ("rotor disc", `DISC_LAYER`): its light, exposed and compressed as the
  scene's, by its cover, and its cover. The tone curve and the meter lay
  it over the scene with its clouds, its lights drawn as points and
  their glare (`disc_at`, composite.wgsl), all of which are behind it,
  so that flying in cloud the disc is seen against the cloud, and the
  runway's lights through it. The solid surfaces' depth and what the
  thin pass covers nearer (the nose, from the cockpit) hide it, read at
  its own pixel as a light is hidden; the target is read only within
  the rectangle the discs fall in (`disc_rect`). A few hundred
  triangles, no `discard`, and nothing written to the depth. With four
  samples (`samples=4` or `1`) it is drawn last in the scene's pass
  instead, blended over what is behind, which leaves the clouds over
  it. While the blades' tips blur less than half a pixel
  in a frame their own triangles are drawn, sharper than a flat plate;
  from there to two pixels (a few rev/min) they fade out, blended
  (`Draw::Blades`), as the disc fades in, so a propeller spooling up has
  its blades dissolve into the disc. The disc's shadow is the same
  average: the disc is drawn from the sun over the shadow map's square,
  as the share of the light it lets through (`Draw::RotorShadow`,
  aircraft_shadow.wgsl). The aircraft reads it where it is shaded
  (`rotor_through`); the ground does not. Read in the terrain's, the
  water's, the pavement's and the landmarks' fragments, at the M1's
  register limit, it cost 0.9 ms a frame whether a fragment was in the
  shadow or not (worked out there, rather than read, 3.8). So it is
  laid over what the solid pass drew, multiplied into its colour in
  place as a second draw of the edges' pass, which writes that colour
  anyway (`Draw::RotorDecal`, rotor_decal.wgsl; a pass of its own wrote
  the colour again, 8 bytes a pixel): each rotor's disc swept along
  the sunlight to the ground, a slanted cylinder whose inside faces are
  drawn, so that only the pixels the shadow can fall on are touched;
  each finds the point it shows from the solid pass's distance, the
  share of the sun the blades take there, and multiplies the colour by
  1 - (1 - through) * share, the share the sun's part of the point's
  diffuse light against the sky's and the moon's, channel by channel,
  at the normal the distances around the pixel give, its shadows from
  the hills, the aircraft and the landmarks counted. What that leaves
  out: the specular light is taken as shared as the diffuse; the colour
  multiplied is the scene's stored, compressed form, as if linear,
  which leaves a bright pixel a little light; what the thin pass draws
  (the buildings, the landmarks' thin parts) has no rotor shadow: the
  PC-21 parked at Palo Alto with the sun behind it and a hangar or a
  building a few metres ahead casts its fuselage's shadow on the wall
  but not the disc's, which falls on the ground in front of the wall
  and stops at its foot; nor,
  with one scene pass (`samples=4`), is the disc itself kept out of it.
  Against the shadow read where the ground was shaded, the gallery's
  pictures differ by a level at most but for a few pixels at the edges
  of the blades' shadows at rest. The gallery holds the PC-21's
  propeller at rest (`pc21-runway-spool`, whose clip spools it from 1
  to 1,800 rev/min), at idle (`pc21-runway`), at its governed speed
  (`pc21-runway-governed`, and in the air `user-2` to `user-4`) and from
  the front seat (`pc21-cockpit`), and `//app:propeller_test` that the
  page draws the blades where the state puts them and, turning, an even
  disc.
  What it costs on the user's M1 Pro (`//gallery:mac -- time`,
  2026-12-01, against `rotors=off`): 0.5 to 0.6 ms a frame from the
  chase camera (`user-1`, `user-3`, `kpao-runway`, `mount-diablo`) and
  1.6 ms from the cockpit (`kpao-cockpit`), of which the shadow, its
  map, the decal and the aircraft's read, is 0.2 to 0.3
  (`rotors=noshadow`), and the rest the discs: their pass, and the tone
  curve and the meter reading them within the rectangle they fall in.
  From the cockpit the disc's annulus spans much of the picture, most
  of it behind the nose; drawing the aircraft's depth before it, so
  that a depth test rejects that part before it is shaded, saved
  nothing and cut the disc off whole at the edges of the canopy, and
  was left out. `rotors=off` in the address leaves the discs and their
  shadow out, `rotors=noshadow` the shadow alone, to time them. The
  aircraft's own triangles are shaded as they were: the blades are
  drawn apart from them (`Draw::Blades`).

Not there yet: the model has no cabin interior, so the cockpit view shows
only what is outside the fuselage; the glazing is opaque. See World,
"What is still simplified", for what the propeller leaves out.

## Sound

The aircraft is heard: its engine, its propeller and the wind,
synthesised in the page from the simulation's state, with no recorded
samples. What is heard is worked out by published models of each source
as a sound pressure at the listener, in pascals, so that sources (and,
one day, aircraft) add as pressures do; only at the output is pressure
turned into samples, with a stated full scale and a limiter.

**What is heard** (`sound/src/model.rs`, which cites each):

- **The propeller's tones**, at the blade-passing frequency (blades
  times revolutions a second: the PC-21's five blades at 1,995 rev/min
  make 166 Hz) and its first 16 harmonics. The thickness noise by
  Hanson's far-field formula as Magliozzi, Hanson and Amiet give it
  (NASA RP-1258 vol. 1, 1991, ch. 1, eq. 8, a parabolic section, with
  flight Mach number and the retarded angle, eq. 12). The steady
  loading, thrust and torque, by Farassat's Formulation 1A (NASA/TM-
  2007-214853, eq. 68), exact near the propeller as well as far: point
  forces at four radii of one blade, in an estimated radial
  distribution, worked out over one revolution at the listener and
  taken apart into harmonics (`sound/src/near.rs`). Far off it is
  Hanson's eq. 20, and Gutin's formula at rest and Garrick and Watkins's
  far field in flight (NACA TN 3018, Report 1198, eqs. 31–32, which in
  the disc's plane is eq. 20 term for term): a test holds it to them to
  0.1 dB at rest and in flight. (An earlier evaluation disagreed with
  eq. 20 by up to 10 dB in the disc's plane in flight: its first
  retarded time of the revolution started from a guess so far off that
  four Newton steps could miss it, and one wrong sample spread over
  every harmonic. It now starts from the hub's retarded time, solved
  exactly.) Near it, it is the blades' near field: on the fuselage of
  a Commander 695A 0.36 m outside the tip path in cruise it gives 131,
  129 and 116 dB at the first, second and fifth harmonics in free
  space; on the fuselage, raised by its scattering (below), 136, 134
  and 122, where Wilby and Wilby measured 128–131, 127–130 and 116–120
  with a flush microphone (NASA CR-178389): 2 to 5 dB high.
- **Scattering by the airframe**: a rigid surface raises the pressure
  arriving at it, doubling it for a wave short against the body and
  less for a long one (RP-1258, "Fuselage Scattering"). On a rigid
  circular cylinder lit at right angles it is a series in Hankel
  functions (Morse and Ingard, Theoretical Acoustics, sec. 8.1;
  `sound/src/scatter.rs`, Y_0 and Y_1 by Neumann's series from the
  J's): +4.6, +5.3 and +5.8 dB at the Commander's first, second and
  fifth harmonics on its fuselage (k a 1.1, 2.2, 5.4). The cockpit's
  drone is driven by the pressure on the cowling's skin, so raised.
  The tones rise steeply with tip Mach number and with power, the higher
  harmonics more steeply; they are loudest a little behind the
  propeller's plane and weak along its axis.
- **The propeller in inflow at an angle**: the blades' loading changes
  once a turn as each meets the air crossing the disc, which comes of
  the angle of attack and sideslip against the canted shaft, the
  aircraft's rotation and the wing's upwash at the hub (the flight
  model's own horseshoe vortices), pushed round the cowling as round a
  cylinder (the flight model's fuselage profile). The blades answer
  quasi-steadily, reduced by Liepmann's approximation to the Sears
  function, and the loading harmonics radiate by Hanson's formula for a
  fixed distortion (RP-1258 eq. 26), which a test holds the model to.
  It changes the tones with attitude; behind the disc it adds a few
  decibels in a climb, little, because a five-bladed propeller's
  once-a-turn loading radiates aft through J_4 of a small argument.
- **The propeller's broadband (vortex) noise**: Schlegel, King and
  Mull's formula (JPL TR 32-1462, 1970, eq. 3), as V^6 of the blade
  speed at 0.7 radius and the blades' lift coefficient, peaking at a
  Strouhal number of 0.28 on the blades' projected thickness.
- **The wind outside**: Fink's clean-wing trailing-edge noise (FAA-RD-
  77-29, as NASA/CR-2004-213014 gives it), as M^5 and the wing's
  boundary layer, with its lift-dipole directivity and Doppler-shifted
  peak.
- **The cockpit**, by two paths whose sizes are estimates fitted to
  published levels. The broadband: the turbulent boundary layer's
  pressure on the canopy, 0.006 of the dynamic pressure (Lowson, Wyle,
  1965), correlated over patches the boundary layer's thickness across,
  heard with its own spectrum, flat to a kilohertz as a turboprop's
  cabin's broadband is (Wilby and Wilby, Fig. 14), times
  `wall_transfer`. The drone: the blades' near field on the cowling's
  front just behind the spinner, the skin nearest the tips' path
  (Formulation 1A there, raised by the cowling's scattering), carried
  in by the structure, times `structure_transfer`. The two are fitted (`//sound:
  synth_test`, `the_cockpit_against_published_levels`) to the
  blade-passing tone standing 25 dB over the rest of its third octave,
  as in a turboprop's cabin (Wilby and Wilby, Fig. 14), and to 90.5
  dB(A) in low cruise, the mean the USAF's survey found in single
  turboprops (Gasaway, 1976, DTIC ADA023407, from its abstract; the
  report itself could not be had). The survey's take-off level, 99.7
  dB(A), is the check: the model gives 95.2 in the climb at full power.
  The fitted transfer is 0.0126 (-38 dB) of the pressure on the
  cowling's skin. The drone's harmonics fall about 17 dB each (0, -16,
  -34, -52 dB in low cruise), where a turboprop's cabin's fall 3 to 4
  dB each (Wilby and Wilby, Fig. 14): no cited model at hand gives the
  cockpit its ladder. Further aft the blades' rotating near field is cut
  off (it falls some 50 dB a harmonic on the windscreen); the tip
  vortices passing over the canopy (a vortex row and its image in
  potential flow, Kutta–Joukowski's circulation, momentum theory's
  slipstream) give harmonics falling as exp(-2 pi m h / lambda), 21 to
  26 dB each at the 0.2 to 0.3 m the PC-21's canopy is estimated to lie
  inside the slipstream's edge, and through the mass law some 30 dB more
  than the published levels: exponentially sensitive to an estimated
  height, and the mass law is not the coupling of a convected
  hydrodynamic field. Outside, the cowling's front radiates as a compact
  dipole (an estimate): 77 dB at the blade-passing frequency behind the
  aircraft in a climb, still under the broadband there.
  Outside, the same patch radiates as a compact dipole (an estimate),
  which the chase camera barely hears.
- **The exhaust** (`sound/src/exhaust.rs`). A turbine's: its core
  noise, the combustor's rumble, by the interim method of NASA TM
  X-71627 (Motsinger's equation, its directivity loudest 120 to 180
  degrees from the inlet, its spectrum peaking at 400 Hz), and its jet
  mixing noise by Stone's method (NASA TM-79155, eqs. 5 to 7, with the
  flight's effect on the jet's velocity), the jet's velocity from the
  flight model's jet thrust. The PT6A's cycle (mass flow, pressure
  ratio, temperatures, nozzle area) is not published; its figures in
  `[sound.exhaust]` are estimates. Behind the aircraft, where the chase
  camera is, it adds 4 to 7 dB at high power: it is what that view hears
  besides the propeller's broadband. A piston engine's: tones at its
  firing frequency (half its cylinders times its revolutions a second)
  and harmonics, each blowdown a pulse of exhaust radiating as a simple
  source, through a muffler; the pulse's size and length and the
  muffler's loss are estimates, no published method having been had.
  Checks: the PC-12/47E's certificated take-off level, 77.0 dB(A),
  comes out at 78.2 with its engine's exhaust and whine (74.8 without),
  the PT6A-67P taken as the PC-21's PT6A-68B; the 172S's, 78.2 dB(A)
  (UK CAA noise data sheet UK.TC.A.00061), at 79.8, its exhaust adding
  nothing that A-weighting keeps.
- **The gas generator's whine**: the first compressor rotor's
  blade-passing tone, at its blades times the gas generator's speed.
  The engine model has no gas generator speed: the sound takes it from
  the gas generator's power (`State::core`) by a power law through 100 %
  at the rated power and an idle point (`sound::Compressor::speed`, an
  estimate); 100 % is the PT6A-68's 37,468 rev/min (EASA TCDS IM.E.038).
- **Inside**, the outside's sources (the propeller's tones and vortex
  noise, the whine) are heard through the canopy by the field-incidence
  mass law, TL = 20 log(m f) - 47 dB (Beranek and Vér), a first-order
  low-pass at 10^(47/20) / m: 19 Hz for the PC-21's 12 kg/m^2 of
  acrylic, 19 dB down at 166 Hz and 34 dB at 1 kHz. It passes the
  blade-passing tone poorly, which is why the cockpit's drone is the
  structure's.
- **Where the listener is**: the camera's place relative to the
  propeller's hub, in body axes, sets each source's distance and angle;
  the frequencies heard carry the Doppler factor of the listener's and
  the aircraft's motion through the air (1 for both cameras, which ride
  with the aircraft).

**Parameters.** From the flight model: the propeller's blades, radius
and stations (their chords as flown), its speed (`State::engine_speed`),
thrust and torque (`sim::heard`), the gas generator's power, the
velocity through the air and the air's density, speed of sound and
viscosity, which make every Mach number right at altitude. What the
flight model has no use for is a `[sound]` table in the aircraft's
flight.toml, carried into flight.json: the blades' thickness at root
and tip, the canopy's surface density, area and run from the nose, and
for a turbine its compressor's first-rotor blades, 100 % speed, idle
speed and whine level. Each value says whether it is published or
estimated.

**Structure.** `sound` knows no browser. `voices(aircraft, inputs)`
returns what is heard at an instant: the tones' amplitudes and phases
in pascals, the broadband bands' corners and rms pressures, the
canopy's corner. `Synth::render(voices, out)` makes samples of it,
following every frequency and amplitude over 20 ms so that a change of
state never clicks; it carries only the tones' phases and the filters'
states. `Volume` high-passes the output at 20 Hz, maps 89 Pa
(`FULL_SCALE`, 133 dB re 20 uPa) to a sample of 1 at volume 1, and limits
with a soft knee above 0.7, so that idle and take-off differ by the
tens of decibels they do and nothing clips. `session::sound` makes the
crate's inputs from a flight and a listener.

**The mix.** The page plays `mixed(aircraft, inputs)`: `voices` with
the propeller's vortex noise and the wing's 8 dB down for a listener
outside (`OUTSIDE_HISS`), the user's choice by ear so that the chase
view hears the engine over the hiss. It is not a source's figure; the
model's checks are of `voices`.

**In the page.** The same crate is built a second time as a small wasm
module of its own (`//sound:wasm`, exported functions over numbers in
its memory, no JavaScript glue: `sound/src/web.rs`), which an
AudioWorklet runs on the audio thread (web/sound-worklet.js). The app
sends it the aircraft's 42 numbers when the aircraft changes and an
instant's 21 each frame (`app/src/audio.rs`, through web/sound.js); the
worklet works out the voices when new numbers arrive and renders each
block of 128 samples. A browser lets a page make sound only after a
gesture: the audio graph is made at the first key or click, or a pad's
first press (its `gamepadconnected`), without a prompt of its own.
Chrome counts a pad's press as a gesture only past 0.9 of its travel
with the page focused; the Steam Deck's launcher lets the page make
sound without one (Steam Deck, below). Settings: `sound=off` (nothing asked of audio until J or the menu turns it on),
`volume=` from 0 to 4 (1 as made); J mutes and unmutes; a pause
silences it. Nothing waits for audio: where there is none, or it is
refused (no AudioWorklet, a failure), the page flies as before and
web/sound.js's `state()` says why. Chrome, Firefox (76 on) and Safari
(14.1 on) have AudioWorklet; headless Chrome runs it without a device.

**Cost.** The noise bands share their hashes, two to a hash, sixteen
bits each. Working out the voices takes about 0.5 ms natively (two
evaluations of the near field, at the listener and at the cowling, most
of it); rendering, 7 ms a second of audio (`what_the_voices_cost`). In
Chrome's wasm on the GPU worker the whole takes 41 ms of the audio
thread a second of audio with the voices worked out 60 times a second,
and the slowest block of 128 samples, the voices worked out in it,
0.7 ms of its 2.7 (`//app:sound_test` prints both). The main thread's
part is the propeller's loads, the wing's upwash at the hub and one
message a frame. The module is about 55 kB, the two scripts 5 kB.

**Testing.** `//sound:synth_test` renders the synthesiser for stated
conditions and analyses it with a Fourier transform: the tones at the
blade-passing harmonics and moving with the propeller's speed, at the
model's levels; the loading tones equal to Gutin's formula at rest; the
tones rising with tip speed and power; the whine where the gas
generator's speed puts it; each broadband band at the model's rms and
rising with airspeed by its law; no sample-to-sample jump at a step in
every parameter larger than the steady sound's own; bounded output;
the same samples for the same voices. Against a published level: the
PC-12/47E, a PT6A single with a five-bladed Hartzell, is certificated
to ICAO Annex 16 Chapter 10 at 77.0 dB(A) on take-off (EASA TCDSN
EASA.A.089); flown over the microphone by this model at its take-off
power and an estimated height and thrust, it gives 74.5 dB(A).
`//app:sound_test` starts the page, presses a key, and checks that the
audio graph runs and its worklet receives the engine's state, that J
mutes it, and that the page's own worklet and wasm, rendering offline,
put the blade-passing tone where and as loud as the model says.

**Listening.** `bazelisk run -c opt //sound:listen -- --out <dir>`
flies the PC-21 through a start and idle, a run-up to take-off power, a
climb, a cruise and a descent at idle, 15 s each, and writes what the
cockpit and the chase camera hear as WAV files with their spectrograms
as PNGs (20 Hz to 20 kHz upwards on a log scale, lines at 100 Hz,
1 kHz and 10 kHz; 0 to 110 dB black to white).

**Another aircraft** is a `[sound]` table in its flight.toml: a
propeller-driven one has its tones, broadband and wind from its flight
model already; a turbine adds `[sound.compressor]`. A source the crate
has no model of yet (a piston engine's exhaust, a jet's fan and jet
noise) is a new term in `voices`, with its parameters in the table, not
code for one aircraft.

## What is drawn

What stands in the world, the terrain's tiles, the tiles of bridges,
the landmarks and the night's lights, is chosen by one rule and one
walk (`scene/`): a tree of nodes, each with a bounding volume (a sphere,
and an oriented box where it holds the thing closer), a geometric error
in metres, a thickness for thin things, and children that replace it
(the terrain, quarter by quarter; the bridges, all at once) or add to it
(the landmarks, filed in cells of a loose quadtree in their index; the
lights, likewise). A node is fine enough where its error comes to no
more than a pixel at its nearest point, and gone where its thickness
comes to less than a sixteenth of one; a landmark also where its sphere
comes to less than a pixel across (`landmark::index::SPECK`), as a
thickness no more than a sixteenth of the sphere's (`culled_thickness`),
so that a tower 250 km off is not drawn as a speck under a pixel; and
a chunk of an airport's pavement likewise (`Landmarks::pavement`). A
landmark's lights are chosen apart and stay. The walk returns what to draw at
which level, what to keep, and what it wanted and did not have, coarsest
first: the fetch queue.

The camera walks it with its pyramid and its horizon; each cascade of
the shadow maps with its cube swept towards the sun (Rendering), sizes
always from the camera's eye, so that a caster comes into sight at the
level its shadow was drawn at. Into each cascade a landmark casts at
the coarser of that level and the one the cascade's texel asks for, as
a pixel does (`Selection::cascaded`, app/src/landmarks.rs): the finest
cascades, whose texels are smaller than the pixels at what they hold,
take the level in sight, and the two farthest, texels of 5 and 23 m,
a coarse one, fetched as any level is. Not a landmark drawn in sight
that can be shaded from that cascade itself, being not wholly inside
the finer one short of where the two blend: its coarse copy would stand
where its surface is not and shade it (it did, Dumbarton's deck seen
from above, specked). In the gallery the two farthest cascades' casters
came to 2.99 M triangles from 4.09 M, no picture changed. The horizon is that of a ball as small as
the WGS 84 ellipsoid is under the line of sight, less the depth of the
lowest ground there is, the Dead Sea's shore: never in front of what
can be seen, at any latitude, from the ground to orbit. The ground is
drawn without refraction, so the horizon is the geometric one.

Positions are ECEF in f64, so a volume is the same anywhere, across the
antimeridian and about the poles. Ten thousand landmarks cost the walk
what is in view, not what there is (`scene/src/tests.rs`).

    bazelisk test //gallery:loading_test --test_output=all   # what a few scenes fetch, and when each is complete

Not done yet, and designed for: culling what the terrain hides, which
would be one more reason a node's volume is out of view, tested against
a depth pyramid of the frame before; and culling on the GPU, the same
nodes flattened and walked in a compute pass that writes the draws.

## Terrain in the simulator

The simulator flies over the terrain tiles described below. It fetches
them as they are needed, starting from the two tiles that cover the world.

- **Ground.** The flight model's ground is the finest tile loaded under
  each wheel, and the wheels stand on its slope. Between samples it is
  the two triangles a cell the page draws the tile with at full detail
  (`terrain::Tile::height`), not a bilinear surface: on Palo Alto's
  pavement the two differ by up to 6 cm, within 900 m of it by up to
  42 cm, and what is laid on the ground is laid on the triangles. Close to the ground the
  flight waits until the finest terrain under the aircraft has arrived.
- **Drawing.** Each tile is a mesh placed on the ellipsoid. Every frame
  the quadtree is walked from the top and a tile is replaced by its
  children wherever its samples would be more than a few pixels apart, so
  detail follows the camera. Depth holds from 0.2 m in front of the
  camera to the horizon; Rendering, above, says how.
- **Triangles.** A tile is drawn a quarter at a time, each quarter with
  as few triangles as hold its shape to within a pixel: flat ground and
  open water take very few, a ridge keeps them all. And
  no more than keep its vertices a few pixels apart as the ground is
  seen: ground seen edge-on is as wide as ground faced but a sliver
  high, so a quarter's vertices count as far apart as the root of their
  square's area on screen, the root of the sine of how steeply the
  ground is seen, from the eye's height over it at its nearest, and no
  more than eight times as coarse (`obliquity` in
  app/src/terrain_view.rs). The tile itself is chosen as if faced, and
  the ground is shaded at every one of its samples whatever stride it is
  drawn at: each tile has a texture of its samples' normals and water,
  a texel to a sample, with mipmaps whose normals are the mean of those
  under them (`surface_levels` in render/src/gpu.rs), 350 KB a tile. The
  hills keep their gullies, and a shoreline its line, on triangles eight
  times as coarse. At 3024 x 1724 on the user's Mac the terrain went
  from 5.5 M triangles to 1.6 to 2.1 M, and a frame at the user's
  places from 597 to 420 ms (user-4) and 796 to 419 ms (bay-area-high),
  133 to 117 ms on the runway, for some 30 MiB. A shore is thinned as
  any ground is: its water is drawn from the same texture, so it no
  longer keeps every triangle to colour its water by vertex. That took
  the terrain at 3024 x 1724 from 0.67 to 0.48 M triangles in the
  climb and from 1.42 to 0.96 M from high. The water's shore shader,
  which a triangle with water and land within its width is drawn with
  (`split_triangles` in render/src/terrain.rs), then draws more of the
  picture, as its triangles are larger: 0.16 to 0.26 of it in the climb,
  0.07 to 0.14 from high; and the frame is still the faster, 204.8 to
  191.4 ms in the climb (user-4), 236.0 to 191.4 from high
  (bay-area-high), 92.7 to 90.6 on the runway, the open water's views
  as they were. What drawing the terrain still costs,
  shaded flat against not drawn at all, is 10 ms on the runway, 34 in
  the climb and 81 from high; its shading, the rest of it, 28, 214 and
  171.
  Where a quarter meets another drawn with fewer, or a tile meets one at
  another level, their edges do not quite meet; a skirt hangs under
  every edge of every quarter to close the gap, or the eye would see
  through it to whatever is under the ground.
- **Loading.** Built for a slow link, where the cost is round trips, not
  bytes. Everything the first frame needs is asked for at once. From
  nothing, the terrain takes three round trips: the root of the terrain
  index; then every page of the index on the way down to the start,
  together; then every tile there. Tiles are asked for ahead of the ones
  above them arriving, from where they are rather than what is in them,
  and pages of the index ahead of the pages above them, so the ground
  under the camera does not take a round trip per quadtree level. Up to
  24 terrain requests are asked for at once, but every file of the
  site, of every kind, goes on the wire through one gate
  (`app/src/gate.rs`): the site is plain HTTP/1.1, on which a browser
  opens six connections to a host and queues the rest in an order the
  page cannot change, and browsers speak HTTP/2 only over TLS, which a
  server on a LAN has no certificate for. The gate holds five on the
  wire (the sixth is telemetry's):
  the files the page starts with first, then terrain, up to four, and
  the fifth for the other kinds in turn, so that none starves; a kind
  alone takes them all. Before it, a climb over a city on a LAN held
  two dozen terrain tiles behind buildings, bridges, landmarks and
  lights, which asked for theirs without limit, for a minute and a half.
  `//app:fetching_test` opens the page over San Francisco from a server
  answering each file 40 ms late (`--latency-ms`): a terrain tile takes
  342 ms on the mean from being asked for to coming, where the other
  kinds' files take 2.4 s; without the gate 422 ms, as long as the rest
  (438). Every tile and every page is
  asked for under a digest, taken from the index, and the server marks
  such answers immutable. So after the first visit a reload asks for the
  root of the index and nothing else, and after a rebuild for the root
  and what changed below it.
- **Colour.** Land is coloured by its surface reflectance month by
  month, from NASA's Blue Marble (The land's colour, below), mottled
  at three scales on top. Water is drawn as Rendering, above, says,
  where tiles mark it. Roads and railways are drawn on the land
  (Roads, below).
  An airport's pavement and the paint on it are laid over them by the
  same shader, from the same tiles (Landmarks, "Airports", below):
  flights start on runway 31 of Palo Alto's airport (KPAO), which is
  drawn that way.

Known rough edges: lighting shows faint seams at tile edges, because a
tile's edge normals are worked out without its neighbours; detail pops in
as finer tiles arrive; and lakes that the tiles do not mark as water are
drawn as land, which outside the regional sets is most of them (Terrain
tiles, "Water").

The water's edge is drawn where a sample's share of water passes a
half, between samples: the tiles hold shares, not yes or no, so the
edge follows the map's outline or the ground's contour to a fraction
of the 10 m between samples. On mud that falls a metre in a kilometre
the contour of sea level is as ragged as the survey's noise makes it.

## The land's colour

    bazelisk build //assets/land            # every tile, and the index
    bazelisk test //assets/land:land_test   # the colours against the real world

The land is drawn with its real reflectance, coarsely: the colour of
the ground over half a kilometre, green hills in March and gold ones in
August, the redwoods dark the year round, the cities grey, the Central
Valley's fields. The mottling, roads, pavement and buildings lie on it
as before.

**Sandy beaches.** The regional colour build also reads `natural=beach`
from the pinned OpenStreetMap snapshot. Explicit
non-sand surfaces (including rock and shingle) are excluded. Closed ways
and complete multipolygons, including holes, supply the outlines;
incomplete outlines are reported and omitted. Untagged beach surfaces
are assumed sandy; `natural=sand` alone is excluded because it also
denotes inland sand pits and golf bunkers. Beach coverage is filtered
at each shared colour-grid point, blending a dry-sand material reflectance
(linear sRGB 0.46, 0.39, 0.27) over the monthly background. This palette
is an approximation, not a measurement of each beach. Tiles near sand
continue to level 13 (roughly 60–76 m between colour points), while other
regional colour tiles end at level 10. Finer tiles resample that coarse
background rather than revealing extra satellite detail outside sand.
Geometry, sea level, water coverage
and satellite registration are unchanged. Small beaches remain limited by
the colour grid and by the completeness and surface tagging of the map.

**The source** is NASA's Blue Marble Next Generation (Stöckli et al.,
2005; pinned in `third_party/nasa_bmng`): twelve monthly composites of
2004, cloud-free, of MODIS's land surface reflectance (MOD09A1, which is
corrected for the atmosphere's gases, molecules and aerosol, "the
reflectance that would be measured coming off the land surface if there
were no atmosphere"), in WGS 84 latitude and longitude, the unshaded
"world" variant: no relief shading added. The Bay Area's from its 500 m
tile A1 (180 to 90 W, 0 to 90 N; 45 MB a month as JPEG), the rest of the
world from its 8 km images (1.6 MB a month). The GeoTIFFs would be 3.8 GB;
the JPEGs' quality (75) is averaged away in the coarse points.

**From its bytes to a reflectance.** The images are MODIS's bands 1, 4
and 3 as red, green and blue, "contrast enhanced" by a cubic spline
through four knots the paper gives: reflectance 0, 25%, 75% and 100% to
0, 179, 240 and 255. Which cubic it does not say; the deep ocean, which
the paper says was set to 0.2%, 0.55% and 2%, is (2, 5, 20) in every
month's image, and only the one cubic through all four knots (a
"not-a-knot" spline) gives that, truncated: a natural spline gives
(1, 4, 16), a monotone one (1, 5, 18). `land/src/bmng.rs` inverts it,
each byte to the middle of the reflectances that truncate to it.

**From MODIS's bands to the renderer's colours.** The renderer lights
reflectances in linear sRGB, relative to D65. MODIS's bands are narrow
(469, 555 and 645 nm at their centres, 20 to 50 nm wide), not sRGB's
primaries: the build makes a spectrum of them, straight between the
bands' centres and level beyond, integrates it under D65 against the
CIE 1931 colour-matching functions (both pinned in
`third_party/sky_data`), and takes IEC 61966-2-1's matrix to linear
sRGB: a 3 by 3 matrix, rows scaled so that grey stays grey
(`land/src/colour.rs`). Red comes out 0.82 band 1, 0.35 band 4 and
-0.16 band 3: sRGB's red reaches down to 580 nm, between the green and
red bands.

**Lighting it once.** The composites are of the ground as Terra saw it
at 10:30 in the morning: a slope facing the sun is brighter in them
than level ground of the same cover, and the renderer lights slopes
itself. The build takes that out with Teillet's C-correction, its c
fitted month by month to the window's land against the cosine of the
sun's angle to the ground at Terra's pass, the ground's slope over each
pixel from the terrain's tiles. In the Bay Area's winter months, the
sun low, the fit finds the shading strong: c of 0.2 to 0.4, by which,
with c 0.3 and the sun 30 degrees up, a slope of 20 degrees facing it
is 2.3 times as bright in the source as one facing away. From April to
September it finds none to take out, and leaves those months as they
are (`Shading` in `land/src/main.rs`).

**Where it lies.** NASA's GeoTIFF of the 500 m tile puts its corner at
180 W, 90 N in WGS 84, pixel is area, which the build takes; but the
picture in it is not quite there: Southeast Farallon Island (37.698 N,
123.002 W), a speck of land in the dark sea, is brightest 1.8 pixels
(800 m) west of where it is, and the Bay Area's shores are as far off
(the paper's caveats name the two reprojections it went through). So
the build registers the source to the terrain: it finds the move by
whole pixels, up to three each way, at which its land is brightest
against its water near the terrain's shores in July, and moves it so
(`alignment` in `land/src/main.rs`): two pixels east in the Bay Area,
none for the 8 km images. Elsewhere the same step finds that region's.

**What is stored.** A tile of the land holds, for each month, its
reflectance at 33 by 33 points spread over it, the outer ones on its
edges, which its neighbours share, so that the colour is the same either
side of an edge (`land/src/lib.rs` has the format). A point is the mean
of the source's pixels within half its spacing that the terrain says
are land (three quarters of a pixel or more): the Blue Marble's shore
pixels are part water, darker and bluer, and water is the water
shader's. Tiles are cut along the terrain's quadtree, as the roads are,
and indexed the same way, in two sets: the world from level 0 to 6
(2.8 degrees a tile at the finest, its points about 9.8 km apart at the
equator) and the four tiles of level 7 about the Bay Area to level 10
(points 490 m apart north to south, about the Blue Marble's 15
arc-seconds); a tile with no land has none. 253 tiles and 6.3 MB for the
Bay Area, 5,341 and 90 MB for the world.

**On the page.** A terrain tile is drawn with the tile of the land at
its address, or, below level 10 and until that one has come, the
finest above it that has (`app/src/land.rs`). Each is blended for the
page's date between the two months whose middles it falls between, in
linear light (`land::months_at`, a pure function of the date), put on
the GPU, and blended again when the date moves by half a day. The GPU
holds up to 244 at once in cells of 33 by 33 texels in five layers
after the waves' in their tiles' array: the terrain's pipelines are at
WebGPU's default limit of sixteen textures a stage, and that one is
bound already. They are held as 2√r - 1 in its signed bytes, which
step by 2.5% of the value at a reflectance of 0.1 and 5.6% at 0.02. The
land's fragment reads its colour with one filtered read and squares it:
`land` in `render/shaders/terrain.wgsl`, where the height and slope's
colours were.

**Tested** against the real world (`//assets/land:land_test`): Mount
Diablo's, the Altamont's and Clayton's grass redder in August than in
March and bright; Big Basin's redwoods dark and green every month, a third as
bright as August's grass at most; the Sunset and downtown San Jose grey;
far from the Bay Area, from the world's tiles, the Sahara's and
Arabia's sand seas bright and sandy, the Amazon dark and green, Greenland's ice white in July; and the
source, as the build moved it, putting Southeast Farallon Island within
two thirds of a pixel of where it is in every season. `//land:land_test`
holds the spline to the deep ocean's bytes.

## Terrain tiles

    bazelisk build //assets/terrain:terrain            # every tile, and the index
    bazelisk build //assets/terrain:bay_area_preview   # shaded relief maps, PNG
    bazelisk build //assets/terrain:world_preview

Tiles are a quadtree over latitude and longitude: level 0 is two tiles of
180 degrees, and each level halves the size. A tile is a 257 x 257 grid
whose edge samples are shared with its neighbours. Each sample has a
height and a water fraction, from none to all; where there is water the
height is that of its surface. The file format is described in
`terrain/src/codec.rs`.

**Heights** are held in 1024ths of a metre (`terrain::UNIT`), each tile
to a step of its own, a power of two of them (`Tile::step`): the
coarsest within a grade of the tile's sample spacing, its shorter way,
an eighth of a metre at most, and fine enough that its range spans
fewer than 65,536 steps (`SPAN`; a mountain's tile 2 km from lowest to
highest takes 62.5 mm). The grade is chosen by need: a tile as cut
takes 0.8 % (`GRADE`; 31 mm on the finest level at 37 degrees), a tile
a carve reaches 0.1 % (`FINE_GRADE`; 3.9 mm), so that a runway's
surveyed profile is held to millimetres and the rest holds no more of
3DEP's decimetres of noise than it must. Inside a tile each height is
a whole number of steps above its lowest; on its edges, which its
neighbours share, a whole number of units, so that every tile with a
sample decodes it alike whatever its own step, a carved tile beside an
uncarved one included. A tile and its parent share no sample: the
parent's are its children's smoothed. The page, the wheels
(`terrain::Surface`), the paver and the buildings' ground all read
tiles through one decoder, `terrain::decode`. Before (format 2) every
height was a whole number of eighths of a metre: on Palo Alto's
runway, falling 0.7%, samples 7.6 m apart differ by 5 cm, and the
ground was a staircase of steps of 0 and 1.3%. The grades measured
(`bazelisk test //assets/terrain:grade_table`, manual), for the tiles
as cut, with the largest slope a step can add between neighbouring
samples:

| Grade | Bay Area | bits a sample | world | largest slope |
|---|---|---|---|---|
| 0.1 % | 551.1 MB | 5.43 | 981.3 MB | 0.42 % |
| 0.2 % | 495.0 MB | 4.88 | 963.9 MB | 0.42 % |
| 0.4 % | 418.3 MB | 4.12 | 955.6 MB | 0.42 % |
| 0.8 % | 352.0 MB | 3.47 | 952.0 MB | 0.42 % |

The largest slope is the same at each because at the finer grades it is
the span's: Mount Hamilton's tile of the finest level, 230 to 1291 m,
spans more than 65,536 steps of 15.6 mm and takes 31 mm, 0.42 % over
samples 7.45 m apart, whatever the grade. At 0.8 % the grade's step is
the same 31 mm on every flat tile of the finest level, the coarsest
power of two under 0.8 % of 7.45 m; so 0.8 % costs no slope the
mountains did not already have. (The table was made from tiles cut at
0.1 %; the tool re-quantises the set as cut, so it can only measure
grades as coarse as `GRADE` or coarser.) Format 2 was 250.5 MB and
913.9 MB.
The format is a crate of its own, `//terrain:format`, which the tiler
and the other tools that cut along the quadtree link; `//terrain` adds
what the ground is between samples (`terrain::Surface`) and the tiles a
page has loaded. A change to how the ground is read cuts no tile again.

Tiles are published in sets. A set is the tiles under a list of root tiles
down to a leaf level, and sets may not overlap, so coverage of any shape
and depth is a list of sets: a coarse one for the whole world, regions
below it, finer patches below those. The build fails if two sets claim
the same tile. A new set's roots belong one level below the leaves of the
set above it, so that every tile has a parent.

`//assets/terrain:terrain` builds the index of all sets, which says which
tiles exist, where their files are and what version each is. It is a
tree, so that no part of it grows with the world:

- The root, `terrain.json`, lists the sets and, for each root tile, the
  digest of the index page there. It is the one file a browser checks
  again on every visit.
- A page lists the tiles of a few quadtree levels under one tile: which
  exist, and a digest of each one's file. Unless it is at the bottom, it
  also lists the pages below it, with a digest of each. A page holds at
  most 1365 digests of 8 bytes, 11 kB.
- A digest therefore stands for everything below it. Tiles and pages are
  fetched as `<path>?v=<digest>` and never change at that address. A
  rebuild that changes one tile gives a new address to that tile, to the
  page that lists it and to the pages above that, and changes the root;
  every other file keeps its address, and a browser that has it does not
  ask again.

One address is less lasting: a page wanted before the page above it has
arrived is asked for under the digest of a page further up, to save a
round trip, and that digest changes with anything else below that page.
`terrain/src/index.rs` has the reasoning.

Today's sets are whole subtrees, but the pages say tile by tile what
exists, so a set may have holes: a tile exists only if its parent does.
Until the page that lists a tile has arrived, the simulator does not know
whether the tile exists, and says so rather than guess
(`terrain::Presence`). The formats, and what they take from 3D Tiles,
PMTiles and quantized-mesh, are described in `terrain/src/index.rs` and
`terrain/src/page.rs`.

What that comes to, with pages rooted at the levels given:

| | Tiles | Pages | Index |
|---|---|---|---|
| root, `terrain.json` | | | 1.5 kB |
| `world`, pages at levels 0 and 3 | 43,690 | 2 of 0.7 kB, 128 of 2.8 kB | 358 kB |
| `bay_area`, pages at level 8 | 12,285 | 9 of 11.1 kB | 100 kB |
| the world to level 13, pages at 0, 3 and 8 | 179 million | 2 of 0.7 kB, 128 of 11.1 kB, 131,072 of 11.1 kB | 1.5 GB |

The last row is not built; it is there to show how the index grows. Its
root would be no larger than the world's is now, since the root lists
root tiles and not directories, and a start anywhere would fetch three
pages, 23 kB. Five more levels of tiles add one level of pages. Where a
set has holes, an area with no tiles has no pages either.

There are two sets:

- `world`: the whole earth from level 0 to level 7, about 600 m between
  samples, 43,690 files and 850 MB. From the ETOPO 2022 relief model
  (1.6 GB, pinned in `third_party/noaa_etopo`), which is already in WGS 84
  and EGM2008. It gives the sea floor under the oceans, so the build
  first finds the open ocean, as every cell at or below sea level that
  connects to the open sea, and puts it at sea level. Basins below sea
  level that are cut off from the sea, such as Death Valley, stay dry.
  Lakes are dealt with below.
- `bay_area`: nine root tiles at level 8, one level below the world's
  leaves, cut down to level 13 (about 10 m between samples): 12,285 files
  and 230 MB. From USGS 3DEP elevation data (2.3 GB, pinned in
  `third_party/usgs_3dep`), converted to WGS 84 as described above with
  the geoid models pinned in `third_party/geoids`. 3DEP does not say
  what is water; OpenStreetMap's coastline and waters do (Water, below).
  Where 3DEP has no data, east of 121 west and out to sea, heights come
  from ETOPO.

A set is built in blocks, one action each, and the files of a block live
in one directory under `bazel-bin/assets/terrain`:
`<set>_<block level>_<x>_<y>/<level>/<x>/<y>.ter`. The world's blocks are
at level 3, and its three levels above that are in
`world_top_0_<x>_<y>`. The action that fills a directory also writes the
index pages for it, beside the tiles as `<level>/<x>/<y>.page`, so a
directory that is not rebuilt is not hashed again; the root of the index
is made from the top pages alone.

ETOPO also gives the bed, not the surface, of a few lakes, and nothing in
it says which. The build settles that with Natural Earth's lake outlines
(pinned in `third_party/natural_earth`): inside an outline the model
should be level at its lowest. A lake that is not must have its surface
height in `assets/terrain/lake_surfaces.toml`, with a source, and its
basin is filled to that height; otherwise the build fails and names the
lake. The table holds the Great Lakes, Lake Baikal, the Caspian Sea,
Baker Lake and two sea-level lagoons.

In the `world` set water is marked where ETOPO and that table say there
is water: the open ocean and the table's lakes. A lake that ETOPO has
at its surface is at the right height but not marked as water, because
nothing in ETOPO says it is one.

What the lake check cannot catch: a lake with no outline, which means small ones
and, as it turned out, the Caspian, which is in the table by hand; and a
lake whose bed is itself flat, which looks like a surface and is wrong by
the lake's depth. Two valley reservoirs are listed as left alone without
having been checked.

### Carves

    bazelisk test //assets/terrain:carve_test   # the carved tiles against the tiles as cut

Ground a landmark's survey knows better than the elevation data is cut
into the tiles after they are built (`tiler carve`, tiler/src/carve.rs;
the file, `<name>.carve.json`, terrain/src/carve.rs): an airport's
runways, taxiways and aprons on the lidar's ground, a stadium's field on
its plane. The tiles as cut from the sources are the set
`bay_area_ground`, which every survey that reads the terrain reads; each
block of it is copied, with the carves that reach it cut in, as
`bay_area`'s, which the page draws and everything laid on the ground is
laid on. A carve is listed by the block it reaches, so a change to an
airport carves its block again and nothing before: after touching San
Francisco's survey the build ran its `MeasureAirport`, one
`TerrainCarve` and the `TerrainIndex`, and no `TerrainBlock`, shore or
water step.

- *What is cut.* A sample of the finest level inside a carve's outlines
  takes its height; within its shoulder a smoothstep of the distance
  blends it back. A sample of water is left. An airport's area is its
  pavement's outlines without their holes; a node on the pavement or
  the shoulder is the mean of the lidar's ground in the cells its sample
  stands for, and the grass inside the outlines is drawn smoothly from
  the pavement about it, by Laplace's equation: its ditches are narrower
  than a sample. A field is level at its turf's median height.
- *Its cost.* A block no carve reaches is a link to the block as cut,
  made by Bazel with nothing run; a block one reaches is its tiles
  hard-linked to the block as cut and those the carve changes written
  anew, with its pages: about a second.
- *The levels above* are made again as the tiler makes them, each
  sample the 1, 2, 1 blend of the finer ones about it, only where the
  finer ones changed; everything else is left to the byte. 34 of the
  12,285 tiles differ: 19 about San Francisco, 15 about Palo Alto, San
  Carlos and the Coliseum.
- *Finer ground.* A carve says the level of terrain its ground needs
  (`level`). An airport's is the coarsest from the leaves with five
  samples across its narrowest runway, enough to hold a crown
  (`airport::carve_level`): Palo Alto's and San Carlos's runways, 21
  and 23 m wide, ask for level 14, samples 3.8 by 4.8 m apart; San
  Francisco's, 61 m, for the leaves. On the leaves, Palo Alto's runway,
  on an embankment half a metre above the ground beside it, was under
  three samples across: the triangles under its centreline were of the
  ridge and of its flank in turn, and an aircraft left at the start with
  its brakes off stood in such a hollow (`kpao_model_test`). A carve
  finer than the leaves has a set of its own under its block,
  `bay_area_fine_<x>_<y>` (`tiler fine`, tiler/src/fine_main.rs): a root
  of level 14 for each tile its outlines and shoulder reach, sampled on
  the leaves' triangles and carved, to the fine step. Its roots are
  known only when it is built, so the index reads them from its
  directory (`roots_from`, tiler/src/index.rs). The leaves under it are
  carved with the grid coarsened to them, each node the 1, 2, 1 blend
  of the finer ones (`CarveArea::coarsened`). Where it ends no carve
  reaches, and its samples are on the triangles of the leaves beside it
  (`the_finer_ground_meets_the_leaves_at_its_edges`). An airport's
  pavement is laid on the lattice of the finest ground at it. It costs
  six tiles, 107 kB, cut in under a second; Palo Alto's finest level of
  pavement grows from 0.88 to 1.44 MB, San Carlos's from 1.35 to 1.98 MB.
- *Against the lidar.* The wheels on each runway's centreline are within
  0.10 m of the lidar's profile of it, and over every 10 m within 0.07 m
  of its rise (`the_runways_profiles_have_no_steps`): Palo Alto's 0.038
  and 0.048 m, from 0.130 and 0.075 m on the leaves; San Carlos's 0.050
  and 0.044 m; San Francisco's, on the leaves, 0.091 and 0.065 m at
  worst (28R). What is left is the crown between samples.
- *Airports drawn from their records alone* are not carved. With no
  survey a carve could only lay each runway on the straight line
  between its ends' recorded heights. Their ends are within 0.2 m of the
  terrain but at a few (KSUU a metre, KMOD up to 1.9 m, KOAK's 12 and
  KHES's 31 0.9 and 0.8 m), and the terrain along their runways is 0.3 to 3.1 m from
  that line: the humps and sags 3DEP's lidar has of them, which such a
  carve would take away (`//assets/airports:record_ends_test`, manual).

Not carved yet: the other stadiums' fields, which are drawn above their
surveyed height to clear the terrain until their surveys write carves.

The finer ground is drawn only where it shows: a leaf is replaced by
the finer tiles under it as far out as the most they stray from its
own triangles shows a pixel, a finer tile that shows none there is left
out and the leaf drawn, and a quarter of one that shows none is drawn
on the leaf's lattice (`Quadtree::node`, app/src/terrain_view.rs).
Drawn wherever the leaf's samples were 4 pixels apart, Palo Alto's
final at night drew 236,544 triangles of it, most of them the leaf's
own again: 2,229,161 in all, against 2,049,902 before the finer ground;
now 2,034,921.

### Water

    bazelisk build //assets/terrain:bay_area_shore   # the coastline and the waters, with their levels
    bazelisk test //assets/terrain:shore_test        # the tiles' water against the real world

**Elevation data does not say what is water.** 3DEP is the bare earth,
and over water it is whatever the survey behind each part left there.
Its older parts have the sea missing, or at a height of exactly zero.
Its newer parts, from lidar, have every water flattened at the level
the survey met it, which for tidal water is the tide of that hour and
steps between flight lines, and tidal mud as bare ground, because at
low tide that is what a laser sees. The tiles once took the exact zero
as the mark of water and nothing else. Around the Dumbarton Bridge that
left 500 m of channel as water and the rest of the south bay as land a
metre below sea level; over the whole set, 1,264 km² of water was land:
every tidal flat of the bay, all of Suisun Bay, Tomales Bay, the
sloughs, a fringe of sea bed along the whole Pacific coast, and every
lake and reservoir. A height cannot settle it either: Alviso and the
islands of the Delta are below sea level and dry, behind levees.

**So a map says it.** `//tiler:shore` (`tiler/src/shore.rs`) cuts out of
OpenStreetMap, the snapshot the landmarks use:

- the **coastline**, `natural=coastline`, which by OpenStreetMap's
  convention is the mean high water spring line, drawn with the sea on
  its right. What is on the sea's side is the sea's: water, or ground
  the tide covers;
- the **waters inland**: closed ways and multipolygons tagged
  `natural=water`, `landuse=reservoir`, `landuse=salt_pond`,
  `waterway=riverbank` or `waterway=dock`, but not those tagged
  intermittent, seasonal, covered, underground or in a tunnel. In the
  `bay_area` set: 1,969 pieces of coastline and 11,679 waters.

**And the heights say where it stands** (`tiler/src/hydro.rs`). The
simulation has one sea level, the EGM2008 geoid, and no tide, so the
sea is drawn as it would stand, still, at mean sea level:

| | Water where | Its surface |
|---|---|---|
| The sea | on the sea's side of the coastline, and the surveyed ground not above sea level | sea level |
| Flattened tidal water | on the sea's side, and exactly level with all its neighbours, at any height: a survey that met the tide high | sea level |
| No survey, only the relief model | on the sea's side of the coastline | sea level |
| A still water inland: lake, pond, reservoir, salt pond | inside its outline, and the ground no more than 0.2 m (the lidar's vertical accuracy) above its level | its level: the median surveyed height inside the outline, which for a flattened water is the flattened height exactly |
| A water tagged `tidal=yes` | inside its outline, and the ground no more than 0.2 m above sea level | sea level |
| A running water: river, stream, canal | inside its outline | the survey's heights, which fall along it |

Ground on the sea's side that is above mean sea level, the upper part
of a tidal flat or a marsh outside the levees, stays ground at its
surveyed height. Ground below sea level on the land's side stays dry.
Each sample gets the share of its cell that is water: outlines by the
area they cover, the contour of sea level from the heights interpolated
between samples.

**Tests** (`assets/terrain/shore_test.rs`): fourteen places that are
sea, from the flats under the Dumbarton Bridge to Elkhorn Slough;
fourteen that are land, among them Alviso and a Delta island below sea
level; reservoirs within metres of their published spillways; and the
terrain as a whole: dry ground below sea level must not lie open to
the sea on a front three samples wide. That was 577 km² and is 78, three
islands of the Delta whose levees the map's river outlines lie over.
The test writes a map of it beside its log. `dumbarton_test` holds the
terrain to water at sea level under the whole bridge and to dry ground
at both abutments.

**Elsewhere in the world.** The method needs a coastline and outlines,
which OpenStreetMap has everywhere, and a survey fine enough to place
the waterline. What a new region has to bring:

- An OpenStreetMap extract that holds a coastline across every latitude
  of the set; the build fails, naming the latitude, where none crosses,
  and where the coastline is not one line with the sea on one side. A
  set with no coast at all needs an extract with no coastline in it,
  and is all land. A region cut out of the middle of an ocean coast
  is not handled by extracts: the processed coastline of the whole
  planet (osmdata.openstreetmap.de, "water polygons", about a gigabyte,
  ODbL)
  would be.
- Elsewhere the coastline's datum is the same in name only. Mappers
  trace it from imagery at whatever tide the picture was taken; where
  the tide's range is large and no lidar has the ground between, the
  drawn edge is the mapped line and may be a tide's reach from mean
  sea level.
- Without a survey (ETOPO alone) only the sea is taken from the map:
  inland outlines need heights to find a level in, and are left out.

**The licence.** The shore file is a database derived from
OpenStreetMap, under the ODbL, and is not served. Whether a tile's
water shares are a derived database or a produced work is not settled
by the licence's text; the OpenStreetMap Foundation's guidelines count
a rendering as a produced work, and a raster of shares drawn from
outlines and a third party's heights is closer to that than to a copy
of the map. Either way what is asked is met today or cheap to meet: the
credit stands on the page at all times (Landmarks, "OpenStreetMap's
licence"), and the method that makes the tiles from the map is this
build. Anyone who needs terrain free of the ODbL in the United States
could take NOAA's Continually Updated Shoreline Product, which is the
mean high water line in the public domain, in place of the coastline;
it has no lakes and stops at the border.

## Landmarks

Architectural finishes are rows in `FINISHES` in `render/shaders/materials.wgsl`,
indexed by the mesh material. Each row selects a base colour, roughness,
surface pattern, window shape and lighting. The vertex shader reads the row
and supplies its parameters to the whole face. Seat rows and sheet joints
share a filtered repeating stripe. Brick and concrete panel joints share
staggered courses. Window openings use the same coverage for the reflected
glass and the visible interior light. A new colour or panel pitch using
these forms takes one of the reserved finish records. In an LMK1 or LMK2
vertex the material byte is unchanged. IDs 0–18 name the original surfaces,
19–95 select rows of the finish table, and the remaining values are invalid
in these files. An unassigned row draws neutral matte grey. Existing named
IDs keep their numbers. A generator names its new row locally, so assigning
a finish does not rebuild the shared geometry crate.

The cemetery generator (`landmark/cemetery/`,
`//assets/landmarks:colma_cemeteries` and `:mountain_view_cemetery`) lays
mapped cemetery grounds on the finest built terrain. Its source is the
same checksum-pinned northern California OpenStreetMap snapshot as roads
and buildings; the generated coverage reports retain its date, names,
IDs and ODbL attribution. Disconnected multipolygon campuses stay separate
and inner rings and mapped ponds remain holes. At Mountain View, the
[Crocker, Merritt and Delger mausoleums](assets/landmarks/mountain_view_tombs.md)
have terrain-grounded meshes and own their mapped building footprints.

The Colma extract represents Cypress Lawn Memorial Park, Italian Cemetery,
Woodlawn Memorial Park, Holy Cross Catholic Cemetery, Chinese Cemetery,
Salem Memorial Park, Golden Hill Memorial Park and Funeral Home, Serbian
Cemetery, Pet's Rest, Greek Orthodox Memorial Park, Japanese Cemetery,
Eternal Home Cemetery, Home of Peace Cemetery, Hills of Eternity Memorial
Park, Greenlawn Memorial Park, Tung Sen Cemetery, Hoy Sun Ning Yung
Cemetery, Hoy Sun Memorial Cemetery and Russian Sectarian Cemetery.
The Oakland extract represents Mountain View Cemetery, Saint Mary
Cemetery and Home of Eternity. Golden Gate National Cemetery is outside
this extract. These are source-map names, not a complete regional register.

Mapped avenues divide the lawn; mapped woods and individual trees supply
simple crowns. Pale strips suggest plot rows, oriented by the nearest
mapped avenue and excluded from roads, building footprints and mapped
woods. These are an illustrative flight-distance pattern, not surveyed
individual graves or named plot sections. Lawn triangles adapt to terrain
curvature, splitting edges over 64 m and refining bent ground down to 8 m
with a 0.5 m sampled error threshold. They use a small clearance to avoid
coincident surfaces; the underlying terrain and its slopes are unchanged. Three
levels share the ground and avenues; the farthest omits plot strips.
The existing planted-surface, foliage, asphalt and masonry materials keep
the scenery to opaque meshes with no new textures or runtime code.

The [Holy Cross section map](https://holycrosscemeteries.com/wp-content/uploads/2019/12/HCC-Colma-Map.pdf)
and [Oakland's Mountain View environmental review](https://oaklandca.s3.us-west-1.amazonaws.com/government/o/PBN/OurServices/Application/oak059237.pdf)
provide independent layout context; the latter describes the hillside
site at Piedmont Avenue and the historic Olmsted portion. Geometry comes
from OSM, rather than copying either publication's artwork. Canopy and
avenue completeness are limited by what that snapshot maps; no aerial
texture, surveyed headstone inventory or custom mausoleum architecture is
claimed. `:cemeteries_test` checks the built names, attribution, positions,
terrain relief, valid decoded geometry and costs. Gallery views
`:colma-cemeteries` and `:mountain-view-cemetery` show the two areas.

The build target `//assets/landmarks:ownership` supplies one
`<landmark>.ownership.json` beside each generated `.landmark.json`. Each
file has two sorted, unique lists of integer OpenStreetMap IDs, for example
`{"osm_ways":[432712476,432712479],"osm_relations":[]}`. The regional
buildings can exclude those elements. An owned multipolygon includes its
relation and boundary ways. At airports the list comes from the building
plan after roof measurement. A landmark mapped only by nodes has two
empty lists. These files are build inputs and cost the browser zero bytes.

    bazelisk build //assets/landmarks:dumbarton_bridge   # the bridge as measured, JSON
    bazelisk test //assets/landmarks/...                 # each step held to the real world and to the one before

A landmark is a structure that stands out of the terrain, a bridge, a
tower, a hangar, or a place made of such things with what is laid on
the ground between them: an airport (Airports, below). Its model is a pure function, run in the build, of a
description of it: a girder bridge of this centreline, this deck, these
piers. Levels of detail and texture coordinates come from the same
function, and so will the collision shape. A model made by hand is the
exception. The first landmark, and the case the pipeline was made on,
is the Dumbarton Bridge, California 84 across the south of San
Francisco Bay, 5 km north of Palo Alto's runway.

    bazelisk build //assets/landmarks:dumbarton_plan     # the description with the rules' numbers, JSON
    bazelisk build //assets/landmarks:landmarks          # what the page loads: the list and every mesh

The steps, each a build action whose output the next reads:

1. **Measure** (`surveyor`): the description, `<name>.bridge.json`.
2. **Plan** (`modeller`, `landmark::girder::plan`): the description
   with what it leaves open filled by rules, `<name>.plan.json`. Every
   number says whether it is `measured`, from the `inventory` or a
   `rule`, and where from.
3. **Generate** (`landmark::girder::model`): the shape at each
   tolerance, `<name>.<level>.lmk`, and its entry in the list of
   landmarks, `landmarks.json`.
4. **Draw**: the page reads the list, in pages as its cells come in
   sight (`index.json` and `landmarks_pages/`: `landmark/src/index.rs`,
   "The pages"), picks a level by distance and fetches it (Rendering,
   above; `app/src/landmarks.rs`). The whole list, `landmarks.json`,
   is the tests'; the site does not serve it.

**Three sources**, each a module under `third_party/` that pins its
downloads by checksum and says how to update them:

| Source | What it gives | Pinned as | Licence |
|---|---|---|---|
| OpenStreetMap (`openstreetmap`) | where things are in plan, what they are, what runs over them: ways, tags | Geofabrik's extract of Northern California of 2026-01-01, 630 MB; the yearly extracts are kept for good | ODbL 1.0 |
| Lidar from NOAA's Digital Coast (`noaa_lidar`) | the shape: every surface an aircraft can see, to centimetres | twelve tiles of two surveys of the bay, 2025 and 2010, 243 MB | public domain |
| National Bridge Inventory (`fhwa_nbi`) | what cannot be seen: span counts, the longest span, clearances, materials, lanes | California's file of 2025, 11 MB | public domain |

The lidar the bridge is measured from is the survey of 2025 for the San
Francisco Estuary Institute, flown to the USGS's specification: twelve
returns per square metre, with bridge decks, wires, towers and poles
classified. The USGS's own 3DEP survey of 2010 has two returns per
square metre and three classes, and serves as the independent survey
the first is held to. Both come from NOAA's public bucket, because the
USGS's server for 3DEP point clouds turned most requests away when this
was written; `third_party/noaa_lidar/MODULE.bazel` has the account.

**The build** (`landmark/defs.bzl`; the surveyor, `surveyor/`, does the
work, and `landmark/src/` documents each file):

| Rule | From | Makes |
|---|---|---|
| `regional_maps`, `osm_extract` | the OpenStreetMap snapshot, all registered boxes | `<name>.osm.json`: everything mapped in the box, with all its tags |
| `nbi_record` | a state's inventory, a structure number | `<name>.nbi.json`: the bridge's record, decoded, in metres |
| `bridge` | an extract, the ways of the carriageways, lidar, GEOID18, a record | `<name>.bridge.json`: the bridge as measured |
| `bridge_profile` | a bridge, another survey's lidar | `<name>.profile.json`: its deck's heights in that survey |
| `osm_census` | the snapshot, a box | `<name>.census.json`: how much there is of each kind of landmark |
| `girder_bridge` | a bridge | `<name>.plan.json`, `<name>.<level>.lmk` for each tolerance, `<name>.landmark.json` |
| `landmark_index` | `girder_bridge`s | `landmarks.json`, and with it every mesh it names |

The regional map action reads and inflates the Northern California PBF
once for all boxes in `assets/landmarks/BUILD.bazel`. It locates nodes
inside each box, gathers the whole ways that touch those nodes and then
resolves their nodes and relations in the same decoded blocks. Each box
has a separately hashed output. Adding a box can reuse the downstream
actions for boxes whose contents are unchanged.

**Measuring a bridge** (`surveyor/src/measure.rs`). The mapped
carriageways say where to look, to a few metres. The lidar returns
classified as bridge deck say where the deck is: the axis is moved onto
the middle of them, and the deck begins and ends where they do. Every
5 m along that axis the surveyor fits a plane to the roadway either
side, which gives the height on the axis and the crossfall through
whatever stands on the road, and finds the edges; then the ground or
water beside, the pile caps under the deck, and the poles on it, each
with its shaft and the end of its arm. Barriers are the narrow lines of
returns 0.3 to 2 m above the roadway that run on from section to
section. Painted lines are found in how strongly the roadway sends the
pulse back: a line is a peak of intensity across the deck, and whether
it is broken, and how, comes from folding the returns along it by
every period from 3 to 40 m.
Everything is worked out in WGS 84's earth-centred axes: a station is a
distance along the axis on the ellipsoid, an offset a distance to the
right of it, and nothing is flattened onto a plane. Over the bridge's
2.6 km the earth rises 0.135 m above the chord between its ends, and
the description has that (`dumbarton_test`).

**The description** (`landmark/src/bridge.rs`) is plain data for any
girder bridge anywhere: sections 5 m apart, each with the deck's
surface on the axis in ECEF, its edges, its crossfalls and what is
beside it; the piers and poles seen; the mapped ways over it with their
lanes, direction and offset; the inventory's record. Each section says
what it rests on: surveyed, interpolated across a hole in the survey
with a bound on the error, or the road on the ground before and after.
It holds no mesh and no guess at what no source shows.

**What the sources pin down for the Dumbarton Bridge, and what they do
not.** "Rule" means a model would have to assume it.

| | From | How well |
|---|---|---|
| Axis in plan | lidar deck returns | 0.25 m; over the hole, the map's line, 1 m and worse |
| Length | lidar: 2631.0 m; inventory: 2621.3 m; map: 2631 m | the lidar's deck class takes in the approach slabs: 10 m |
| Deck width | lidar: 26.3 m; inventory: 25.9 m | 0.4 m |
| Deck height, crossfall | lidar, 440 of 527 sections | centimetres; the roadway falls about 1.7% either side |
| Deck height over the middle 440 m | interpolated | up to 1.75 m; the crest is 31.3 m above sea level, the last surveyed point 30.95 m |
| Piers | lidar sees 10 pile caps of the steel spans, 61.0 m apart | 0.5 m along; shape of the cap's top only |
| Other 74 piers | inventory: 15 main spans, 70 approach spans, longest 103.6 m | count and one length; positions are a rule |
| Channel clearance | inventory: 25.9 m above mean high water, 61 m wide | lidar has no return from under the deck: 4.4 m are left for the girder |
| Girder depth, pier shape, bearings, expansion joints | nothing | rule, or the as-built drawings |
| Lanes | map: 3 each way; inventory: 6; lidar intensity: 7 of the 8 lines, 3.3 m apart | 5 cm; the eighth line, worn, is a rule |
| Lane lines' stripes | lidar intensity: a cycle of 14.61 m, stripes of about 4 m | Caltrans paints 12 ft every 48 ft, 14.63 m; a pulse's width lengthens a stripe |
| Colours of lines | nothing | rule: MUTCD |
| Median and edge barriers | lidar: three of 0.8 m and a railing of 1.2 m outside the path | 5 cm in height, 0.25 m across |
| Light poles | lidar: 53, alternating sides every 36 m, 12.2 m high, arms of 3.8 and 6 m | 0.5 m; none over the 440 m without survey, and some missed: rule |
| Path on the south side | map and inventory | side and width (2.4 m) |
| Lights, markings, signs, colours | nothing | rule, or photographs |
| Causeways and abutments | terrain; lidar ground beside the deck | the causeways are in the terrain tiles |

The three sources agree where they overlap, and the tests say how
closely (`assets/landmarks/dumbarton_test.rs`). The most telling: the
lidar sees pile caps 61.0 m apart either side of its hole and 487.6 m
apart across it; the inventory counts 15 main spans, of which those
caps bound eight, and gives the longest as 103.6 m; seven spans in the
hole with one of 103.6 m leave six of 64.0 m. A count one off would
leave 54.9 or 76.8 m. The plan goes one step on: with the spans in the
hole as long as those seen, 60.9 m, and the two beside the longest
sharing the rest, those two are 70.2 m, two thirds of the longest as a
continuous girder's side spans are, and the fifteen spans then read the
same from both ends to half a metre, which nothing told the rule
(`dumbarton_model_test`).

**The generator** (`landmark/src/girder.rs`, which lists every rule and
its source). Everything is a cross-section carried along a line: the
superstructure of each unit, each barrier, each column, each pole.
Positions are worked out in earth-centred axes in f64 from the
description's own frame at each station, so the deck follows the
earth's curve. A level of detail is the same function at a coarser
tolerance: stations are left out where the deck between their
neighbours is straight to half the tolerance, the slab and its
cantilevers become a trapezium, round things get fewer sides, and a
part thinner than a sixteenth of the tolerance is left out, the page
having faded it out by then. Nothing is made thinner: what a part
covers of the picture from far away stays what it is. The roadway is
not broken where barriers stand at a level that leaves them out, an
abutment is left out where what shows of it above the ground is, and a
column is cut into rings where the shade changes only on the finest
level and only where it is taller than the deck is wide; under a lower
deck the baked occlusion carries it.

**The mesh** (`landmark/src/mesh.rs`, which documents the file) keeps
the sweeps as sweeps: a template for each cross-section and a ring of
33 bytes for each place it stands, deflated. The Dumbarton Bridge:

| Level | Tolerance | Drawn from | Triangles | File |
|---|---|---|---|---|
| 0 | 0.1 m | nearer than 280 m | 21,768 | 75 kB |
| 1 | 0.4 m | 280 m | 11,208 | 49 kB |
| 2 | 1.6 m | 1.1 km | 4,601 | 27 kB |
| 3 | 6.4 m | 4.4 km | 3,000 | 20 kB |
| 4 | 25.6 m | 18 km, to 290 km | 704 | 6 kB |

(Distances for a picture 720 pixels high and 55 degrees tall; the
build's `<name>.landmark.json` has the exact sizes.) A flight past the
bridge downloads 172 kB at most, less than nine terrain tiles.

**Linda Mar beachfront Cantina** (`landmark/cantina/`,
`assets/landmarks/pacifica.json`). The Pacifica Taco Bell occupies OSM way
1292202052, west of Highway 1 at 37.597188° N, 122.503750° W. Its long axis
runs about N27E. Two opposed shed roofs rise around a lower service roof;
pale posts project above the timber siding. A raised, railed deck wraps the
ocean side, with picture windows, a highway-side entrance ramp and violet
bell signs. The [operator's venue page](https://tacobellcantinas.com/pacifica/)
and the two exterior photographs linked in the source describe the shape.
Dimensions and roof heights are scenic estimates from those photographs,
not measured architectural data. Its base samples the delivered terrain's
ellipsoid height during the build. The mapped footprint is excluded from
ordinary buildings. `pacifica-south` and `pacifica-north` are the coastal
approach gallery views.

**Altamont Pass wind turbines** (`//assets/landmarks:altamont`). Six projects
line the ridges along the Vasco Road corridor southwest of Byron Airport.
The US Wind Turbine Database v9.1, September 28, 2026, locates 194 turbines
there. The project names delimit the landmark. Patterson Pass, Mulqueeney
Ranch and the Tracy installations farther east are outside it.

| Project | Year | Turbines | Type | Hub / rotor diameter (m) | Red beacons | Modelled flashes/min |
|---|---:|---:|---|---:|---:|---:|
| Diablo Winds | 2004 | 31 | Vestas V47-0.66 | 60 / 47 | 7 | 31 |
| Buena Vista | 2006 | 38 | Mitsubishi MWT62/1.0 | 55 / 61.4 | 11 | 28 |
| Vasco (repower) | 2011 | 34 | Siemens SWT-2.3-101 | 80 / 101 | 26 | 30 |
| Golden Hills | 2015 | 48 | GE1.7-100 | 80 / 100 | 35 | 32 |
| Golden Hills North | 2017 | 20 | GE2.3-116 | 80 / 116 | 20 | 29 |
| Summit Wind Repowering | 2021 | 23 | GE2.7-116 | 90 / 116 | 18 | 33 |

The CSV describes its coordinates as ArcMap GCS North American 1983.
Four NADCON5 adjustments take these through HARN, FBN and NSRS2007
to NAD83(2011), then the simulator’s Helmert transform takes them to
ITRF2014 at 2010.0. Towers stand on the level-13 terrain.
`//surveyor:altamont_test` compares three positions with FAA records and
the Golden Hills nacelle at case 3054044 with Alameda County’s 2021 lidar.
The built positions for cases 3036014, 3054044 and 3054021 are respectively
17 m, 0.6 m and 0.2 m from their FAA obstacle coordinates. At 3054044
(37.710641° N, 121.654550° W), the terrain puts the 80 m hub at 473.54 m
ellipsoidal height. Over 40 lidar returns fall within 10 m horizontally and
4 m vertically of that hub.
The six LMK2 meshes instance tubular towers, nacelles and tapered blades.
The enclosure and blade sections are representative. Project bounds enclose
the complete swept discs. The tower’s apparent width limits streaming
from both the camera and the shadow views. Each project casts resolved
silhouettes in one instanced draw per cascade. Sub-texel shadows are omitted.
[USWTDB release](https://doi.org/10.5066/F7TX3DN0)

Each rotor starts at its own noise phase. The wind sets yaw and operating
speed. The Mitsubishi runs at 19.8 rpm and the Vestas at 28.5 rpm.
For variable-speed machines the display interpolates within the published
ranges using a representative cut-in to rated-wind curve. The Siemens
runs at 6–16 rpm, the GE 1.7 at 9.65–16.1 rpm, and the two 116 m families
at 7.9–15.6 and 7.4–15.7 rpm. Changing wind immediately changes the pose.
[Mitsubishi specification, §3.1](https://www.usedwindturbines.co.uk/wp-content/uploads/2011/06/Mitsubishi-Main-MWT100062A-Specification.pdf)
[Vestas V47 specification](https://www.ledsjovind.se/ventosum/Vestas_V47.pdf)
[Siemens SWT-2.3-101 specification](https://patternenergy.com/wp-content/uploads/2021/08/09_South_Kent_Wind_Turbine_Specification_Report.pdf)
[GE 1.x-100 specification](https://www.livingstoncounty-il.org/wordpress/wp-content/uploads/2014/11/PR-Ex.-13-GE-1.79-100-specs.pdf)
[GE 2.3-116 specification](https://documents.dps.ny.gov/public/Common/ViewDoc.aspx?DocRefId=%7B16846E85-3E3C-451B-AB23-CC3789412160%7D)
[GE 2.0–2.7-116 specification](https://cerrogordo.gov/files/meeting_assets/kevinlyndon_sutcliffe_garydonna_sutcliffe_special_use_2019-05-28_96750.pdf)

**The flash seen from the air.** FAA Digital Obstacle File cycle 260802
identifies 110 lights as synchronized red (W) and seven as red (R).
For 75 turbines the FAA specifies no lighting. Two Diablo units have
no matching FAA ID and the model leaves them dark. Only the 117 lit nacelles
get L-864 fixtures, replacing the regional obstacle-top lights.
The FAA depicts 30 ± 3 flashes/min for turbines and recommends synchronizing
a farm. The Vasco environmental report describes nighttime red flashing lights.
[FAA AC 70/7460-1M, wind turbine lighting diagram](https://www.faa.gov/documentLibrary/media/Advisory_Circular/AC_70-7460-1M_Change_1_POST.pdf#page=106)
[FAA AIP, ENR 5.3](https://www.faa.gov/air_traffic/publications/atpubs/aip_html/part2_enr_section_5.3.html)
[Vasco Winds environmental report](https://www.contracosta.ca.gov/DocumentCenter/View/5349/Vasco-Winds-Repowering-DEIR?bidId=)

The pilot observation is of scattered flashes followed by a flash across
the whole farm. The precise clock settings and controller interconnections
are unverified. The simulation assumes one free-running clock per project,
including the seven red-coded Diablo lights, and assigns the rates in the
table. Each shows the simulator’s 0.5 s red pulse. Its phase offset is
derived from the project’s first turbine through `noise`, within 0.08 turns.
The clocks slip relative to one another and return to the same phase
relationship every 60 seconds. The common flash follows from their periods.
`//assets/landmarks:altamont_lights_test` samples the built light set.
The gallery has `byron-wind-farm-day` and `byron-wind-farm-night`.
To film a complete beat, run
`bazelisk run //gallery:clips -- --seconds 62 --fps 10 --at 0.1,30.1,60.1 byron-wind-farm-night`.

**Golden Gate Park windmills** (`landmark/windmill/`,
`assets/landmarks/{dutch,murphy}_windmill.json`). Dutch stands at
37.770440892° N, 122.509405798° W; Murphy at 37.765001914° N,
122.508696783° W. These are area centroids of mapped gallery footprints
287921407 and 287927026, which alone are excluded from generic buildings.
The [National Register nomination](https://npgallery.nps.gov/GetAsset/c1fdf718-784e-42c5-92fd-055bc965e42b)
(section 7, pp37–38) gives Dutch's 75 ft tower and 33 ft foundation and
Murphy's 95 ft tower and 114 ft sail span; the
[Western Neighborhoods Project](https://www.outsidelands.org/dutch_windmill.php)
gives Dutch's 102 ft spars. Photographs linked in each source guide the round
cedar Dutch tower, octagonal slate Murphy smock, rounded patinated caps,
open lattice sails, supported galleries and rear fantails. Both bases sample
the delivered terrain at build time and embed a one-metre skirt. Intermediate
section heights, cap curves, gallery braces and material colours are scenic
approximations. The caps face west with diagonal stationary sails; actual
caps yaw and sails turn. The nearby cottage, garden, paths and terrain are
left to their existing layers. Two compact levels keep the open sail lattice;
`dutch-windmill`, `murphy-windmill` and `windmills-offshore` show their close
and Ocean Beach approach views. `//assets/landmarks:windmills_test` checks
delivered placement, published tower heights, bounds and ownership.

**Who owns a landmark, and which level is drawn**
(`landmark/src/index.rs`). Not a terrain tile: the bridge lies across
three tiles of the finest level, and tiles come and go with how sharp
the ground must be. A landmark is a thing of its own with a box about
it, chosen from the same eye by the same measure as the terrain: a
level is good while its tolerance is no more than a pixel at the
nearest point of the box (`FLAT_ENOUGH`, as for the terrain's
triangles). Levels are fetched as tiles are, under a digest, the
coarsest along with the one wanted when nothing is loaded, and the
picture is not called complete until the level wanted is drawn. What a
landmark shares with the tiles is an address: the list files it under
the deepest tile that holds its centre and is twice its radius across,
and those tiles make a tree of cells in the list (format 2), each with a
sphere about everything under it and the thickness of the thickest thing
there. The page walks it with the scene's traversal (`scene/`), as it
does the terrain and the bridges, so a region with no landmark near is
passed over in one test however many landmarks there are.

**Over the horizon.** The traversal's horizon otherwise takes the ground
to be as low as the Dead Sea's shore, which from a runway puts it
160 km off. For the landmarks it is the ground the frame draws
(`terrain_view::ground`, `scene::Ground`): within 300 km, a sphere that
touches the ellipsoid under the eye and curves as much as it does,
lowered to the lowest ground drawn within reach (each quarter tile's
lowest sample, less the sag of its chords and 10 m for the waves). A
landmark whose box is under that horizon is behind the ground the
picture draws, and is neither drawn nor fetched: from Palo Alto's runway
the container yards, the San Francisco street trees and the cemeteries
37 to 46 km off, 75,000 triangles and 39 draws.

**On the ground.** Columns, footings and abutments go 4 m below the
ground or water the survey saw beside the deck, more than the drawn
ground differs between its levels of detail; `dumbarton_model_test`
holds that against every level of the built terrain. Between its
abutments the bridge stands in water at sea level (Terrain tiles,
"Water").

**The bridge is not in the terrain**, so it will not be drawn twice:
3DEP is the bare earth, and under the deck it has the bay. There is no
imagery. The causeways at both ends are in the terrain, a few
decimetres from the road the lidar has on them, and the road is drawn
on the terrain up to the deck. So the deck is eased, over its last
10 m at each end (`girder::EASE`, about an approach slab's length), to
the height of the terrain the page draws there at its finest
(`Plan::ends`, read from the built tiles by `girder_bridge`'s
`terrain`): the roadway meets the road on the causeway in height as
well as in plan, where it stood 0.2 to 0.4 m off before.

### Stadium bowls

The surveyor measures radial sections from the field opening to the outside
wall of a stadium building relation in OpenStreetMap. The middle of the
mapped pitch supplies the local WGS 84 frame. The field elevation is the
median of the lidar returns inside the pitch. Each side begins at a mapped
node on the field opening. The survey takes the upper quartile of returns in
one-metre strips on 128 bearings. The shortest horizontal distance to the
mapped field opening gives the depth across the seating. Each shared rail
follows a parallel offset of that outline. A recessed access tunnel meets
the first row locally while the upper rails continue across it. The median
across the bearings of a side gives its cross-section. A strip needs returns
on at least half those bearings. The venue data picks one strip on each
recognisable deck, roof or concourse. The survey chooses the joins between
them by minimising the sum of absolute height residuals. Each seating tier
uses the median pairwise slope and median intercept of its fitted strips.
Each roof or concourse uses one median elevation.

Every station along a side shares the resulting rail heights and rake. The
model clips a tier where it reaches the mapped wall or suite tower. It
closes the height difference at a change of stand and leaves the space under
the canopy's leading edge open. Coarser levels simplify both the rails in
plan and the profile across the rows within their tolerance. Roofs, concrete
concourses, coloured seats and the outer facade have their own surfaces.
Individual rows and canopy framing are unresolved. The survey compares the
terrain triangles with each lidar return inside the mapped pitch and reports
the range and percentiles of the one-metre cell medians. The drawn field
clears all terrain grid corners that can meet the wider opening by half a
terrain height quantum. Each venue streams and casts shadows through its own
landmark entry. The survey writes the building relation and mapped building
parts for the regional building catalogue.

Covered arenas use the same stadium mesh and level-of-detail rules. The
surveyor follows the building footprint on 96 bearings. Radial bins measure
the upper roof. On a round arena every sector votes for one radius; on an
asymmetric arena neighbouring sectors preserve the shape of the eaves.
Vertical strips measure the exterior below the roof. The modeller keeps
common angular and vertical stations, dropping rows within each level's
geometric tolerance. A concrete frame or a glazed entrance can recur
around the measured shell without adding an interior underneath it.

#### Oracle Park

The park's August 2025 San Francisco Bay-Delta lidar measures the low
right-field arcade and the high stands behind home plate. OpenStreetMap
supplies the infield clay, grass diamond, mound and centre-field fence.
The Giants give the centre-field fence as 8½ feet high, including the
wire, and the tallest of five light standards as 178 feet. The surveyor
fits the centre-field video housing to its mapped outline and upper-decile
lidar elevation. The panel stands 70.87 ft high according to the
[Giants’ display specifications](https://www.mlb.com/giants/ballpark/videoboard).
The survey fits the axes and lengths of the five floodlight banks to connected groups
of high returns. Their supports start at the surface measured beneath
each bank. The test checks the park's position, the height of the banks
and the distances down both lines and to centre field. [Giants ballpark
guide](https://www.mlb.com/giants/ballpark/information/guide) and
[ballpark history](https://www.mlb.com/giants/history/ballpark).

#### Levi’s Stadium

Santa Clara County's 2020 lidar measures the seating and the SAP Tower on
the west sideline. The tower has its own mapped outline and a green roof.
The two end-zone screens use mapped footprints and top and bottom heights
above nearby exterior ground. The 2020 stands and mapped housings describe
the earlier display installation. [The 49ers’ 2025 screen replacement](https://www.anc.com/project/levis-stadium-san-francisco-49ers).
The football field's mapped rectangle includes its six-foot white border.
The end lines, sidelines and five-yard lines follow the interior of that
rectangle. The test measures the white paint in the finished mesh against
the league's 360 by 160 feet and checks the venue against the county's
stadium inventory. [NFL Rule 1](https://operations.nfl.com/the-rules/nfl-rulebook/)
and [the stadium's green roof](https://levisstadium.com/sustainability/).

#### Oakland Coliseum

OpenStreetMap separates Mount Davis on the northeast from the original
circular stands. The August 2025 Bay-Delta lidar measures their tiers and
six floodlight banks. The field lies 8.77 m below median exterior grade.
The original stadium drawings give 28 ft (8.53 m). The MLB inventory places
the old home-to-centre line at 55° true. The Roots laid their field along the third-base line. Its two
surveyed goals stand 101.98 m apart at 10.1° true. The team's December 2024
announcement gave 114 by 74 yd (104.24 by 67.67 m). The build uses the
August goal spacing and the published width. Its paint follows IFAB Law 1.
The old mapped baseball opening gave the grass a ragged edge. In the 2025
survey the build follows 128 radii out from midfield. The grass ends where
the intensity falls below the fifth percentile of midfield returns. Three
successive metre bins above turf by 0.45 m locate the front rows. Between
them the warning track is 2–11 m wide (median 6 m). The gallery shows the
two Oakland venues together. [Field contractor’s aerial photograph](https://mcguireandhester.com/oakland-roots-sc-coliseum-field-conversion/). [Original design, pp. 42–43](https://www.usmodernist.org/AW/AW-1966-09.pdf),
[MLB inventory](https://statsapi.mlb.com/api/v1/venues/10?hydrate=location,fieldInfo),
[Roots field orientation](https://www.oaklandrootssc.com/news/2024/08/22/oakland-roots-sports-club-announces-field-orientation-and-general-capacity-for-2025-at-the-oakland-coliseum/),
[field dimensions at the unveiling](https://www.ktvu.com/news/oakland-roots-unveil-soccer-field-oakland-coliseum).

#### Oakland Arena

The arena has a cable-supported concrete roof on 32 X frames. The as-built
description gives 420 ft across the ring and 56 ft for the frame height.
The lidar gives 129.88 m across the ring against the published 128.02 m.
The roof drops from its newer central cap onto the original dish, then climbs
to the compression ring at the eaves. The landmark owns OSM way 23426633.
[Original design and construction photographs](https://www.usmodernist.org/AW/AW-1966-09.pdf),
[architect’s project](https://www.som.com/projects/oakland-alameda-county-coliseum/).

#### Chase Center

The Chase Center exterior uses the covered form of the stadium generator.
The survey takes roof sections on 96 bearings, following the main lid out
to the lower terrace. The upper envelope of the lidar in each facade band
supplies the outline of a drum. The facade contractor describes 14 drums
and 40,000 ft² of atrium curtain wall. The mapped West Entrance and Seeing
Spheres plaza locate the glass entrances. Their published 47 ft and 85 ft
heights set the glass cutouts. The landmark owns way 579646390. Its test
compares the centre with the city's permit address point and the roof
against the contractor's 134 ft. [Facade specifications and photographs](https://enclos.com/project/chase-center-arena/),
[engineers’ description](https://www.asce.org/publications-and-news/civil-engineering-source/civil-engineering-magazine/issues/magazine-issue/article/2020/12/chase-center-arena-in-san-francisco-excels-above-and-below-ground/),
[city permit](https://data.sfgov.org/resource/i98e-djp9.json?permit_number=202202168133).

#### SAP Center, Stanford and California Memorial

The April 2020 Santa Clara County survey supplies SAP Center's metal shell,
diagonal ridge and lower roof. The model crown is 32.6–37.5 m above the
survey's exterior grade deciles, which bracket the San José Arena
Authority's 117 ft (35.66 m). The same survey measures Stanford Stadium's
two decks and west press box. The two elevated video boards use the mapped
heights and footprints of their housings and supports. Stanford's kept view looks back toward Hoover
Tower. [Arena Authority](https://www.sjaa.com/sap-center-at-san-jose.html),
[Sharks arena guide and exterior photograph](https://media.d3.nhle.com/image/private/t_document/prd/g6mcjieqwnynj1sjailm.pdf),
[Stanford Athletics](https://gostanford.com/facilities/stanford-stadium).

The March 2019 Northern California Wildfires survey measures California
Memorial Stadium's seating slopes and the curved press box on the west.
Its mapped bowl opening measures 140.3 by 82.2 m on the field axes. The 1924
engineering account gives 459½ by 267½ ft (140.1 by 81.5 m). The three college football
fields use their mapped centre and bearing and NCAA field dimensions.
[Original stadium dimensions](https://usmodernist.org/AECA/AECA-1924-07-12.pdf),
[California Memorial Stadium, Structural Engineers Association of Northern California](https://legacy.seaonc.org/structure/uc-berkeley-california-memorial-stadium/).

#### PayPal Park, CEFCU and Kezar

Separate grandstands use the same stadium generator. Each side's mapped
outline bounds its seating tiers. For each metre across a tier, the
surveyor takes the median return over the middle half of the side,
then fits a plane with the median pairwise slope. The three roofs at
PayPal Park hide the rear seats. The architect's 30° rake extends the
exposed rows under the canopies. The survey measures the open-end screen
from its mapped face. The FAA's 77 ft stadium obstruction agrees with
the canopy within 1.5 m. The regional light file carries the stadium,
sign and pole obstruction lights. [Earthquakes venue photographs](https://www.sjearthquakes.com/paypalpark/),
[architect's account of the seating](https://www.si.com/soccer/2015/03/13/san-jose-earthquakes-avaya-stadium-mls).

CEFCU's April 2020 survey measures the west and end stands. The mapped
east-side Athletics Center opened in 2023. Its roof height uses a scaled
photograph and exterior road grade, as described in World above. At Kezar,
the 2010 Golden Gate survey measures the two straight stands. The map
places the inner and outer edges of the track. A lap 0.30 m out from the
inner kerb measures 399.85 m against the standard 400 m. USF gives 110
by 72 yd for the soccer layout. [Spartan Athletics Center, SJSU football guide, p. 5](https://storage.googleapis.com/san-jose-state-prod/2024/09/04/XbAPm7AZCxbFDMV6n5MWGrUD77uvMik3x4Jtsc0T.pdf),
[USF Kezar dimensions and photographs](https://usfdons.com/sports/2012/8/5/Facilities_0805120702).

### NVIDIA headquarters

The April 2020 Santa Clara survey resolves both roof shells, including
Voyager before its opening. A triangular lattice follows the measured roof
heights, with the 70 ft Voyager framing grid as the sampling interval.
Low or absent lidar reflectance inside each roof locates 236 and 271 glazing
patches. Endeavor's median patch has the area of a 2.41 m equilateral
triangle, compared with NVIDIA's 9 ft (2.74 m) skylights. Voyager reaches
34.3 m above grade at the highest roof cell. FAA obstacle 06-230263 gives
108 ft (32.9 m) and lies inside its footprint.
[Structural grid](https://www.aisc.org/awards-and-honors/ideas-awards-archive/nvidia-phase-ii-voyager/),
[NVIDIA fact sheet](https://media.iprsoftware.com/219/files/20174/NVIDIA%20New%20Corporate%20Campus%20Fact%20Sheet.pdf)
and [Gensler photographs](https://www.gensler.com/projects/nvidia)

### Meta rooftop parks

MPK 20 and MPK 21 follow their mapped building and park outlines. The
September 2025 Bay-Delta survey supplies separate heights for the roofs
and vegetation. MPK 20's mapped park covers 8.62 acres against nine acres
in the landscape design. The park outline on MPK 21 covers 4.86 acres,
including hardscape. Lidar resolves 3.12 acres of canopy there. Meta
reports 3.6 planted acres.
[Landscape plan and photographs](https://asla-ncc.org/portfolio-items/facebook-mpk20/)
and [Meta's MPK 21 photographs](https://about.fb.com/news/2018/09/expanding-our-home-in-menlo-park/)

### Shoreline Amphitheatre

The Bay-Delta survey measures the tensile roof, its two peak collars and
the slopes of five mapped seating areas. The mapped fabric tips span
146.3 m. The renovation architect gives a nominal 460 ft (140.2 m)
span and a height of 200 ft (61.0 m). The highest mast return is 56.1 m
above the lowest surveyed ground around the canopy. The architect's height
datum and survey extremities cannot be matched more closely.
[Architect's dimensions](https://www.hellermanus.com/shoreline-amphitheatre)
and [venue photographs](https://specialevents.livenation.com/venues/shoreline-amphitheatre)

### Ames wind tunnel

The 80 by 120 ft designation describes the test section. NASA gives the
exterior inlet as 360 ft wide by 130 ft high (109.73 by 39.62 m), with
102 vertical vanes. Its pale surround spans the mapped 124.4 m front.
The highest measured roof or steel cell is 50.72 m above grade, against
167 ft (50.90 m) in FAA obstacle 06-025926. The survey also covers the connected 40 by 80 ft circuit and drive housing on
OSM way 41841254. Their windowless metal shell follows the lidar. The neighbouring
centrifuge building has its own footprint and remains in the regional tiles.
[NASA fact sheet and photograph, p. 9](https://ntrs.nasa.gov/citations/20190000815)
and [NASA inlet description](https://ntrs.nasa.gov/citations/20210000290)

The campus and hall finishes use the same glass and roof palette as the
regional buildings. The photographs and engineering surveys cited for each
landmark identify materials or colour families. The following reflectances,
gloss, weathering and construction joint pitches are estimates.

| Landmark | Surface evidence and treatment |
| --- | --- |
| NVIDIA | Gensler's photographs show pale roof facets and dark skylights. The surveyed facets take a pale sheet finish. Glass facades use the regional commercial storey and bay defaults of 3.9 and 3 m. |
| Meta MPK 20 and 21 | The landscape plan and Meta photographs put planted cover on the roof. Its seasonal green is estimated. Lidar supplies the canopy. Glazed walls use the same pane boundaries for daylight reflections and occupied windows at night. |
| Shoreline Amphitheatre | The architect identifies a tensile roof. The pale membrane uses broad, subtle variations over the measured folds. Red seat and mast colours follow venue photographs. |
| Ames wind tunnel | NASA photographs show a pale inlet and closed sheet-clad circuit and drive housing. The vanes and dark openings remain separate. |
| Hangar One | HAER CA-335 distinguishes the metal sides and upper roof membrane. The restoration-era lidar locates their shoulders. Both the grey cladding and darker crown are estimates. |
| Cow Palace | The arena photographs show a light metal barrel roof. Its seams are representative and follow the measured roof surface. |
| Lick Observatory | The observatory photographs show pale panelled domes. Moving shutter parts and panel widths are unresolved. |
| Palace of Fine Arts | The reconstructed cast ornament imitates travertine. The warm dome and buff columns follow the city's photographs, with separate coat colours and weathering. The hall has a metal upper section. [City landmark nomination and photographs](https://ohp.parks.ca.gov/pages/1067/files/CHL_San%20Francisco_Palace%20of%20Fine%20Arts.pdf). |

### Oracle at Redwood Shores

OpenStreetMap supplies the six curved office outlines along Oracle Lagoon and
the two low buildings on the parkway. San Mateo County's independent
footprints place all six towers at the same sites. On the five western towers
their east and west edges lie 3.8–5.9 m east of the map's edges. The survey
registers each mapped outline against the local 2025 Bay-Delta roof returns
before fitting circles to its curved sections. The roofs and local ground
go through the surveyor's NAD83(2011), NAVD88 and GEOID18 conversion to
the simulator's WGS 84 frame. A tower's main roof is the median of its
building-class returns. On building 300 the cloud classifies much of the roof,
including the raised round end, as a transmission tower. The fit includes
these returns inside the footprint. Connected high roof cells distinguish
the two raised ends at 500. The map supplies the lagoon shoreline and the
regional road network supplies Oracle Parkway.
[County footprints](https://www.smcgov.org/tsd/gis-data-download) and
[Oracle campus plan](https://www.oracle.com/a/ocom/docs/olsc24-na-sf-driving-directions.pdf).

The structural engineer lists six towers of eight to sixteen storeys. The
leasing floor plans give 100, 200 and 300 Oracle Parkway eight, twelve and
sixteen floors; the map gives 400, 500 and 600 fourteen, twelve and nine.
Burlingame's planning report gives a campus range of 100–222 ft and two
storeys each for the conference and fitness centres. Oracle's plan places
the conference centre beside garage 320 at 350, and the fitness club beside
garage 220 at 250. The map labels the latter shape as 350. The curved
glass faces interpolate their radial normals at every mesh level. The
three-metre glazing bay, silver spandrel width and blue-green reflectance
are estimates from the engineer's photograph. The map records the same
blue exterior colour on all six towers. Measured main roof heights above
local grade, in address order, are 31.8, 47.3, 62.8, 55.1, 43.6 and
35.9 m. The lidar places the two low roofs at 11.6 and 9.1 m. Daytime reflections and
nighttime window occupancy use the same fitted storeys. Glazing in the
raised mechanical crowns stays dark. Rooftop equipment, signs and interiors
are unresolved.
[Engineer’s description and photograph](https://imegcorp.com/project/high-profile-headquarters-campus/),
[leasing floor plans](https://www.loopnet.com/Listing/100-Oracle-Pky-Redwood-City-CA/33616621/)
and [council staff report, p. 11](https://cms6.revize.com/revize/burlingamecity/document_center/Planning/CC%20Staff%20Report%20-%2006.18.12.pdf#page=11).

### Stanford Dish

The April 2020 Santa Clara County lidar supplies the rim in 48 angular
sections. A plane through their median positions gives the tilt, 15.2
degrees from vertical. In that plane the median radius gives a 45.18 m
aperture, compared with SRI’s 150 ft (45.72 m). The reflector falls 6.64 m
from rim to vertex. OpenStreetMap supplies the mount outline. The build
rotates the reflector into the survey frame and fits the stays to the
highest returns. [SRI’s description and photograph](https://www.sri.com/press/story/sris-the-dish-and-its-long-history/)

### Downtown Palo Alto towers

The 2020 lidar identifies the two towers as 525 University Avenue
(73.66 m) and 101 Alma Street beside Caltrain (43.02 m). The occupied
roof planes stand 63.37 m and 38.07 m above local grade. The tower and
the low annex at 525 have separate outlines. The landmark owns only
the tower. Its 15 floors, eleven repeated window bays and mechanical
penthouse follow the city’s architectural survey. The FAA lists the top
including equipment at 241 ft (73.46 m). Alma’s mapped 14 floors agree
with the planning commission’s description of a building over 140 ft.
[City historic resource evaluation](https://www.cityofpaloalto.org/files/assets/public/v/1/planning-amp-development-services/historic-preservation/historic-inventory/universityavenue_525.pdf)
and [commission minutes](https://www.cityofpaloalto.org/files/assets/public/v/1/agendas-minutes-reports/agendas-minutes/planning-and-transportation-commission/00-archived-agendas-minutes-and-reports/2012-agendas-minutes-staff-reports/oct24mins.pdf)

### Marin County Civic Center

The September 2025 Bay-Delta lidar supplies transverse sections along the
two wings and radial sections of the blue library roof. The step down to
the surrounding terrace places its outer lip 21 m from the crown. The
highest steel returns stand 49.13 m above nearby grade and fall within
0.91 m horizontally of the mapped spire centre. OpenStreetMap gives the
gold spire a height of 52 m. The county gives 172 ft (52.43 m).
[County architectural history](https://www.marincounty.gov/departments/cultural-services/frank-lloyd-wright/history-frank-lloyd-wright-marin)
and [roof restoration photographs](https://rainbow415.com/projects/marin-county-civic-center/)

### San Francisco Ferry Building

The 2025 survey gives the hall its transverse roof section and the height
of the tip of its flagstaff, 78.49 m above local grade. The mapped hall
measures 201.48 m along its longest facade, compared with 660 ft (201.17 m)
in the Historic American Buildings Survey. The mapped stages reach a 70 m
architectural crown. The Port gives 235 ft (71.63 m) and four 22 ft
(6.71 m) dials. The rear piers remain separate from the landmark.
[Historic American Buildings Survey](https://tile.loc.gov/storage-services/master/pnp/habshaer/ca/ca0600/ca0641/data/ca0641data.pdf)
and [Port Commission elevations and clock dimensions](https://www.sfport.com/media/9505/download)

### The Music Concourse

The de Young and the California Academy of Sciences share a view across
Golden Gate Park. Both buildings were open by the time of the 2010 Golden
Gate lidar survey. NADCON5 carries its horizontal coordinates from
NAD83(NSRS2007) to NAD83(2011), and GEOID18 supplies ellipsoid heights
from NAVD88. At the de Young, stitched OpenStreetMap ways form the hall
and its four open courts. The mapped tower sections rotate on the way up.
The surveyed crown stands 45.18 m above median grade around the hall.
The city gives 144 ft (43.89 m). The 51 m map tag supplies only the
relative spacing of the sections between the measured roof and crown.
Registering both pairs of mapped roof edges to the returns moves the tower
4.42 m west and 2.47 m south.
[City architectural description](https://sfrecpark.org/Facilities/Facility/Details/de-Young-Museum-37)
and [architect’s photographs](https://www.herzogdemeuron.com/projects/173-de-young-museum/)

At the Academy, three-metre lidar cells resolve the round roof hills.
The mapped planted area less its openings is 10,172 m² (2.51 acres).
A photovoltaic skirt surrounds it. Compact areas of weak or missing
returns on the hills locate 26 candidate skylights. The model draws their
measured areas as round glazing at close range. This is an incomplete
count, and the lidar cannot resolve the window frames or opening angles.
The museum gives 2.5 acres and
describes the glazed piazza, roof vents and solar canopy.
[Academy living roof](https://www.calacademy.org/exhibits/living-roof)
and [engineer’s description](https://www.arup.com/en-us/projects/california-academy-of-sciences/)

Herzog & de Meuron's photographs identify the de Young's perforated,
patinated copper. Its brown tones and the degree of variation in the
panels are estimated. The perforations fall below gallery resolution.
The gallery glazing uses unlit reflective bays. At the Academy the museum
documents the planted roof, skylights and photovoltaic canopy. Their
green, glass and solar-panel reflectances are estimates.

### Caltrain stations

Caltrain's historic station register and its photographs identify the
distinctive depot finishes. Burlingame and Gilroy use pale stucco with red
tile, San Carlos uses coursed sandstone, and Menlo Park and Santa Clara use
painted lap siding. Palo Alto uses concrete masonry and Diridon uses its
existing tapestry brick, arched windows and tile. Colour, weathering and
the typical siding and block dimensions are estimates. Every station uses
the same concrete platform and metal canopy rule where those parts are
mapped. A station with no documented finish uses the shared roof and
glazing defaults. [Caltrain historic stations](https://www.caltrain.com/about/historic-stations).

A station survey selects the platform ways from its OpenStreetMap stop
area, collects canopy footprints over those platforms, and measures the
depot if the station has one. The regional railway tiles supply the
tracks. Only the modeled parts are listed in the build’s ownership file.
At 4th and King the 2025 Bay-Delta lidar gives the six island platforms
their longitudinal grades, the canopies their heights, and the terminal
its roof profile. The stop area assigns each island to a pair of tracks
from 1 through 12. The six platform outlines measure 182.0–182.2 m
long and average 4.57–4.82 m wide. The nearby Muni platforms belong to
a separate stop area. The map places 28 platform lamps. Six have enough
nearby pole returns for a height measurement. The other 22 use the measured
median mounting height of 6.75 m. All use the regional 3,000 K LED rule.
[Caltrain’s station inventory and aerial photograph, slides 2 and 4](https://www.caltrain.com/media/1327/download)

The same generator makes the other thirty stations through Gilroy, including
the Stanford event stop. It takes each platform from the station's stop area.
At South San Francisco and Hillsdale, the two boarding edges enclose a single
island. For independent centreline ways the surveyor measures across twelve
sections and takes the median distance to a sustained 12 cm level change on
each side. Closed ways supply their own width. Class 17 deck returns and low
unclassified returns supplement ground-class returns on elevated platforms.
The source surveys are Bay-Delta (2025), Santa Clara County (2020), and Golden
Gate (2010) at Burlingame, where the newer swath ends within the station.
Point-mapped waiting shelters use a contiguous patch of level overhead echoes.
The survey lists unresolved shelter IDs alongside the modeled inventory.

Diridon's five platforms serve nine tracks. The depot's measured central
volume rises above its two wings. The central hall's three arched bays
and the wings' rectangular casements use the high roof's longitudinal span,
measured in 1.5 m lidar cells. At close range the roof fit is within 0.25 m.
The depot has tapestry brick walls and a clay tile roof. The mesh begins with triangles across
the mapped eaves. It subdivides each triangle at the lidar cell with the
largest elevation error until the retained surface fits the interior cell
centres to the level’s tolerance. A flat or pitched panel can therefore
cover many cells. A canopy thinner than that tolerance needs only its cap. The eight surveyed station buildings
include Gilroy and the shared concourse at Millbrae. Millbrae contributes
only Caltrain platforms 4 and 5. San Bruno's Caltrain stop area is separate
from its BART station. Each station is checked against Caltrain's parent and
boarding coordinates and an independent platform count.
[Caltrain station inventory](https://www.caltrain.com/stations-zones) ·
[Historic depots](https://www.caltrain.com/about/historic-stations) ·
[Corridor platform configurations, table 1](https://www.spur.org/sites/default/files/2017-02/Appendix_A_Existing_Conditions_and_Methodology.pdf)

### Candlestick Point

The park's two fishing piers follow three mapped ways. The 2025 Bay-Delta
survey supplies deck elevations, widths, fishing heads and rail heights.
The strongest height band halfway along each way separates the walking
surface from the water. Under Sunrise Point, clusters of returns between
water and deck locate twenty piles. The head measures 8.18 by 6.00 m, compared
with the 28 by 20 ft platform in the state's general plan.
[California State Parks general plan, p. 2-47](https://scc.ca.gov/webmaster/ftp/pdf/sccbb/2016/1612/exhibits/20161201Board03H_Candlestick_Point_Rainwater_Harvesting_Ex4.pdf)

Across the smaller shore and summit landmarks, Candlestick's walking
surfaces and Umunhum's structural bays use representative weathered
concrete. The Diablo summit museum uses the coursed-stone finish as an
approximation of its native rock. Stanford Dish uses pale metal on its
reflector and galvanized steel on the back. West Peak's photographed
white radome has a matte shell on its concrete pedestal. On Alcatraz the
NPS documents the pale lighthouse and restored water tower. All six use
estimated daylight reflectances. The beacon, navigation and obstruction
lights continue to follow their separate records.

### Mount Diablo summit beacon

The January 2019 Northern California lidar tile covers the stone hall,
octagonal lookout and beacon. The survey fits the lookout roof to the
densest upper layer and locates the optic from the returns above it. The
National Geodetic Survey independently places its station bolt directly
beneath the tower. A separate FAA obstacle stands 73 m away at its listed
coordinates. The museum beacon rotates on its December memorial night.
[NGS station HS5120](https://geodesy.noaa.gov/cgi-bin/ds_mark.prl?PidBox=HS5120)
and [Save Mount Diablo's lighting ceremony](https://savemountdiablo.org/experience/events-outings/beacon-lighting/)

### Lick Observatory

The 2020 Santa Clara lidar measures five white shells and their adjacent
halls. Three horizontal cuts locate each dome's axis. A belt near its
equator gives the diameter and metre-wide annuli give the roof profile.
The Great Refractor, Nickel and Shane axes are checked against the
observatory's telescope positions. The Shane dome measures 29.65 m across
and 28.92 m high above grade. The engineering sheet gives 29.41 and
28.96 m respectively.
[Instrument positions](https://www.ucolick.org/~sla/mtham/gpos.html)
and [120-inch telescope specifications](https://mthamilton.ucolick.org/techdocs/techref/Shane/120-inch_dimensions_specs.pdf)

### Mount Umunhum tower

The 2020 Santa Clara lidar separates the concrete roof slab from the
central antenna pedestal. The slab is 25.97 m above local grade and the
pedestal rises another 0.89 m. The original structural drawings give an
85 ft tower and a 39 in pedestal above the structural slab. Each face has
three structural bays with 30 in pilasters projecting 8 in.
[Midpeninsula Regional Open Space District structural assessment, pp. 22–23](https://www.openspace.org/sites/default/files/20200212_RadarTowerWJE_Contract%20Amendment_R-20-19.pdf)

### Hoover Tower and the Stanford linear accelerator

The surveyor follows the mapped footprint of each tier of Hoover
Tower. Returns on the eight faces of the belfry show a continuous
opening from 61 to 67 m above ground. The measured jambs give a
representative clear span of 1.58 m. Above it, metre-high slices
supply the radius of the dome and lantern. The April 2020 lidar measures 84.86 m from the surrounding
ground to the finial. Stanford gives 285 ft (86.87 m). The crown is
2.7 m from FAA monument 06-000412, whose horizontal accuracy is 100 ft.
The FAA lists the lighting as type unknown and the regional obstruction
lights use the measured cap. The landmark owns the building and its eight
mapped parts.
[University Architect's description and photograph](https://architectplanning.stanford.edu/hoover-tower),
[Stanford night photographs](https://arts.stanford.edu/artwork/hoover-tower-day-and-night/).

At SLAC the building visible from the air is the sheet-metal Klystron
Gallery. The mapped exterior runs 3,073.07 m along the ridge. SLAC
Metrology gives 3,073.72 m. The same county lidar measures the roof in
184 of 205 fifteen-metre stations. The model interpolates two internal
gaps. At the western end it extends the last measured section along
the published 0.5% grade. The mapped service alcoves widen the roof
locally. The delivered ends differ in elevation by 15.39 m.
[SLAC's length measurement](https://ahro.slac.stanford.edu/resources/slac-history/history-bits),
[SLAC physical plant, chapter 27](https://ahro.slac.stanford.edu/sites/default/files/2024-08/Chapter_27.pdf),
[SLAC archival aerial photograph](https://ahro.slac.stanford.edu/resources/images).

### Hangar One at Moffett Field

Two tiles of the September 2025 Bay–Delta survey cover the hangar and
both doors. In four-metre strips along the mapped footprint the surveyor
takes the median ground elevation and the 97th percentile of classified
roof returns. Some points on the metal skin were classified as wire,
tower or unclassified. Their continuous roof profile inside the footprint
supplies the parts that the building class misses. The middle third
supplies a cross-section. The hall generator scales this section to the footprint width and roof height at
each station. It retains the stations needed for each level's tolerance.

The mapped outline is 348.47 by 92.87 m including the ends. The measured
exterior rise is 63.70 m. NASA Ames gives 211 ft (64.31 m) above the
plaza. The engineering record gives 1,133 by 308 ft (345.34 by 93.88 m)
in plan and 198 ft (60.35 m) to the ridgebeam. NASA dates completion of
the restoration to December 2025.
[NASA Ames exterior height](https://www.nasa.gov/wp-content/uploads/2024/04/environmental-resources-document.pdf),
[Engineering record](https://historicproperties.arc.nasa.gov/downloads/hangar1_haer_ca335.pdf),
[catalogued position](https://www.loc.gov/pictures/item/ca3437/),
[NASA restoration photographs](https://www.nasa.gov/centers-and-facilities/ames/hangar-one-restoration-project/).

### Coit Tower

The Bay-Delta lidar captures the two open galleries separately. In each
half-metre slice the surveyor measures how the returns cluster around eight
piers. The clear chord and the thickness of each gallery wall come from that
slice. A robust fit to the median radius of successive metre-high sections
gives the taper. The repeated variation in radius gives the depth and phase of
the 24 flutes described in the National Register nomination. The mapped base,
shaft and four base parts belong to the landmark. The other buildings on
Telegraph Hill come from the regional building tiles.
[National Register nomination](https://npgallery.nps.gov/NRHP/GetAsset/5b02a09a-bc9f-404c-b635-da88f5a1cd8b),
[city height](https://sfrecpark.org/m/newsflash/Archive/Item/539?arcId=520),
[preservation report](https://commissions.sfplanning.org/hpcpackets/2017-015688FED.pdf),
[exterior photograph](https://www.loc.gov/item/2011632122/).

### Sutro Tower

The 2010 Golden Gate lidar covers this hill beyond the 2025 Bay–Delta scan.
The surveyor reads one 65 MB tile, converts its NAD83(NSRS2007) horizontal
coordinates with NADCON5 and its NAVD88 elevations with GEOID18, then fits
the exterior in a WGS 84 tangent plane. Three separate clusters of high
returns locate the antenna tips. The five concentrations of returns across the
legs locate the platforms 56.6, 116.6, 169.6, 198.6 and 232.6 m above the
mean foot. The highest tip is 297.71 m above the feet. The owner gives
977 ft (297.79 m). The relation for the tower, its outline and its parts
supply the ownership file and the mapped leg colours. [Owner's dimensions
and photographs](https://www.sutrotower.com/about).

The regional obstacle set places the 18 installed lights for FAA record
06-000120. Three medium-intensity lights at the tips and nine high-intensity
lights on the legs flash white by day and red at night. Six steady red lights
mark the upper platform extensions at night. The installation uses the
regional layer's day and night photometry and clock.
[Operator's Winter 2021 report](https://www.sutrotower.com/s/Winter-2021-Sutro-Tower-newsletter.pdf).

### KGO towers

At the east approach to the Dumbarton Bridge, three self-supporting
triangular masts stand in the salt ponds. The existing regional FAA
obstacle layer already supplied two red lights per mast. The survey
now places those same fixtures at the measured top and halfway up.

`//assets/landmarks:kgo_survey` uses the three KGO nodes in the bridge's
OpenStreetMap extract to select tower returns (LAS class 15) in two
tiles of the 2025 NOAA survey. The surveyor converts the points from
NAD83(2011) and NAVD88 using GEOID18, measures two triangular sections,
and takes the highest tower return and median nearby ground return.
The mast description is shared by the survey and obstruction-light tools. Only
`//modeller:modeller_masts` links the lattice generator in `//landmark/mast`.
It uses the standalone mesh format and baker in `//landmark/format`.
`lattice_masts` builds the legs, cross-bracing, seven alternating paint
bands and pedestals. The coarse mesh retains the legs and pedestals.
South to north, the measured heights above ground are 95.47, 95.39
and 95.23 m. The gallery scene is `kgo-towers`. The independent site
description gives 315 ft (96.01 m) for each tower. [Site visit and photographs](https://www.fybush.com/sites/2005/site-051014.html).

### San Francisco–Oakland Bay Bridge

The existing regional tiles carry both roadways. The western upper slab
uses the median laser return in five-metre stations. The lower slab follows
7.83 m below. OPAC's dimensioned cross section puts the upper floor beams
1.66 m below their pavement and the lower beams 2.12 m below theirs.
That leaves 6.17 m of open space above the lower roadway. At the western
tunnel mouth the upper floor meets the surveyed pavement under the hill.
The 2010 Golden Gate survey covers the outer parts of the western crossing
and the two Yerba Buena Island portals. The surveyor converts its stated
datums with GEOID18 and NADCON5. The 2025 Bay–Delta survey stops short of
all five towers. [OPAC elevation, typical tower and section](https://www.opacengineers.com/features/SFO-WBCseismic).

The four western towers stand at their OpenStreetMap footprints. Both outer
pier caps and W2's crown come from the laser. W6's crown takes W2's rise.
The Historic American Engineering Record gives 458 ft for the outer towers
and 502 ft for the inner towers. The build adds that 44 ft difference at
W3 and W5. Both main parabolas fit the observed cable returns subject to
their two saddle elevations. Each inner side cable terminates at its own
face of W4. Its concrete base follows the mapped rectangle and its two
steel hoods flank the open roadways. The hoods are 170 ft long. The
65 measured roadway heads establish the approximately 46 m pitch in each
row. The build fills 53 missing stations between them.
[HAER CA-32, pp. 18–24](https://tile.loc.gov/storage-services/master/pnp/habshaer/ca/ca1300/ca1352/data/ca1352data.pdf)
and [the anchorage hood drawing](https://www.loc.gov/pictures/item/ca1352.photos.192976p/).

The 160 m modern east tower is a four-shaft pylon. A single cable starts
in one east deck anchorage, crosses its saddle, turns around the west bent,
crosses the other saddle and finishes in the other east anchorage.
The main and back spans are 385 m and 180 m. The hangers splay to the outer
girders every 10 m. The regional bridge builder and suspension generator
read the same longitudinal section, converted from mean sea level using
EGM2008. The two carriageways differ in elevation by 0.84 m at the tower.
Caltrans counts 400 lights on the main cable. Both crossings' build-time
`*.structures.json` summaries identify the source of each tower height.
Build `//assets/landmarks:bay_structures` to read them.
[As-built elevation and plan, figure 1.1-2](https://files.mtc.ca.gov/library/pub/28860.pdf),
[design sections, figures 13–17](https://files.mtc.ca.gov/library/pub/non/5254.pdf)
and [Caltrans lighting fact sheet](https://mtc.ca.gov/sites/default/files/SFOBB_lighting_fact_sheet.pdf).

The regional FAA set places red beacons on W2, W3 and W5. Their mapped
footprints fall within the records' 100 ft horizontal accuracy. The FAA gives
W2 the same 520 ft elevation as the two inner towers. Its laser crown is
16 m lower, so that beacon follows the crown. W6's record is unlit.
On the east crossing the 536 ft obstacle matches the new tower. The
317 ft record lies over the north carriageway and is represented by one
beacon on the nearby cable. This assignment is inferred from position
and height. Three old obstacle coordinates follow the removed cantilever
alignment. The gallery's `downtown-san-francisco` scene shows both west
suspensions with Salesforce Tower beyond.
[Caltrans account of the original span's removal](https://dot.ca.gov/news-releases/news-release-2018-067).

### Richmond–San Rafael Bridge

The 2025 National Bridge Inventory identifies structure 28 0100 as a steel
through truss with six main spans. Caltrans describes each cantilever as
a 1,070 ft channel span between two 535 ft anchor arms. Fourteen, ten and
twelve 289 ft connecting bays stand alongside and between them. The two
36 ft roadways use the regional decks. The truss modeller places the
two side frames, their Warren diagonals and the overhead cross frames
from a pair of chord positions at each panel station. At the far level
only the main steel outline remains.
[Caltrans engineering description and photograph, pp. 56–57](https://dot.ca.gov/-/media/dot-media/programs/engineering/documents/bridge-design-practices/202210bdpchapter202seismicdesignofsteelbridgesa11y.pdf)
and [toll authority elevation, p. 50](https://files.mtc.ca.gov/library/pub/25020_2006_10.pdf).

The 2010 Golden Gate survey gives the western high steel and its offset
from the mapped carriageways. The 2025 Bay-Delta survey measures the
Richmond approach. The western channel is registered to the Coast Guard
RACON and the laser crest at its eastern pier. The clearance is 185 ft
over 1,000 ft in the western channel and 135 ft over 970 ft in the
eastern one, relative to local mean high water. The Richmond tide gauge
places that surface at 1.661 m NAVD88. The build uses GEOID18, NADCON5
for the older flight, and WGS 84 ellipsoidal heights for both decks.
[NOAA Coast Pilot 7, chapter 7](https://nauticalcharts.noaa.gov/publications/coast-pilot/files/cp7/CPB7_WEB.pdf)
and [Richmond tidal datums](https://api.tidesandcurrents.noaa.gov/mdapi/prod/webapi/stations/9414863/datums.json?units=metric).

### Golden Gate Bridge

The two carriageways use one surface measured from the May 2010 Golden
Gate lidar. Five-metre bins through the roadway give its median height.
Four bins under tower struts fail the neighbouring roadway grade check.
The deck interpolates between the adjoining measurements. The surveyor
converts NSRS2007 horizontal coordinates with NADCON5 and NAVD88 heights
with GEOID18 before placing the structure in WGS 84.

The regional bridge generator reads the map’s cable-supported deck
outlines, carriageway tags, mapped supports and the inventory’s design.
Published side spans delimit the suspended intervals where an outline
also includes approach viaducts. It places only located supports in
those intervals. Other structures retain the inventory span count or
the existing spacing rule. Both carriageways of the Golden Gate use
the same longitudinal laser profile.

The suspension generator projects the building parts mapped on each
pylon into the bridge frame. Their widths, setbacks and crossbeam
elevations give the portal openings. The cable saddle stands 500 ft
above the surveyed road. Two 36⅜-inch cables pass over the towers;
the parabolic centre section sags 144 m. Hangers follow the 50-foot
panels at close range. The offshore levels simplify the cable curves
to their geometric tolerance and the farthest merges each tower leg.
The Bridge District lists 128 roadway lamps; the FAA lists both towers
as red-lit obstacles. [District dimensions](https://www.goldengate.org/bridge/history-research/statistics-data/design-construction-stats/),
[District lighting and paint](https://www.goldengate.org/bridge/history-research/bridge-features/color-art-deco-styling/)
and [Caltrans historic resources survey](https://www.goldengate.org/assets/1/6/suicide-deterrent-historic-resources-evaluation-report.pdf).

### Radome geometry

The `radome` build rule makes a white spherical cap on a cylindrical
pedestal. A description supplies the shell's outside diameter and height
above its mounting ring, the pedestal height in metres, and the ground
point in the survey's local frame. The modeller derives the joint radius
from the sphere, subdivides geodesic faces to each level's tolerance and
bakes the result in the ordinary landmark format.

The dimensional test uses the published S57-73 replacement specification
and a synthetic pedestal. It checks the computed mounting diameter against
the separately specified base diameter.
[Exterior dimensions, Annex B](https://buyandsell.gc.ca/cds/public/2022/01/18/0afb1f5e22b745f4a0dd9184055b72d8/radome_buy_sell_fr.pdf#page=30).

### Palace of Fine Arts

Two September 2025 Bay–Delta lidar tiles cover the Palace. The survey
measures the dome in metre-wide radial bands and finds the eight pier
stations in a horizontal slice of the classified building returns. The
openings spring as semicircular arches between those piers. Raised planter
boxes locate groups of shafts along the mapped colonnades. A separate
landmark entry instances one shaft mesh 80 times, 24 around the rotunda
and 56 under the flanking colonnades and pylons. The floor-to-cap height
is 48.94 m against the National Register’s 162 ft (49.38 m). The circle
through the pier stations is 47.51 m across, compared with 160 ft
(48.77 m) for the whole rotunda. The dome shell itself is 33.20 m across.
The exhibition hall follows its crescent-shaped footprint. The higher strip
of its roof is traced from the returns in four-metre bands. The landmark
claims the three rotunda ways, the four colonnade and pylon ways and the
exhibition hall. The adjacent buildings stay in the regional building tiles.

The lagoon is OpenStreetMap water relation 7471537. The regional terrain
already carries its water mask, shore and islands. The landmark adds no
second water surface. The test checks points in the lagoon and on the dry
rotunda peninsula as well as the independent dimensions and catalog position.

[National Register nomination, section 7](https://npgallery.nps.gov/GetAsset/51817f34-fdb5-4b0f-b8cd-f7561356cc1e),
[Historic American Buildings Survey CA-1909](https://www.loc.gov/pictures/item/ca0686/),
[footlighting described by Architectural Lighting](https://www.usmodernist.org/AL/AL-1991-04.pdf).

### Alcatraz

The 2010 Golden Gate survey covers the crest and both towers in tile 0986.
NADCON5 converts its NAD 83(NSRS2007) horizontal coordinates to NAD 83(2011).
GEOID18 converts NAVD 88 heights to ellipsoidal heights before the transformation
to WGS 84. The hall survey measures the mapped cellhouse and the remaining
walls of the warden’s house. The buildings layer supplies the dining hall,
administration block and buildings along the dock, including Building 64 and
the powerhouse.

The tower survey uses the mapped outlines to find the two caps. The tank
roof is 8.7 m from its mapped centre. Levels of concentrated lidar returns
locate the tank walkway, cross ties, roof and the lighthouse gallery and
lantern. The towers rise 30.8 and 27.7 m respectively above the surrounding
ground returns. The National Park Service describes the water tower as
94 feet (28.7 m) tall and the lighthouse as 95 feet (29.0 m). The survey
measures local ground to cap and does not resolve the foundations or finial.
The tank holds 250,000 US gallons. The landmark owns the four mapped
structures through its two build-time ownership files.
[Water tower](https://www.nps.gov/places/000/alcatraz-water-tower.htm),
[lighthouse](https://www.nps.gov/places/000/alcatraz-lighthouse.htm),
[water tank rehabilitation](https://www.nps.gov/alca/learn/historyculture/alcatraz-water-tower.htm).

Alcatraz Light (LLNR 4315) stands between the surveyed gallery and the cap.
A white flash repeats every five seconds. The lights model converts its
20-nautical-mile nominal range to effective intensity using Allard’s law.
[US Coast Guard Light List, volume VI](https://navcen.uscg.gov/sites/default/files/pdf/lightLists/LightList_V6_2025.pdf#page=29),
[IALA R0202](https://www.iala.int/product/r0202/).

### Port of Oakland

The lidar of the Bay–Delta Estuary places the ship-to-shore cranes on six
straight quay faces mapped in OpenStreetMap. The 35 mapped crane nodes
record earlier positions. The surveyor reads 23 checksum-pinned NOAA tiles
along both harbours. It converts the NAVD 88 heights with GEOID18 and the
NAD 83(2011) coordinates to WGS 84. Ground returns give the working height
of each wharf. Above it, 1.5 m cells of class 15 follow the steel. Clusters
along the rails identify portals, including adjacent machines parked
together. Horizontal and vertical sections through the steel give the
runway height, rail spacing, back reach and boom tip. The Port's published
100-foot rail gauge sets the search width. One shared frame and one shared
box section make the fleet. Each level carries the placement transforms in
its own compressed mesh. The scene tree culls the group by the bounds of
all its placements. The wharves have their own concrete surface down to
EGM2008 mean sea level. [Port drawings and berth photographs, figures 5 and 8](https://www.portofoakland.com/wp-content/uploads/2024/12/Narrative_PortOakland_PIDP_20240510.pdf).

Oakland's white crane coats follow the Port's berth photographs.
At Pier 80 the survey distinguishes the light and dark machines. Both
coats use estimated reflectances and gloss. The shared frame and boom
placements carry the finish once per mesh, independent of the number of
cranes. The transit sheds take the surveyed hall's sheet or membrane
finish. The cellhouse on Alcatraz and SLAC's Klystron Gallery also use
the hall generator, respectively dark membrane and grey painted sheets,
with estimated reflectances.

### Pier 80

Four tiles from the 31 August 2025 Bay–Delta lidar cover the terminal on
Islais Creek. OpenStreetMap supplies the transit-shed and staging-yard
footprints and the quay edges. The paver carries the apron onto the
terrain with the same polygon tables as airport paving. The hall
generator extrudes the two-metre median roof sections of sheds A and D.

Four raised jibs are visible in the survey, two along each long berth.
The Coast Pilot also lists four travelling container cranes. The Port
publishes a 130-foot outreach and 102-foot clear lift for the pair of
Hyundai/Pacecos, and a 115-foot outreach and 92-foot clear lift for a
Paceco. The port surveyor samples each crane separately in a frame along
the quay, measuring its portal, jib tip, machinery deck and backreach
from the returns. The gantry crate uses the published reach to place
the jib hinge and keeps a single jib, portal and runway at its far level.
[Port specifications](https://www.sfport.com/maritime/cargo-shipping)
and [NOAA Coast Pilot 7, chapter 7](https://nauticalcharts.noaa.gov/publications/coast-pilot/files/cp7/CPB7_C07_WEB.pdf).

### Cow Palace

The 2025 Bay–Delta lidar stops short of the arena. Two Golden Gate
tiles from May 2010 cover its OpenStreetMap footprint. The hall
surveyor takes the horizontal coordinates from NAD83(NSRS2007) to
NAD83(2011) using the NADCON5 biquadratic grid. GEOID18 at the
corrected position takes NAVD88 heights to the 2011 ellipsoid before
the surveyor transforms the returns to WGS 84.

The highest one percent of roof returns give the ridge axis. Two-metre
strips across the middle of the ridge measure the roof section, using
the median height in each strip. The two steepest steps away from the
ridge locate the exhibition halls. In each hall the median of the
strips' first and 99th percentile end positions above half the local
roof rise gives its length, excluding the lower entrance.
The modeller extrudes each section and retains the measured points
needed to keep the vertical chord error within the level's tolerance.
[NOAA Golden Gate lidar](https://www.fisheries.noaa.gov/inport/item/49640).

### Transamerica Pyramid

One 81,663,866-byte tile from the September 2025 Bay–Delta survey covers
600 Montgomery Street. The roof centre is the median position of returns
in the last metre below the cap. In 5 m elevation bands the median distance
to the four faces measures the square envelope, on axes taken from the
mapped shafts. The east and west shafts have separate measured end walls.
The most populated half-metre elevation bin in each of two strips across
each roof gives its outward slope. This avoids isolated lidar returns above
the roof. The regional buildings read the landmark's seven owned map ways.

The cap rises 259.73 m above the surrounding street. The Council on Tall
Buildings and Urban Habitat gives 260 m to the architectural top and 195 m
to the highest occupied floor. The upper 212 ft (64.62 m) are the aluminium
spire. It has the soft interior light of the 2024 installation. FAA obstacle
06-000928 supplies the red obstruction lights; the measured cap places them.
[Building heights](https://www.skyscrapercenter.com/building/transamerica-pyramid/772),
[spire dimension](https://ntrs.nasa.gov/api/citations/19730005703/downloads/19730005703.pdf),
[lighting designer](https://www.lightstyleus.com/transamerica).

### Salesforce Tower

The September 2025 Bay–Delta lidar covers the Financial District. The
61,731,666-byte tile over 415 Mission Street supplies the returns inside
OpenStreetMap way 431972186. The surveyor measures the ground from ground
returns around the building and the crown from the 99.9th percentile of
the other returns inside it. Their separation is 326.68 m. The architect
gives 1,070 ft (326.14 m), also the height of FAA obstacle 06-038966.
[Pelli Clarke & Partners, photographs and dimensions](https://pcparch.com/work/salesforce-tower).

The high-rise generator samples the tower in 8 m elevation bands and 32
directions. The 90th percentile of radial distances in each bin traces
the facade. A missing bearing takes its nearest measurement in height.
At coarser tolerances fewer directions and elevations describe the same
taper. The gallery views downtown from the bay. The artist gives a 150 ft (45.72 m) illuminated crown. The model draws
that band separately from the shaft and uses the region's FAA obstruction
light record. [Jim Campbell, *Day for Night*](https://www.jimcampbell.tv/portfolio/day-for-night).

### Apple Park

The coastal survey stops before Cupertino. Four April 2020 Santa Clara
County tiles (357.7 MB) supply both buildings and the trees inside the
ring. The surveyor reads their NAD83(2011) / UTM 10N positions and
NAVD88 heights through the existing GEOID18 conversion. Connected
building returns measure the main ring. The contractor left the theater
roof unclassified, so the surveyor follows its continuous elevated
surface from a roof seed. A radial section at two-metre spacing
measures the main roof. Ground returns give the base elevations.
[NOAA survey](https://www.fisheries.noaa.gov/inport/item/64802).

The ring measures 474.1 m across, the inner opening 343.6 m, and the
theater roof 46.1 m. The generator turns a section about a vertical
axis, selecting the number of chords from each level's tolerance.
The theater's supporting glazing takes its dimensions from its
engineers. The ring’s glazing follows the arc of each facade using the
engineer’s 14 m by 3.2 m panels. The theater’s 44 panes rise the full
7 m, with 30 mm joints. Ring joint widths and the interior brightness are
estimates. The same pane mask controls the glass by day and its light at
night. [Ring facade engineer](https://www.eocengineers.com/projects/apple-campus/),
[theater facade contractor](https://www.frener-reifer.com/references/steve-jobs-theater/).
The daylight gallery view shows both buildings. A separate night render checked the glazing.
[Theater engineering](https://www.eocengineers.com/projects/steve-jobs-theater-293/).

### Airports

    bazelisk build //assets/airports:kpao_airport    # Palo Alto's airport as measured, JSON
    bazelisk build //assets/airports:kpao_plan       # the description with the rules' numbers, JSON
    bazelisk build //assets/airports:kpao            # what the page loads of it
    bazelisk build //assets/airports:kpao_lidar      # the survey's returns over it as pictures
    bazelisk test //assets/airports/...

An airport is the second kind of landmark, made by the same four steps
from a description that fits any airport: runways with their ends,
widths, thresholds, surfaces and kinds of marking; the paved area;
taxiways with their lines, names and widths; aprons; buildings with
outlines, heights and roofs; the fixed objects; every light a source
names. Palo Alto's (KPAO), where flights start, is the first.

**From the record alone.** Where there is no survey of an airport,
it is drawn from the record alone (`surveyor record-airport`,
`record_only_airport` in `assets/airports/defs.bzl`): its runways as
published, each paved one's pavement the rectangle of its ends and
width, the lights the record names on its runways, placed by the
rules, and the same rules' paint from the record's marking codes:
plain pavement before a displaced threshold, then the threshold bar,
stripes, number, centreline and aiming points as the code asks. No
taxiway, apron, building, blast pad or arrows before a displaced
threshold: the record has none of them. Its `airport.json` names no
map and no lidar. One list, `assets/airports/airports.bzl`, has every
airport drawn in the Bay Area: one with a survey is measured, one
without is from its record, so giving an airport a survey there takes
it off the record-only ones in the same change; the landmark index
takes the same list. `//assets/airports:record_only_test` holds every
record-only runway's ends and width to the index of airports, and the
list to the index's airports in the `bay_area` terrain: 30, all with a
paved runway, 27 of them record-only. Their pavement is 10.6 MB over
all levels, from 0.9 MB for Oakland's finest to 10 kB for Half Moon
Bay's coarsest, fetched as for any airport; their lights 1 MB of the
landmarks' lights. Each takes 1 to 7 s to make. Drawn, each is one
draw a chunk, two for most, at its coarsest level wherever it is in
view: the gallery's scenes draw 3 to 68 more, `tahoe-dawn` 153 where
it drew 85, and up to 31,000 more triangles of pavement and 8,000 of
lights. `khaf-short-final-30` is one of them from short final.

**Four sources.** The three the bridge has, and one more:

| Source | What it gives for an airport | What it does not |
|---|---|---|
| FAA NASR airport data (`faa_nasr`): cycle 2026-11-26, 8.5 MB, public domain | each runway's ends to a ten-thousandth of an arc-second and a tenth of a foot, length, width, surface, the kind of markings at each end, displaced thresholds, the kinds of lights, the glide slope indicators' angles and crossing heights, that there is a tower, a beacon and its colours, a wind cone, a segmented circle | any taxiway, apron or building; where any light, the beacon, the wind cone or the circle is |
| Lidar (`noaa_lidar`): six tiles of the 2025 survey, 198 MB, and one of 2010, 21 MB | where the pavement is, to a quarter of a metre; the runway's heights; paint, as stronger returns; buildings as a class of their own, so their heights and roofs; anything standing, to centimetres | asphalt from concrete; white from yellow; what is under a parked aircraft; anything not there on the day |
| OpenStreetMap (`openstreetmap`) | taxiway and taxilane centrelines with their names, the apron, holding positions, 58 tie-downs, building outlines and what they are, fences, the beacon, two wind cones | widths, heights (the hangars' are all tagged 2.9 m; they are 4 to 9), markings, lights |

The FAA publishes a cycle every 28 days. A cycle's files do not change
and stay at their addresses for years, not for good:
`third_party/faa_nasr/MODULE.bazel` has what was checked and what to do
when a pin's file is gone. Its positions are NAD 83 and its elevations
NAVD 88; the surveyor takes them to WGS 84 with GEOID18, as it does the
lidar.

**The build** (`landmark/defs.bzl`):

| Rule | From | Makes |
|---|---|---|
| `faa_airport` | a cycle's tables, an identifier | `<name>.faa.json`: the airport's record, decoded (`landmark/src/faa.rs`) |
| `airport` | a record, an `osm_extract`, lidar, GEOID18 | `<name>.airport.json`: the airport as measured (`landmark/src/airport.rs`) |
| `airport_heights` | an airport, another survey's lidar | `<name>.heights.json`: its runways' heights in that survey |
| `lidar_pictures` | lidar, a place | three PNGs to look at: intensity, heights, classes |
| `aerodrome` | an airport | `<name>.plan.json`; `<name>.pavement.json`, the pavement and its paint, for the paver; `<name>.<level>.lmk`, what stands on it; `<name>.runways.json`, where flights start; `<name>.landmark.json` |

**Measuring an airport** (`surveyor/src/airport.rs`). Everything is
worked out in a *plan*: the airport's own flat coordinates, east and
north of the point of the ellipsoid under its reference point. A plan is
an exact rotation of the earth-centred axes (`landmark/src/plan.rs`),
not a map projection, so nothing is lost going there and back. The
lidar's returns, 23.7 million of them, are sorted into cells of half a
metre.

- *Pavement* sends back less of the near-infrared pulse than grass. The
  runway says how much less here: the dividing intensity is set between
  that of the runway beside its centreline and that of the ground 15 to
  30 m outside its edges. Gaps under paint are closed, and a hole
  under something that stood on the pavement when the lidar flew and
  is not a mapped building: up to 2,500 m², an A380 seen from above
  with the closing's edge, where the survey classes half its cells as
  building (it has no class for an aircraft) or sees the ground in
  fewer than four in ten. A mapped building bounds a hole as the
  pavement does, so an aircraft at a pier is a hole of its own. In a
  hole of any size, a group of building returns that no mapped building
  holds and that is smaller than an A380, with the closing's edge, is
  paved too: an aircraft whose hole runs on into a stand's bright
  concrete (San Francisco's gates, 25,700 m² of them). A larger group
  is left, its ground not known to be paved: San Francisco's Terminal
  1 Boarding Area B, gates B4 to B13, which the map has the apron,
  jet bridges and shops of but no building outline, is drawn as grass
  with its jet bridges until the map has it. What
  hangs on by a neck under 3 m is cut off, and what is joined to a
  runway is the airport's pavement: at Palo Alto one area of 17
  hectares with 48 holes in it, the grass between the taxiways and the
  hangars; its parked light aircraft, 30 to 155 m² each, are paved
  over. Its outline is traced to a quarter of a metre.
- *The runway* is sectioned every 5 m along the line between the
  published ends: the pavement's edges, the ground's height, paint on
  the line, bars of paint across it, paint along the edges.
- *Buildings* are the map's outlines; the lidar's returns classified as
  building inside each give the eave, the top and the roof's shape, by
  fitting a level roof, a sloping one, a gable and an arch and keeping
  the one that fits, or none, in which case the heights themselves are
  kept in 2 m squares, and the generator draws the outline up to their
  ninth decile with a level roof.

**What the sources pin down for Palo Alto, and how they agree**
(`//assets/airports:kpao_test`):

| | Sources | |
|---|---|---|
| Runway length | record: 2,441 ft, 744.02 m; its ends as converted: the same to 0.2 m | |
| Runway width | record: 70 ft, 21.34 m; lidar: 21.25 m, its middle 0.25 m off the published line | a cell of the grid |
| Runway ends | the lidar has a white bar across each threshold, 10 ft wide; their middles are 1.0 and 2.0 m inside the published ends, where the standard puts them at 1.5 | a metre |
| Runway heights | published ends against the lidar's surface: 1 cm and 8 cm | the record is in tenths of a foot |
| The same in the 2010 survey | 149 sections: 5 cm lower in 2025 on average, 11 cm at worst | two surveys, fifteen years |
| The runway's shape | lidar: its middle is half a metre below its ends | fill on bay mud; nothing published says so |
| Map against record | the mapped runway's ends are 5 and 3 m from the surveyed ones, its width 21 m | traced from imagery |
| Markings | record: 13 is marked as a visual runway, 31 as a non-precision one. The lidar's picture has exactly that: four threshold stripes at 31 only, chevrons on both blast pads, no side stripes | |
| Taxiways | map: 8 taxiways, 35 taxilanes; lidar: the parallel taxiway is 10 m wide; 93% of the mapped lines' points are on the lidar's pavement | the map is a metre or two off |
| Buildings | 18 in the mapped outline of the airport, all found in the lidar within 2.5 m; nine hangars, seven with gabled roofs; the tower 13 m | |
| Beacon, wind cones | map: where; lidar: 20 m, 9 m and 6 m tall; record: white and green, lighted cone | |
| Segmented circle | record: there is one | nobody says where: not made |
| Terrain | 3DEP's 10 m ground, which is what is drawn, is within 0.5 m of the lidar's runway all along it and has its sag | |

**Pavement as a mesh.** An airport's pavement and paint are meshes laid
on the ground the page draws, content of the airport's landmark: fetched
with its levels, culled chunk by chunk and each chunk's level chosen
by the same projected error at its own nearest point
(`landmark/src/paving.rs`, which has the file; the page,
`render/shaders/pavement.wgsl`). Palo Alto's and San Carlos's are, and
Pier 80's apron (`paved`, `landmark/defs.bzl`, lays any landmark's
`pavement.json` so). The tiles of roads held pavement as outlines the
terrain's shader drew until 2026-11-29; they hold roads alone now. The generator
describes the pavement as flat shapes in the airport's plan
(`<name>.pavement.json`, `landmark/src/pavement.rs`), areas of asphalt or
concrete with holes and convex quadrilaterals of paint, and the build
lays them on the ground:

- *On the ground.* The terrain is drawn as two triangles a cell of its
  finest tile, split from south-west to north-east, or of a coarser
  tile or every few samples of one: always triangles on one lattice of
  lines. The finest level of the pavement is cut along that lattice and
  its corners are at the finest ground's height: it is the finest
  ground drawn, to a tenth of a millimetre, and the wheels stand on it
  (`terrain::Surface`). A coarser level is cut along every 2nd, 4th,
  ... line, the coarsest whose triangles keep within half its tolerance
  of the finest ground once each corner is lifted so that nothing is
  below it: it floats a fraction of a pixel where it is drawn and never
  sinks. `//assets/airports:kpao_paving_test` holds both.
- *Over the terrain drawn.* The terrain drawn may be a coarser level,
  or every few samples of the finest, within a pixel of height of it
  (Terrain in the simulator): under Palo Alto's pavement the coarser
  levels stand up to 0.97 m above the finest, 0.013 to 0.105 pixels
  where they are drawn. So the pavement is drawn just after the
  terrain, tested against the terrain's depth through a window: its
  depth, worked out fragment by fragment, is that of a point brought
  towards the camera, along the line
  of sight, by as far as two pixels of height come to along it, held to
  a quarter of the distance where the line grazes the ground. It writes
  no depth, so the aircraft, the landmarks and the lights, drawn after
  it, are tested against the terrain as before: nothing standing on the
  pavement is hidden by it, nor floats over it. The quarter is safe
  because it only narrows the window: below the angle where it holds
  (0.3 degrees on a picture 720 pixels tall), terrain standing more
  than a quarter of the camera's height above the pavement would show
  through it, and there is none on a graded airport.
- *Edges and paint.* An edge covers the share of the pixel a box filter
  says it does, as the roads' shader had it: each vertex carries its
  distances to the lines that bound it, the nearest side of an outline
  and the side facing it across the pavement (exact across a strip
  narrower than the pixel), a mark's four sides (exact across a stripe
  and along it). Each side of the outline has a fringe outside it whose
  outer corners are pushed out until they are a pixel across the side
  on the screen, so that the blur
  is drawn; the pavement's own triangles are never stretched. Where the
  outline crosses a line of the lattice, the point is worked out from
  the side as first given, whichever piece has it, and a corner of one
  triangle on another's side is mended: the pavement has no seam. Paint is blended over
  the pavement in the order it was laid, worn as one coat where marks
  overlap. Paint is only where there is pavement: a mark is clipped to
  the level's triangles of pavement, so a chevron the lidar has past the
  end of a pad, or a taxiway's line where the map has it and the lidar
  has grass, stops at the pavement's edge, which is then its edge, with
  no blur of its own. Pavement and paint write the scene's distance and its
  metered light blended by their cover, as their colour: the pavement
  is where the terrain is, so the haze, which is worked out at each
  vertex, and the clouds, which are composited by that distance, are as
  over the ground.
- *Levels.* The landmark's tolerances, 0.1 to 25.6 m. A level's outline
  is fitted within the larger of half its tolerance and what the survey
  knows of the edge, 0.75 m (a lidar cell of 0.5 m either way and the
  2025 survey's 0.22 m; `landmark_paving::fitted`): runs of the trace
  that stay within that are one side, and where two long runs meet their
  corner goes onto their least-squares lines. A straight edge is then
  one side through the middle of the cells' steps (at KSFO the finest
  level's sides went from 1.8 m at the median to several metres, and
  its mesh from 15.5 MB to 10.6 MB); Palo Alto's runway is 21.40 m wide
  of the record's 21.34, its edges 0.34 m from straight (root mean
  square), `kpao_paving_test`. From 6.4 m, parts narrower
  than the tolerance are left out (an opening of the outline), so far
  away a runway is a slab and a taxiway goes once it is thinner than a
  pixel; a mark is left out of the levels whose tolerance is longer
  than it. What a level leaves out is faded out in the level before as
  a pixel's footprint grows from half that tolerance to it, a function
  of the view alone. The lattice bounds a level's error in height and
  its straightened outline its error in plan, apart: a level that only
  the finest lattice holds is still cut from its own outline, and only
  one whose outline and marks are the finer level's too is that level
  and shares its file. Palo Alto: 41,677 triangles at 0.1 and 0.4 m,
  one file of 891 kB, 15,757 at 1.6 m (388 kB), 2,987 at 6.4 m (92 kB)
  and 1,685 at 25.6 m (45 kB), fringes included, paint cut along the
  pavement's triangles; San Carlos's files are 1,364, 538, 116 and
  34 kB. San Francisco: 720,172 at 0.1 and 0.4 m (15.6 MB), 493,744 at
  1.6 m (10.4 MB), 183,228 at 6.4 m (4.3 MB), 18,303 at 25.6 m (556 kB);
  its 0.1 m level is 401,519 triangles of pavement, 241,230 of fringe
  and 77,394 of paint. Palo Alto's at 25.6 m leaves out the taxiways, a
  fifth of the pavement. A taxiway is in every level whatever the map
  says of its width: the levels follow the surveyed pavement.
- *The far field* (`landmark_paving::far_field`, `<airport>.far` and
  `<airport>.far.pav`). Where a pixel's footprint along the view is
  long against the outline's sides, several fall in one pixel and the
  cover worked out from each alone is wrong: KSFO's far strips from a
  low eye drew as blocks. Each airport has a texture over its plan, 2 m
  a texel, of how much of each texel is paved, how much of that is
  concrete, and how much is painted white and yellow, counted from 8 by
  8 points a texel of the finest level's outlines and marks, with
  levels of detail the means of the four texels under them (its sides
  multiples of 256 texels, so that WebGPU's levels halve them exactly;
  9 levels, to 512 m), read anisotropically; and a mesh under it, the
  paved texels closed over the grass between strips and grown by 8 m,
  laid at 6.4 m. Its cover is the field's: the texture's mean holds the
  finest level's area to 0.2% and its paint to 1% (`kpao_paving_test`).
  The hand-over is per pixel (pavement.wgsl, `far_share`): the far mesh
  draws none of it while the footprint along the view is within four
  of the shortest sides the fit leaves (5 m), all of it from eight; and
  none while the footprint across it is within half a threshold stripe
  (5.75 ft), all from a whole one, so that what a pixel resolves across
  the view, a stripe or a runway's edge, is the mesh's, exact. A chunk of
  a level is left out where the far mesh draws all of it, and the far
  mesh is drawn only where some of it may, each judged at the chunk's
  nearest or farthest point. KSFO: the texture 2,304 by 2,048, 756 kB
  as served and 24 MB with its levels on the GPU; the mesh 17,945
  triangles, 339 kB. From `ksfo-final` at 1280 by 720 the pavement drew 365,084
  triangles and draws 159,650. `pavement=nofar` leaves it out.
- *Laid a level at a time.* Each level is a build step of its own
  (`modeller pave-level`, `landmark_paving::pave_level`), which reads
  the airport's pavement and the blocks of terrain it lies on alone
  (`terrain_blocks`); a last step decides which levels share a file and
  writes the files and the entry (`modeller pave-join`), the same files
  to the byte as laying every level in one step made. At San Francisco
  the levels take 12, 15, 12, 9 and 4 s, the last step 8, the airport's
  models 7: another airport's survey, or a change to the
  description that leaves the pavement as it is, lays none of it again.
  The airports from their records alone are laid by the same steps.
- *Chunks.* A level is cut into a chunk for each finest tile (`BLOCK`,
  `landmark/src/paving_file.rs`), 1.2 km at San Francisco, the same at
  every level, and the page draws each chunk in sight at the level its
  own nearest point asks for (`Landmarks::pavement`,
  `app/src/landmarks.rs`), whatever level the airport's buildings are
  drawn at; a block a coarse level leaves out is not drawn. Two chunks
  of different levels meet with outlines less than the coarser
  tolerance apart, under a pixel, and what the coarser one leaves out
  has faded out of the finer one by then. Until a chunk's level has
  arrived it is drawn at the nearest that has, a coarser one first.
  Chunks of 64 cells, 600 m, drew 499,510 triangles from San
  Francisco's 28R final where tiles draw 584,236, by an offline count
  of the files against the camera (one level for the airport drew
  720,143), but took 49 draws more, over the gallery's budget.
  Each square of 32 cells, the coarsest lattice's cell, is cut along
  the coarsest lattice that holds it, and every finer one, to half its
  level's tolerance (`paving::pave_levels`): the ground at San
  Francisco's pavement's edge steps a metre and more within a sample,
  along its seawalls and ramps, and with one lattice for a whole level
  the worst place decided it, the 6.4 m level 382,820 triangles on the
  carved ground; chunk by chunk, a chunk a tile of the finest terrain,
  130,232; square by square, 60,399. Squares of two lattices meet on
  the coarser one's lines, welded (`mended`). The
  bench counts the chunks and triangles of each airport's levels drawn
  (`perf::Counts::pavement`).
- *Night.* The street lights' pools and the land's light on the
  pavement are the terrain's, from the tile of roads under it. An
  airport's own lamps do not light its pavement, nor a bridge's its
  roadway: to be done for both together.

**The generators** (`landmark/src/aerodrome.rs`, which lists every rule
and its source). Markings are by FAA Advisory Circular 150/5340-1M: for
each runway end, by the record's code for it, the designator, the
centreline (120 ft stripes and 80 ft gaps, the remainder taken out about
the middle), threshold stripes by the runway's width, the threshold bar
where pavement lies before the threshold, chevrons on a blast pad, an
aiming point and side stripes where the category asks; a yellow line
along every mapped taxiway and a pattern A holding line across the
pavement at every mapped holding position, a foot wide because there is
a tower. Where the lidar has the paint, it is used: the chevrons before
runway 13 are where the lidar has them, 50 ft apart; those before 31
are by the rule, which says the same. Buildings stand on the mapped
outlines with the lidar's heights and roofs; hangars are taken to be
painted metal. What stands on the airport, as a landmark's mesh:

| Level | Tolerance | Triangles | File |
|---|---|---|---|
| 0 | 0.1 m | 7,164 | 36 kB |
| 1 | 0.4 m | 7,148 | 36 kB |
| 2 | 1.6 m | 3,872 | 20 kB |
| 3 | 6.4 m | 434 | 4 kB |
| 4 | 25.6 m | 347 | 3 kB |


**Where flights start.** `kpao.runways.json` has the record's runway
ends in WGS 84, and the page takes its start from it
(`session/src/airport.rs`): 30 m down runway 31. It has no height: an
aircraft stands on the terrain, and so does the pavement.
`//assets/airports:kpao_model_test` rolls a 172 the length of the
runway over the terrain as built, with the page's own frame step, and
holds every wheel to the pavement of the finest tile of roads there,
what the shader draws, all the way.

**Lights.** Every light the sources name is in the description with
its source (`lights`), and the plan places it by the FAA's circular
(Night, below): 28 edge lights, 14 threshold and end lights, two end
identifier lights and a two-box PAPI at each end, 26 blue taxiway edge
lights, the beacon. `kpao.lights.json` is what the page draws of them.

**San Francisco International (KSFO).** The four FAA runway records give
lengths of 7,650, 8,650, 11,870 and 11,381 feet. Each runway is 200 feet
wide. The mapped taxiways and aprons fill gaps in the lidar intensity
survey. The published 75-foot minimum supplies taxiway widths where no
measurement is available. The survey covers 235 million returns from 42
tiles of NOAA's 2025 Bay Area lidar. Terminal and hangar outlines come
from OpenStreetMap. The control tower shaft and cab have separate mapped
outlines and heights of 60 and 67.36 m above local ground.
[FAA airport diagram](https://aeronav.faa.gov/d-tpp/2612/00375AD.PDF).
[SFO Airport Development Plan, chapter 4](https://www.flysfo.com/sites/default/files/default/about/Chapter_4_Requirements_Draft_Final.pdf).

The fixed approach bars follow the FAA layouts for 28R (ALSF-2), 28L
(MALSR) and 19L (MALSF). The generator uses the existing white,
green and red runway fixtures at a constant height above the ellipsoid
on each approach. The light piers, sequenced flashers, touchdown-zone
and runway centreline fixtures, and the high-intensity beam patterns
remain simplified. [FAA Order JO 6850.2C, chapter 2](https://www.faa.gov/documentLibrary/media/Order/FAA_Order_6850.2C.pdf).

Its 1,259 lights drawn at night once covered the picture sixteen times
over from the 28R final, each light's glare drawn by a quad of its own.
The glare is now drawn once for the picture (render/src/glare.rs):

- *Two parts.* Within 10 pixels of a light, its own quad draws CIE 146's
  kernel less what the second part draws there. Beyond, every light
  not hidden is added, as a bilinear splat, to a target half the
  picture's size over a field half as wide and tall again, so that a
  light outside the picture veils it too; six passes halve it with the
  binomial filter of 8 a side; one pass sums the levels, read by a
  cubic B-spline, each by a weight fitted for the pixel's angle to the
  kernel, which the tone curve and the meter read. Its cost does not
  grow with the number of lights.
- *Splatted unexposed.* The splat is 16-bit floats, which blend: each
  light's illuminance at the eye times 16, which the sum takes back and
  exposes (lights.wgsl). Splatted exposed and scaled by 1/1024, a
  final's runway and city lights fell below the floats' range as the
  exposure went down, which the meter read as darker, which raised the
  exposure again: kpao-short-final-night's went round six values for
  good in the hybrid scene (2026-12-01). What falls below them now,
  under 4e-6 lx at the eye, falls below whatever the exposure. A still
  whose exposure takes more than `render::metering::STILL_STEPS` steps
  stops its page and says where it stands.
- *Held to the kernel* on the CPU, texel for texel as the shaders draw
  it (`glare::tests`): the levels' mean to 2.6% from 8 pixels to 120,
  a ring about any one light to 4.3%, any one pixel to 8.1%, as where a
  light falls on the levels' texels changes how they draw it; all of it
  within 160 pixels to 0.6%.
- *What differs from drawing a quad a light.* The veil is no longer cut
  where each light's fell to a hundredth of white, nor at 160 pixels,
  nor hidden by what is in front of its light's surroundings: the many
  faint veils of a city's lights add up, and a light a few metres from
  the eye veils the whole picture. The night scenes without a light
  near the eye are as they were, the mean within 0.11 levels
  (`kpao-final-night`, `downtown-san-francisco-night`, `bay-low-moon`);
  `kpao-runway-night`, its wing-tip lights a few metres away, is 9
  levels brighter, `kpao-short-final-night` 4 darker, its eye adapted
  to the veil across the ground, and `bay-moonlight` 3 darker.
- *Run only where it can be seen*: where the brightest light's glare at
  8 pixels is under a 4096th of the exposure's white, the passes are
  not run (`glare_drawn` in render/src/gpu.rs, `glare::drawn`), by day
  mostly. Each light's is bounded from above: its intensity in its
  mode over the square of its distance; through the haze at most as
  the thinnest air on the way lets through at the wavelength it hides
  least; through the clouds as the CPU's copy of their field has them
  between the eye and the light (`clouds::field::extinction`), less the
  marine layer, whose map the page holds, and the erosion of their
  edges. A light within 20 m of the eye, the aircraft's own from its
  cockpit or its chase camera, draws all its glare with its own quad, as
  far as 160 pixels, as every light once did (`glare::EYE`), and is left
  out of the pyramid: in the overcast over Palo Alto (`kpao-in-cloud`)
  its own lights are all that is seen, and the passes are not run.

`ksfo-final-night` is in the gallery. By day the final costs the RTX
3060 10.2 ms at 1280 by 720, the pavement 8.7% of the picture.

**How an airport is surveyed.** Each file of the survey is sorted into
the airport's grid of half-metre cells by a build step of its own
(`surveyor airport-tile`, `grid::Partial`), cached by itself: the file,
the airport's record and map, which its frame is made from, and GEOID18.
The survey (`surveyor airport`) adds the files' cells together. A cell's
sums are integers, heights in millimetres, so the sum does not depend on
the order or the grouping of the files: San Francisco's 42 tiles are 42
steps of up to 11 s and a merge of 19 s, where one step took 100 s. A
partial is of one airport's frame: another airport over the same tile
makes its own. The airport's pavement is laid on the ground by the
modeller (`landmark_paving`), its levels searched from the finest
lattice outwards: San Francisco's, 820,052 triangles at its finest,
take 202 CPU-seconds.

**San Carlos (KSQL).** Runway 12/30 measures 2,621 by 75 feet in the
FAA record. Nine tiles of NOAA's 2025 survey (347 MB) supply the
ground and roof heights. The map supplies eight apron outlines and
126 taxiway and taxilane ways. Where pale pavement and adjacent
ground have similar lidar intensity, the surveyor fills the mapped
aprons and taxiways using the county airport layout plan's 30-foot
taxiway width. Individual fillets and local changes of width are
approximations. The tower roof is 12.72 m above local ground.
[San Carlos Airport Land Use Compatibility Plan, airport layout drawing](https://ccag.ca.gov/wp-content/uploads/2026/01/SQL_FinalALUCP_Oct15_with-amendments.pdf).

The airport diagram places the rotating beacon beside the terminal.
The FAA obstacle record 06-028454 supplies its position and lidar
supplies its mounting height. Both approaches have a two-bar VASI,
represented by two light sources with the existing red/white optic.
The survey locates the runway, while FAA placement rules determine
the VASI bars, runway edge lights and runway end identifier lights.
[FAA airport diagram](https://aeronav.faa.gov/d-tpp/2612/09219ad.pdf).

**OpenStreetMap's licence.** OpenStreetMap is © OpenStreetMap
contributors and comes under the Open Database License 1.0. What that
asks of this repository, as its authors read it (this is not legal
advice):

- *Attribution.* Anything made from it and shown to anyone must say so,
  in a way that whoever sees it will notice: "© OpenStreetMap
  contributors", with a link to <https://www.openstreetmap.org/copyright>.
  OpenStreetMap's attribution guidelines (osmfoundation.org,
  Licence/Attribution Guidelines, adopted 2021-06-25, read 2026-11-26)
  allow a game or simulation to give the credit "on the credits page, in
  the menu", but also say that the attribution "should not require
  individuals to interact with the map or produced work" to be seen, and
  that the licence information must be there for whoever looks for it.
  So the page does both: the words "© OpenStreetMap contributors",
  linked to that address, stand at the foot of the picture at all times,
  beside the Credits control, and the Credits menu has the source, its
  licence and the link (Credits, below). The words come from the
  source's credit record (`attribution`,
  `third_party/openstreetmap/credits.toml`), not from the page. They
  are there whether or not anything made from OpenStreetMap is in sight:
  the guidelines prefer credit only where the data is used, but do not
  require that, and a notice that comes and goes is easier to miss. The
  files the build makes carry a notice too, in an `attribution` field,
  through the plan to the list of landmarks. The gallery's pictures are
  drawn without the page's panels and carry no notice: one published
  elsewhere needs the credit beside it.
- *Share-alike for databases.* `*.osm.json` is a cut of the database,
  and `*.bridge.json` is derived from it: its ways and lanes are
  OpenStreetMap's, and so is its axis where the lidar has a hole. If
  either is published, on its own or served to browsers, it is under
  the ODbL too, without technical restrictions on copying it. Neither
  is committed or served today; nor is the plan, which is derived from
  them. What is served is the meshes and the list.
- *The roads' tiles are a derived database, and are served.*
  `assets/roads/**/*.road` is OpenStreetMap's ways, cut, simplified and
  with rules' widths added: a database derived from it, which the page
  fetches. It is therefore offered under the ODbL 1.0, to anyone the
  site is served to, without technical restriction: the files are
  plain, their format is documented (`road/src/tile.rs`), and the
  method that makes them from the pinned extract is this build. Each
  build's `roads.report.json` carries the notice and the snapshot's
  time. Whoever serves the site publicly should say so beside the
  credit; the Credits menu names the licence.
- *Models are produced works.* A mesh or a picture made from a
  description is not a database, and may be under any licence, with
  the notice. But whoever receives it may ask for the derived database
  it was made from, or for the method that made it: here the method is
  this build, so the surveyor's source and these pins must be on offer.
  `*.bridge.json` and `*.airport.json` are derived from the map: a
  bridge's ways and lanes are OpenStreetMap's, and so is its axis
  where the lidar has a hole; an airport's taxiway lines, building
  outlines, holding positions, tie-downs, fences and the places of its
  beacon and wind cones are. If any of them is published, on its own
  or served to browsers, it is under the ODbL too, without technical
  restrictions on copying it. None is committed or served today; nor
  are the plans or `*.pavement.json`, which are derived from them.
  What is served is the meshes, an airport's pavement and paint among
  them (its taxiway lines follow the map's), the list,
  `<name>.runways.json`, which holds the FAA's runway ends and nothing
  of OpenStreetMap's, and the tiles of roads, which are offered under
  the ODbL already, above.
- The lidar, the inventory and the FAA's airport data are in the
  public domain and ask for nothing. A description that must be free
  of the ODbL has to be made without the map: for a bridge, from the
  deck returns alone; for an airport, the runways, the pavement and
  the markings already are, and the buildings would have to be
  outlined from the lidar's building class.

**How far this goes.** In the box of the `bay_area` terrain,
OpenStreetMap has (`//assets/landmarks:bay_area`): 18,947 bridge ways,
1,751 of them with an outline (`man_made=bridge`) and 405 with a
structure type (12 suspension, 17 cable-stayed, 30 truss, 329 beam), 15
with a height; 20,299 power line towers and 5,231 lines, none with a
height; 2.8 million buildings, 18% with a height or a number of levels,
and 6,773 building parts, 80% with one; 996 towers and 1,489 masts,
a quarter and 4% with heights; 3,911 storage tanks; 160 runways and
969 hangars; 17 lighthouses. So the map says where nearly everything
is and what kind of thing it is, and almost never how tall: heights
have to come from lidar, as the bridge's do. Lidar has the heights
wherever a survey reaches (the towers and wires of the power lines
beside the bridge are classes of their own in the 2025 survey), and
stops at open water. The National Bridge Inventory covers every
highway bridge in the United States and nothing else: the disused
railway bridge a kilometre south of the Dumbarton, mapped in a dozen
pieces with their kinds and materials, is not in it.

**The disused rail crossing.** The railway crosses the bay just south of
the highway on six fixed steel through trusses and a swing span. Farther
east the same line crosses Newark Slough on a second swing span. The build
takes the open deck footprints, pivot caissons and remaining approaches
from OpenStreetMap. Five-metre sections of the 2025 estuary lidar give
the track and upper steel elevations in WGS 84. The independent 2010 flight
agrees with the rendered western approach to a median 0.253 m over 75
matched stations. At each shore the build compares
the first 100 m of the embankment's surveyed crown to the terrain and adds
fill where the difference exceeds 0.4 m. The 1998 fire removed the western
timber deck at Dumbarton. The eastern approach at Newark also has bare
supports where a later fire burned the trestle. [SamTrans existing conditions,
chapter 4](https://www.samtrans.com/files/samtrans/Assets/Dumbarton%2BRail%2BCorridor/PDFs/171120%2BDTCS%2B-%2BFull%2BReport.pdf#page=62)
and [the Dumbarton Rail Corridor archive](https://www.sjsu.edu/metropolitanstudies/initiatives/dumbarton-rail-corridor-archive/bibliography-and-other-resources.php).

NOAA chart US4CA1AK provides the main draw's fender outlines. USCG District
11 reported the eastern fender and axis lights extinguished. Three red
lights represent the corresponding western limits and axis. Newark has
no identified navigation lights in the sources used. The rail bridge test
decodes every mesh level, checks the six 180-foot spans and the lengths
and bearings of both open draws, and compares the western approach to a
separate USGS flight. [Schneider's original elevation](https://upload.wikimedia.org/wikipedia/commons/b/bc/Proceedings39amer_0211.jpg),
[Go and colleagues’ field inspection](https://www.arema.org/files/library/2009_Conference_Proceedings/Retrofit_and_Replacement_of_Dumbarton_Railroad_Bridges.pdf),
[USCG notice 24/26](https://navcen.uscg.gov/sites/default/files/pdf/lnms/lnm11242026.pdf#page=12)
and [33 CFR 118.70](https://www.ecfr.gov/current/title-33/chapter-I/subchapter-J/part-118/subpart-B/section-118.70).

## Roads

    bazelisk build //assets/roads            # every tile of roads, and the index
    bazelisk build //assets/roads:report     # what was made and how large, JSON
    bazelisk test //assets/roads/...         # the tiles against the real world

The roads and railways of OpenStreetMap, over the box of the `bay_area`
terrain: 1.26 million ways once those that run on are joined, 300,000
km. They are drawn on the terrain by
the terrain's own shader, from vector data that is cut into tiles along
the terrain's quadtree and fetched with it.

**How a road is drawn, and why so.** A road is a line with a width. For
every pixel of ground the terrain's fragment shader
(`render/shaders/roads.wgsl`) finds the lines near it in a table and
works out how much of the pixel they cover and what is there: the
material, and the paint. The alternatives were weighed:

- *Meshes laid on the terrain* (ribbons, as the bridge's deck is a
  mesh) have to be given heights, and the terrain under them is drawn
  from a different tile, at a different stride, in every quarter of
  every tile as the camera moves: a ribbon fitted to one of those floats
  over the others or sinks into them, and where it does neither it
  fights the ground for depth. A road in the shader has no height: it
  is on whatever ground is drawn, at every level of detail, by
  construction.
- *Pictures of roads* (a texture a tile) would need 0.15 m to a texel to
  hold a lane line, a thousand times the tiles' 10 m, or would blur.
  Lines stay sharp at any distance and are small.
- *A mix by class and distance* is what the tiles' levels already are:
  the coarse ones hold only what is seen from far.

So nothing pops or shimmers: an edge is the share of the pixel the road
covers (a box filter over the pixel's footprint across the road), a
road narrower than a pixel is as much fainter, a class is faded out
before the level of tile that first holds it gives way to the one above,
and towards the horizon, where a pixel spans many roads, the shader
reads how much of the ground is road instead of which roads
(`road/src/grid.rs`, "The far field"). The far field's shares of dark
and light pavement are uploaded with each table as a small texture too,
its levels its mipmaps, and read with one filtered sample each, which
is what reading the table at a pixel's four cells on two levels gave,
24 dependent reads; the lit roads' illuminance, read only by night, is
still read from the table (`road_far` in render/src/gpu.rs). It cost
45 ms of a frame at 3024 x 1724 on the user's Mac seen from high
(bay-area-high, 414 to 369 ms), 27 ms in the climb (user-4), for 44 KB
a table. What it costs is in the terrain's
fragment shader, walks of the segments near the pixel included: on
average 4,800 to 5,300 operations a fragment of ground in the road
scenes over land as the counting pass counts them, every trip of every loop
(Performance, above), against 4,380 for the shader's size with each
walk once.

**One table for roads, areas and paint.** A tile holds an airport's
pavement and paint too (Landmarks, "Airports", above): areas, outlines
with holes, and marks, convex quadrilaterals of paint, on a lattice 64
times finer than the lines'. The table the page makes of a tile is a
quadtree of cells over it, each listing the segments, the sides of
outlines and the marks within a margin of it, a pixel reading the
deepest cell holding it whose margin its footprint fits: depth 5, cells
of 8 samples and a margin of 2, is the grid roads had; below that a
cell is divided where it lists more than 24 things or a finer depth has
more of an outline, down to cells of 0.6 m at level 13; above it, for
pixels longer than 4 samples, areas and marks are listed and the roads
are in the far field. One lookup serves a fragment's roads and
pavement.

**Generation.** The paver decodes each block of the Northern California
OpenStreetMap file once, keeping coordinates and tagged ways. A separate
action lays out the mapped light sources. The network action clips ways
against bridge decks and joins the pieces that continue through a junction.
Each level-10 block receives whole ways within its sampling reach so
simplification and stripe phase agree on both sides of its boundary. The
coarse levels have separate jobs at their own roots. Each block cuts its
lines and encodes its shader tables on two declared cores. The packed site
serves one tar per block, with the same file paths as the loose development
site. Index pages carry digests of their children.

**Tiles** (`road/src/tile.rs` has the file). A tile of roads has a
terrain tile's address, and the set is indexed as terrain is, by a
second `terrain::Index` whose files end in `.road`
(`assets/roads/roads.json`): pages, digests, immutable addresses and all.
A terrain tile is drawn with the tile of roads of its own address,
fetched when it is first drawn; until that arrives, with the nearest
above it that has. The set's roots are the four tiles of level 7 that
hold the box, cut over their whole extent for the motorways seen from
far off; from level 8 down it is cut under the `bay_area` terrain's nine
roots.

A tile holds the classes whose first level is its own or coarser
(`road::rules::min_level`), each line simplified to a sixteenth of the
level's sample spacing, a quarter of the smallest pixel the tile is
drawn with (0.6 m at level 13), on a lattice all tiles of a level share
(0.15 m at level 13), so that a road is the same line either side of an
edge:

| Level | Holds, besides the levels above | Gone where a pixel is | Tiles | Median | 95th | Largest | All |
|---|---|---|---|---|---|---|---|
| 7 | motorways, trunks | 305 m | 4 | 25 kB | 46 kB | 46 kB | 86 kB |
| 8 | primary roads | 153 m | 9 | 21 kB | 109 kB | 109 kB | 252 kB |
| 9 | secondary roads, ramps and links, railways | 76 m | 31 | 17 kB | 101 kB | 119 kB | 871 kB |
| 10 | tertiary roads | 38 m | 117 | 6.1 kB | 48 kB | 125 kB | 1.6 MB |
| 11 | streets, light rail | 19 m | 451 | 4.1 kB | 49 kB | 78 kB | 5.3 MB |
| 12 | service roads, tracks, sidings | 9.5 m | 1,745 | 3.5 kB | 32 kB | 55 kB | 13.5 MB |
| 13 | driveways, car parks' aisles, cycleways, pavements, paths | 4.8 m | 6,727 | 1.4 kB | 20 kB | 54 kB | 28.7 MB |

9,084 files and 43.7 MB in all for the lines, areas and marks (the
table's sizes above), beside the terrain's 230 MB; a terrain tile is
19 kB on average. Each tile carries the light of its land (Night,
below), and also the table of cells the shader
reads, worked out when the tile is written: with it the set is 283 MB,
half the finest tiles are under 11 kB and the largest is 504 kB. The
page worked the table out itself before, a third of a second a tile:
five seconds of a scene's loading, and a hitch in flight whenever a
tile came in. `//assets/roads:roads_test` holds every tile to 600 kB
and the set to 300 MB. Looking south-west from 800 ft over
Palo Alto's airport the page fetches 56 files of roads, 1.2 MB, for a
picture; on the GPU the tables of a scene come to about 20 MiB.

**From the data, and from a rule** (`road/src/rules.rs`, which has
every rule with its source). A line says which of its numbers its way's
tags gave (`road::Basis`), and the build's report counts them:

| | From the data | Otherwise, by rule |
|---|---|---|
| Where it runs, its class | always | |
| Lanes | `lanes`: 99.8% of motorways, 89% of primary roads, 9% of streets | the class's usual number |
| Width | `width`: 0.5% of ways | lanes times the class's lane width, plus its shoulders: the Interstate standards and the Green Book's ranges as the Federal Highway Administration gives them, the Caltrans Highway Design Manual for California's own numbers |
| Surface | `surface`: 18% of ways | asphalt; tracks and trails unsealed; pavements concrete; railways ballast |
| Paint | never | the federal MUTCD (11th edition) for colours, widths and which roads have which lines; the California MUTCD (2026) for California's stripes, 12 ft and 36 ft on fast roads, 7 ft and 17 ft on slow ones |

Rules are keyed by jurisdiction (`road::Jurisdiction`: `US`, `US-CA`),
which the build's target names for its extract; a name without rules is
refused. Materials are the landmarks' (`materials.wgsl`), with gravel
and ballast added; lane lines are drawn where a pixel can show them,
by the share of it they cover, like everything else.

**Bridges, tunnels and the Dumbarton.** A way tagged as a bridge is not
drawn on the ground: 18,204 ways, 1,183 km, in the box. OpenStreetMap
gives a height for 15 of them, and a road painted on the water under its
bridge would be wrong in a way an aircraft sees at once. Each is a deck
of its own instead (Bridges, below): the build is given every deck made
(`spans` and `summaries` of `road_tiles`), and draws the ways a deck
carries on the ground only off it, where it begins and where it ends,
whether that is the end of the map's bridge or further on, where the
deck is carried on over the road to come down to it; a bridge way too
short to be a deck is drawn on the ground whole. A road that passes
under a deck is not the deck's, and is drawn as it is, under it.
Tunnels and covered ways (7,086) are not drawn, nor crossings and
squares. The Dumbarton Bridge has its model; the build is given its
description (`bridges` of `road_tiles`), takes every way off its deck,
and draws the ways mapped as the bridge on the ground from where the
survey found the deck to end, so that State Route 84 meets the deck at
both abutments within a metre (`route_84_meets_the_dumbarton_bridge...`),
although the map's bridge begins 3.5 m into the deck at one end and
4 m past it at the other.

**Railways** came with the representation: a class, a surface and a
style of "paint" that is two rails. 6,100 km of track.

**Tests** (`assets/roads/roads_test.rs`), against the real world and
the map's own names, which the tiles do not carry: US 101 beside Palo
Alto's airport and Interstate 280 behind Stanford, each two one-way
carriageways of the lanes the map counts and the width the rule makes
of them; Embarcadero Road and US 101 at every node the map names them
at; State Route 84 at both ends of the Dumbarton and nothing on its
deck at any level; no road in the middle of the bay or on the runway;
every road the same either side of every tile's edge, to 2 cm, and
within the levels' tolerances from each level to the next; the sizes
above; and every tile's table for the shader, which must leave no
segment out. `road`'s own tests hold the table to the lines it was made
from, point by point.

## Bridges

    bazelisk build //assets/bridges:bay_area     # every bridge of the map, as measured, JSON
    bazelisk build //assets/bridges              # the decks the page draws, and their root
    bazelisk build //assets/bridges:summaries    # what each deck's plan comes to, JSON
    bazelisk test //assets/bridges/...           # the decks against the real world

The larger bridges OpenStreetMap has over the box of the `bay_area`
terrain, the Dumbarton (a landmark of its own) aside, are decks the
build makes: 18,098 bridge ways, joined and paired into 15,558 bridges,
of which 6,061 are made, 82 % of their length. A bridge of a road or a
railway under 30 m, or of a path, cycleway or track under 100 m, is not
(`MIN_ROAD`, `MIN_PATH` in `surveyor/src/spans.rs`): from the air it is
the road, and its way is drawn on the ground. Where the ground under
such a bridge is a real valley, the road dips into it, as the railway
does at San Francisquito Creek. Each is a
girder bridge of the landmarks' generator (`landmark/src/girder.rs`),
from a description put together for it; the page draws them all in one
draw.

At San Mateo, each carriageway takes its pier layout from runs of repeated
bays in the published elevation. The original concrete trestle has 30 ft
bays on six piles. Its 2003 twin has 90 ft bays on three. The two road
axes share the 750 ft navigation span and the 375 ft bays beside it.
The surveyor converts mean high water to NAVD88 from NOAA station
9414458 and to WGS 84 using GEOID18 and the NAD83(2011) transformation.
The bridge index and tile format carry the resulting ordinary deck meshes.
[Engineering elevation and pier sections](https://pubs.usgs.gov/pp/1552b/report.pdf#page=131),
[Caltrans widening design](https://doi.org/10.15554/pcij.01012005.26.43),
[NOAA tide benchmark](https://tidesandcurrents.noaa.gov/benchmarks/9414458.html).

**The steps**, each a build action:

1. **Measure** (`surveyor spans`, `landmark/src/span.rs`): the map's
   bridge ways joined where they run on into each other, and where
   several meet in the air the straightest pair; footways beside a road
   on the same bridge, carriageways mapped so close that their widths
   overlap, and tracks side by side, taken into one deck (2,531 ways). For each deck: the
   road on the ground its ends run on into, followed 120 m or to the
   first junction; the terrain under its axis every 5 m, from the built
   tiles; what passes under it, roads, railways, waterways and lower
   decks; its record in the National Bridge Inventory, matched by place,
   length and route (5,691 decks; the inventory is of highway bridges,
   so a railway's or a path's deck has none); and its heights from
   returns classified as bridge deck, where a survey has it (19 decks).
2. **Plan** (`landmark/src/viaduct.rs`, which has every rule and its
   source): the width from the roads' rules or the inventory; the spans
   from the inventory or one for each 30 m, their piers moved out of
   what passes under; the girders' depth from AASHTO's table; the
   clearance over each crossing from Caltrans's manual, AASHTO, the
   PUC's order for railways, or the inventory's item 54B (8,830 of
   25,489 crossings); the heights: the straight line between the ends,
   raised over each crossing to its clearance and falling away at 6 %
   (2 % on a railway); embankments; the paint, the very lines the ground has
   (`road::rules::lines`). Decks are planned in an order that has those
   they meet in the air or pass over first.
3. **Make and file** (`modeller spans`, `landmark/src/bridges.rs`):
   each deck, cut into pieces of 600 m at most, made at five tolerances,
   0.1 to 25.6 m, with ambient occlusion baked as the landmarks' is, and
   filed by its middle into a quadtree of tiles of the terrain's
   addresses, level 10 (20 km) to 14 (1.2 km).
4. **Pave** (`paver`, Roads): the roads a deck carries stop where it
   begins and run on where it ends; what passes under is drawn on.
5. **Draw** (`app/src/bridges.rs`, `render/src/bridges.rs`).

**Where a deck ends, and how high.** The road it carries is drawn on
the terrain up to it, so a deck meets the terrain the page draws, at its
finest, at both ends, to the centimetre (`every_deck_meets_the_ground_at_its_ends`).
The terrain is bare earth at 10 m: under an overpass it has the freeway,
and at the map's bridge ends an embankment whose crest it has smoothed
away. Embarcadero Road over US 101 in Palo Alto must clear the freeway
by the inventory's 4.62 m and its girders: 5.6 m over the carriageways,
1 to 2 m above the drawn ground where the map's bridge ends. Meeting the
ground there would take grades of 30 to 60 %. So where the clearance and
a grade of 6 % put the roadway above the ground at the map's end, the
deck is carried on over the road beyond until they come down to it, and
ends there, on a sample of the terrain; the road on the ground is cut to
the new end. A deck that ends on another in the air meets that one's
roadway instead.

**Fill, not piers.** Where the deck is carried on over its road only
because the terrain has smoothed the embankment away, no higher than
3 m over the drawn ground and over nothing that passes under, the
stretch is an embankment, not a viaduct: the roadway, lines and all, on
grassed earth whose sides fall at 1:2 (Caltrans's steepest fill slope)
to a metre into the ground (`girder::Fill`). The structure, its piers
and its abutments are the mapped bridge's. 8,235 of the 9,786 decks
carried on have fill, 180 of the 335 km; the rest stand higher, or over
a road, and keep their piers.

**Lidar.** The 2025 survey's returns classified as bridge deck set the
heights of 19 decks, all those it covers: the ramps and overpasses of
US 101 at Embarcadero Road and Oregon Expressway, at University Avenue
and at State Route 85 and Shoreline Boulevard, and a few streets and
paths. From the end of the survey a deck comes down to its road at the
rule's grade as one by rule does. Against the heights the rules would
have given, the survey moves them by 0.2 to 2.6 m on average, 3.6 m at
most (a ramp at State Route 85); Embarcadero Road's decks by 0.35 and
0.5 m, under a metre over the freeway. The survey follows the shore: El
Camino Real and San Francisquito Creek's other crossings are not in it.

**Ramps in the air.** A ramp that leaves a viaduct overlaps it until its
edge clears the viaduct's: there its roadway is 5 cm under the other's
(`viaduct::UNDER`), less than a pixel at any distance it is seen from
and enough for the depth buffer to tell the two apart, so the viaduct's
surface is drawn and the two do not flicker; its barriers begin where it
leaves.

**Shadows.** Decks cast the sun's shadow into the three finest cascades
of the landmarks' shadow maps (Rendering, `render/src/shadow.rs`), to
900 m from the camera and as far beyond as a 30 m deck's shadow reaches
at the sun's height, in one draw a cascade: the tiles drawn, nearest
first, as far as the last that reaches the cascade. Only parts at least
a texel thick cast. The ground, the water and the roads under a deck
are in its shadow; the sky's light under it is not lessened. The Dumbarton's ends are eased to the terrain the same
way (Landmarks, "The bridge is not in the terrain").

**What a deck rests on**, as every plan's summary records it:

| | From the data | Otherwise, by rule |
|---|---|---|
| Where it runs, what it carries | the map | |
| Width | the inventory's deck width, where one record is this deck's alone and agrees (2,634 decks) | the roads' widths and a barrier each side |
| Spans | the inventory's main and approach spans (5,691) | one for each 30 m, 12 m of slab, 25 m of railway |
| Clearance | the inventory's least under-clearance over the road or railway it names (8,237 of 24,586 crossings) | the standards, by what is crossed |
| Heights | lidar's bridge-deck returns, where a survey has them (19 decks) | as above |
| Depth, piers, barriers, paint | the inventory's material and design for the depth | AASHTO, Caltrans, the roads' paint |

**Who draws which.** A tile is drawn where its tolerance is no more than
a pixel at the nearest point of its box, and where it is not, its
children, once every child in sight has arrived; a tile is looked into
only if it is in sight and something under it is still drawn there. A
deck fades out with the road it carries (`road::rules::fade`): a
street's bridge is gone where the street is. Tiles are fetched under
their digests, and the GPU holds those drawn and little more: every
tile's vertices go into one arena, its indices, counted from its place
there, into a second, and the indices of the tiles drawn are copied
together on the GPU into a third when that set changes. Each vertex
finds its deck's tile origin, lines and fading through its slot
(`landmark.wgsl` with `BATCH`).

| Level | Tolerance | Tiles | Decks and pieces | Triangles | Bytes |
|---|---|---|---|---|---|
| 10 | 25.6 m | 112 | 6,853 | 361 k | 3.3 MB |
| 11 | 6.4 m | 400 | 10,363 | 1.53 M | 10.3 MB |
| 12 | 1.6 m | 1,225 | 15,752 | 2.44 M | 15.2 MB |
| 13 | 0.4 m | 2,918 | 15,752 | 3.76 M | 19.4 MB |
| 14 | 0.1 m | 5,409 | 15,752 | 6.84 M | 25.6 MB |

10,064 files and 73.8 MB in all. A view takes 50 to 330 thousand
triangles of them, golden-gate the most, and one draw; the gallery's
triangle budget is 3.3 million since (gallery/BUILD.bazel).

**Tests** (`assets/bridges/bridges_test.rs`): lidar's heights where the
survey has the deck, Embarcadero Road's within a metre of the rule over
the freeway; no pier under an embankment; a ramp's roadway under the
viaduct it leaves; the inventory's records
lie on the decks they are matched to and are as long, Embarcadero Road
over US 101 its record 37 0150 for both its decks; every crossing
cleared, and the deck as built, cast through from above over US 101,
has its soffit 4.62 m over the freeway; every deck's ends on the
terrain of the built tiles; Embarcadero Road not drawn on the ground
under its deck, drawn past its ends, and US 101 whole under it; grades;
the tree's digests and budget; the structures not made, named. Two
gallery scenes: `bridges-101-embarcadero` and `bridges-creek`.

## Buildings

    bazelisk build //assets/buildings:bay_area   # the tiles of buildings and their root
    bazelisk build //assets/buildings:report     # where each block's heights came from, and what was made of it
    bazelisk test //assets/buildings:buildings_test

Every city's ordinary buildings, by rule, from data (`building/`,
`surveyor/src/buildings.rs`, `modeller/src/buildings.rs`,
`building/defs.bzl`). The named landmarks stand for themselves; these are
everything else, held with the bridges in their arena and drawn, their
tiles first in its run, in a draw of their own before the terrain, so
that the ground under them is not shaded (`Draw::Buildings`; a part's
cover of a pixel, widened or fading, is which of its samples it
covers, alpha to coverage, there being nothing behind yet to blend
over). A draw that says which samples it covers keeps a tiled GPU from
leaving unshaded what it hides, so the buildings that cover every pixel
they are drawn over this frame are drawn first in a draw without
(`Draw::BuildingsOpaque`): a tile's triangles are kept the thickest
buildings' first, in bands of how thin their thinnest is, and each
frame a tile's opaque share is the bands no building of which is
thinner than a pixel at the tile's farthest, nor has begun to fade there
(`Renderer::opaque_buildings`). The same picture, 4 to 7 ms less of a
frame in the hybrid scene on the user's Mac at user-4, user-2,
downtown-low and mount-diablo. In the hybrid scene the buildings at least
`LARGE_PIXELS` (16) across at their tile's farthest are drawn in its
solid pass, with one sample, first, so that the ground under them is
not shaded, writing no water into the colour's alpha the edges' pass
reads (`Draw::BuildingsLarge`); only those smaller on screen, which
would flicker at one sample, stay in the thin pass with four. The
clips flicker as before. At 8 pixels the houses' edges against each
other, no distance jump for the edges' pass, differed from four
samples' at 1.5% of Sutro Tower's picture (`hybrid_test` holds 1%); at
16 they do not. On the Mac fourth-and-king-night went from 95.2 to
65.0 ms, san-jose-night from 109.7 to 97.0. Each tile's buildings are judged cell by
cell (4 by 4, `render::bridges::CELLS`, filed by their anchors as the
page meshes the tile), each cell with its own sphere, highest point and
bands of thickness up to 64 m, so that a building near the camera is
not judged as at its tile's far side: fourth-and-king-night 65.3 to
60.5 ms, downtown-night 71.9 to 67.0.

**Small houses.** What a house costs a few pixels across is its
fragment: its window grid, its mottling, the aircraft's light and shadow
on it, for every one of its four samples' triangles. A house
(`render::HOUSE_THICKNESS`, 8 m thick or less as its tile measures one:
98% of Palo Alto's buildings) shows that detail whole where a house of
5 m (`render::HOUSE`, the median) is 6 pixels thick and fades it out to
none at 4 (`house_detail` in landmark.wgsl): its walls go to their mean
colour, the glass in it at its share, tinted and smooth as the panes
are, its roof to its own. Each cell of a tile's buildings files its
houses apart from the rest (`render::bridges::CELL_GROUPS`), and a cell
of houses whose nearest is past 4 pixels is drawn with that mean alone,
by a fragment of its own (`Draw::BuildingsCheap`), the same at the
switch as the full one there. The windows' light at night is the full
fragment's in both (`building_glow`): lit panes and the points of light
beyond them. On the Mac (2026-12-01): user-2 28.1 to 23.1 ms, user-3
40.3 to 33.7, user-4 42.4 to 35.9, downtown-high 49.5 to 48.5,
san-jose-night 100.6 to 70.1, ksfo-final-night 58.3 to 47.2; the
pictures' block means within 1% by day and the same at night; the clips
flicker a little less. `buildings=full` draws every house with all its
detail.

The bay area's box, the level-8 tiles 81 to 83 by 180 to 182
the terrain and the roads are made over: its 144 level-10 blocks, 116
of them with buildings, 3,722,538 buildings.

**Footprints.** OpenStreetMap's buildings, outlines with courtyards and
multipolygons, and its `building:part`s: an outline with parts in it is
drawn as its parts (Simple 3D Buildings), each with the outline's kind,
and a part with no height of its own has the outline's, in proportion to
its levels where it has them. Then Microsoft's Global ML Building
Footprints (`third_party/microsoft_buildings`, CDLA Permissive 2.0; the
15 files of the box's 20 level-9 quadkeys, each shared out among the
blocks by the middle of its footprints, so that a block's heights read
only theirs) where the map has none: one of Microsoft's that lies on one of the map's (its
middle in the map's, or the map's middle in it) is left out, and gives
the map's its height where they are one building (its middle in the
map's, their areas within a factor of two). Left out: the ways and
relations a landmark records as its own (`//assets/landmarks:ownership`),
and anything whose middle is under a landmark's own coarsest shape, for a
landmark the map has no footprint of; towers and masts the map has as
buildings, and their parts; anything the terrain has as water at its
middle; anything on a runway.

**Heights**, the first of these a building has (`building::Basis`, which
every building records and the report counts):

1. an override, a height the map has wrong with its source
   (`assets/buildings/overrides.json`);
2. the map's `height`;
3. a building of the FAA's Digital Obstacle File standing in the
   footprint, if the map has no height there, no footprint within 60 m
   has the map's height within a tenth of it (an obstacle's place is good
   to tens of feet, and may fall in a neighbour's podium), and the
   footprint's levels, if any, put its walls between half and twice it;
4. lidar: the 90th percentile of a survey's building returns inside the
   outline over the median of its ground returns 2 to 15 m outside it,
   both in the same survey, so that the height does not depend on the
   survey's vertical datum: NOAA's 2025 survey's tiles the build has
   pinned, and USGS's point cloud of western Alameda County of 2021
   over downtown Oakland and Berkeley (`third_party/usgs_ept`, its
   octree's nodes to 1.45 m, 77 MB). Those are Web Mercator of NAD
   83(2011), though their files call it WGS 84: over West Oakland their
   buildings fall where NOAA's survey's do, and 1.34 m away read as WGS
   84 (`//surveyor:usgs_ept_test`). The county left its buildings
   unassigned, class 1, which inside an outline is read as roof;
5. the map's `building:levels`, times a storey of CTBUH's height
   calculator (3.9 m for offices, shops and the like, 3.1 m for homes),
   and a metre of parapet on a flat roof;
6. Microsoft's estimate, as it is under 12 m, and as no more than a floor
   over it (`rules::TRUSTED`: against the map's heights in San Francisco,
   which came from the city's lidar, Microsoft's are 0.9 m low under
   10 m, 4 m low from 10 to 20, 12 m low from 20 to 40, and lower the
   taller, `buildings_test` holds that);
7. a rule: the kind's usual storeys, a choice (`rules::storeys`).

A measured height is to the top: a pitched roof's rise, the map's or 6 in
12 over half the short side, comes off it for the eaves. The foot is the
lowest of the finest terrain under the corners and the middle. Over the
region: 2,478,300 Microsoft's (67%), 738,616 by the rule (20%), 453,628
from the map (12%), 36,947 by levels, 8,850 the lidar's, 5,372 Microsoft's
as a floor, 825 the FAA's. No survey of the build's reaches downtown
Sacramento, Walnut Creek, San Mateo or Redwood City: USGS's bucket has
no county survey there, only state-wide ones whose boxes cover them.

House roof inference runs during surveying (`building::house`), before
height settlement. Only explicitly classified houses qualify: missing
roof shapes on narrow deep plans remain flat row houses; compact plans
get hips, other rectangular plans low bungalow or steeper cottage gables,
and simple orthogonal L plans joined ranch wings. Narrow flat-roofed
houses have a recessed roof deck behind a shallow parapet; its top and
footprint remain unchanged. The parapet detail is limited to the finest
LOD. These are design choices,
not surveyed architectural styles. A 250 m ECEF noise cell shares a family
preference; the stable source ID varies pitch through `HOUSE_FORM`.
Mapped roof shapes (including unsupported shapes represented as flat),
roof heights, building parts and measured total heights take precedence.
Courtyard rings stay open and inferred courtyard roofs remain flat.
The footprint file uses bit 7 of its roof byte for an absent roof tag;
older records are treated conservatively as explicit.

Joined L roofs use the upper envelope of the two overlapping rectangular
wing roofs, clipping hidden facets and closing the exterior gable ends.
They stay within the mapped footprint and the settled eave/ridge heights.
They use the existing building batches and tile format. Coarser merged
blocks remain flat as before. Street-facing ridge orientation, inset
entries, bays, separate porch roofs and U-shaped pitched courtyard roofs
remain unimplemented: the records do not retain reliable frontage or
roof-direction evidence. The reproducible `gallery/house-views.patch` adds six `houses-*` gallery
scenes for full neighbourhood blocks at low oblique and 609.6 m (2,000 ft)
AGL. The views stay outside the normal gallery test list until GPU
references can be reviewed; local software pictures are not GPU baselines.

**The skyline**, against "List of tallest buildings in San Francisco"
(Wikipedia, read 2026-11-28; architectural heights): the twenty tallest
but the Salesforce Tower, a landmark, stand within 1% of it but four.
One Rincon Hill's south tower is 195 m where the list has 184.4 (+5.7%),
the map's own height; One Front Street 171 for 164 (+4.3%) and First
Market Tower 169 for 161.2 (+4.8%), the map's; One Sansome Street 171
for 168 (+1.8%). The test reads the Pyramid's lidar-built landmark mesh and
the other nineteen towers' mapped heights (`the_skyline_stands_at_its_published_heights`).
Oakland's twelve tallest, against "List of tallest buildings in Oakland,
California" (Wikipedia, revision 1364513472, read 2026-11-29): ten with
the map's heights, within 1.5%; the two towers of the Dellums Federal
Building are 81.7 m in the map, 96.5 m in USGS's point cloud (whose same
measure puts the Ordway, Clorox and State Office buildings within 2% of
the list) and 100 m in the list. The map is wrong there, and the build
overrides it with the point cloud's (`assets/buildings/overrides.json`,
each height with its source, `Basis::Override`), 3.5% under the list
(`oakland_stands_at_its_published_heights`).

**Levels of detail** (`building::lod`). A tree of tiles of the terrain's
addresses, levels 10 to 16, each a quarter of its parent; a tile is drawn
where its tolerance is no more than a pixel at its nearest point, as the
bridges' are, and holds what is filed under it by the middle of its
outline:

| Level | Tile | Tolerance | A building is |
|---|---|---|---|
| 16 | 300 m | 0.4 m | its outline to 0.4 m, its roof as the map has it |
| 15 | 600 m | 0.8 m | its outline to 0.8 m, its roof |
| 14 | 1.2 km | 1.6 m | a block, a pitched roof flat halfway up its rise |
| 13 to 11 | 2.4 to 9.8 km | 4.8 to 19.2 m | a block |
| 10 | 20 km | 38.4 m | a block, if at least a quarter of the tolerance high |

From level 14 the tolerance halves with the tile's side; under it, a
level of blocks is half again coarser (`lod::BLOCK_SPACING`), so that
blocks are drawn from further out. Every shape is within its level's
tolerance of the buildings, once the file has rounded it: outlines are
simplified to 0.82 of it, what a corner's rounding to a quarter of it
can add taken off (`lod::SIMPLIFY`). A building that its rectangle of
least area is within that of, both ways, is that rectangle: a house's
jogs are less than a pixel. A building, or block, no taller than the
tolerance has no walls, its roof alone being within the tolerance of it
(`Part::walls`), and at level 12 and coarser, drawn from 8 km out, it is
left out (`lod::LOW_LEFT_OUT`): its roof is within the tolerance of the
ground, and by night the ground's points carry its light there. A flat
roof-only block had hidden those points and sent nothing out itself:
with them left out a city seen from high is as bright as the land's
light makes it. Low buildings ease into the terrain with the existing
coverage mask between 3.2 and 6.4 m per screen pixel, before level 12
can remove them at its 9.6 m tolerance divided by the view's 1.5-pixel
threshold. The fade applies fully through 9.6 m height and tapers away
by 19.2 m; it uses height without the buried wall skirt, so narrow
towers keep their silhouettes. Fading buildings use the coverage pass
rather than the opaque pass; this fetches no extra tiles and uses the
existing draw passes. A **block** is buildings no further apart than twice
the tolerance with every top within the tolerance of the block's, the
mean of its members' by area: their outlines filled onto cells of an
eighth of the tolerance, closed by a disc of the tolerance (gaps up to
twice it, every point filled within it of a member; 5-7-11 chamfer
distances), traced, and simplified to 0.7 of it. A tower stands alone
above the houses round it. A level's blocks are made from the level
below's. Only levels 15 and 16, drawn within 1.1 km, cast shadows, into
the three cascades the bridges cast into (to 900 m).

Buildings replace a parent only once **all its children** are ready,
including siblings outside the frustum (`scene::Refine::ReplaceAll`).
Their readiness is independent of camera direction. Previously only
visible children mattered: panning a missing sibling into view made the
whole group revert to its parent, which can have no houses at coarse
levels, even while the detailed children remained visible and on the GPU.
Ready siblings are retained while waiting for the group.

For a live visibility trace, add `trace-buildings` to the address. Each
frame's `data-buildings-trace` body attribute records the chosen tile IDs,
known nodes' camera culling and CPU readiness, actual GPU residency and
its cache bookkeeping, in-flight requests and failures. This diagnostic
is off by default; it allocates and serializes the tree every frame.
`//app:building_pan_test` uses it while the right stick pans, reverses and
returns over a neighborhood at 2,000 ft, stationary and moving, with cold
and warm tiles. Its undeclared outputs include the frame traces and PNGs.

**Tiles** (`building::tile` has the format, `BLD5`). Each field of every
building is written before the next, as the roads' tables are: the
anchor in quanta of the tile's plane, the corners in a frame turned to
the building's longest wall (its walls then step along an axis), a
parallelogram as three corners, a building that is the same as in the
parent tile (level 16's where level 15 simplified nothing away) as a
reference to it. Roofs' triangles, fade, look and walls are worked out
when the tile is read. A tile's children are a quarter each, their boxes
three extents along the axes of the child's middle, from this tile's
origin; its origin a height over its middle. A block's tiles are one tar
(`<block>.tar`), at the paths the site serves them at: a block's
thousands of files are one output, which the server serves from where
each is in it. The region:

| Level | Tiles | Buildings | Of the parent's | Triangles | Bytes |
|---|---|---|---|---|---|
| 16 | 133,245 | 3,722,538 | 2,879,746 | 74,530,469 | 33.6 MB |
| 15 | 49,134 | 3,722,538 | | 69,308,299 | 78.6 MB |
| 14 | 17,471 | 2,291,054 | | 55,274,243 | 51.8 MB |
| 13 | 5,754 | 876,918 | | 16,868,312 | 19.6 MB |
| 12 | 1,679 | 501,952 | | 3,186,960 | 9.0 MB |
| 11 | 448 | 196,541 | | 1,068,443 | 3.2 MB |
| 10 | 116 | 16,864 | | 136,191 | 0.4 MB |
| all | 207,847 | | | 220,372,917 | 196.1 MB |

196 MB of tiles, beside the terrain's 230 MB and the roads' 283 MB; the
tars are 375 MB, a tar's header and padding taking 512 to 1,023 bytes
for each of tiles of 940 on average. The first format, of 2026-11-28,
was 66 MB for the four blocks of then that are 26.9 MB in the second and
less in this, whose children and origins are 7% smaller.

**The build** (`building/defs.bzl`): one read of the map for every block,
each of Microsoft's files once, the landmarks shared out among the blocks
(`landmark-blocks`: for each block the ids among its footprints that a
landmark stands for, and the triangles of the landmarks' shapes that reach
into it, so that a landmark added makes again only the heights of the
blocks it is in: one way added took 144 blocks' heights, 810 s of
actions, and now takes one, 14 s), then each block's heights, its tiles a
quarter at a time (levels 11 to 16 of each level-11 quarter, an action
each), and the block's own tile from its quarters' blocks of buildings
(`buildings-top`), the same bytes as the block made whole. Each action
runs on four threads with four cores declared to Bazel (`threads`), so
that the blocks share the machine and do not each take it. Uncached, on
40 cores, 2026-11-29, with the blocks whole: 134 s, at most 84 threads
running and 43 at the median; with every action's pool on every core
151 s with 425 threads running at the median, with one thread an action
204 s, the largest block alone on the critical path. Cut into quarters,
the densest blocks' tiles (San José's and San Francisco's, 70 and 55 s
in a loaded suite whole) are four actions of 20 to 32 s. Most of a
quarter's time is closing blocks of houses at level 14 (`shape::merge`,
its distances `shape::within`, made 2.7 times faster without changing a
byte). Written as directories, the region's 208,000
files took Bazel 1,829 s of uploads to its caches, summed over its
threads; as tars, 43 s.

**Look.** Walls and roofs of the albedos of T. R. Oke's "Boundary Layer
Climates" (table 8.2) by kind, varied a quarter either way by `noise` of
the building's place (`BUILDING_LOOK`); windows a box-filtered grid of
panes a storey high and 3 m apart, glass where they are, by kind; lit by
the sun and the sky and in the shadows as landmarks are.

**What they are made of** (`building::look`). A building's walls and
roof are chosen from tables of plausible materials, two bytes a part in
its tile: by the map's `building:material`, `building:colour`,
`roof:material` and `roof:colour` where it has them (rarely: of the bay
area's 2.8 million building ways, 791, 406, 188 and 868), else by a rule
of its kind, height and footprint, `noise` of its place
(`BUILDING_MATERIALS`) choosing among the plausible. A building no higher
than 10 m and no larger than 400 m² that the map calls only a building is
a house. Houses, as the Pacific division's homes are (EIA, RECS 2024,
table HC2.8): walls of stucco and block 48%, wood and siding 47%, brick
and stone 5%; roofs of asphalt shingle, slate and shakes 78%, clay tile
9%, concrete tile 9%, metal 5%, whose mean albedo, 0.15, is within the
0.14 to 0.17 Berkeley Lab measured over small roofs.
Flats: stucco, brick, siding. Offices and shops: curtain walls of
blue-green, bronze or grey glass, mostly above 35 m; strip windows in
concrete or brick; punched windows in concrete, precast, brick or stucco,
a shop's ground floor glass. Industry and sheds: ribbed metal, or tilt-up
concrete with its joints and a high band of glass. Low-sloped roofs:
white membrane (one in five), aged membrane, grey cap sheet, gravel, dark
bitumen (one in ten above 0.4, a mean of 0.24, as Berkeley Lab measured
over the large roofs of San Francisco and San Jose: Ban-Weiss, Woods and
Levinson, CARB project 10-321, 2014), with rooftop plant on those of
buildings at least 6 m thick, as
units of 2 to 5 m in one 8 m cell in six, each with its shadow down the
sunlight. A block takes the materials nearest its buildings' mean
colours, weighted by their ground, in the wall form most of them have and
the roofs' family most of them have, so that a block of houses far off
keeps their roofs' colour and nothing changes as the page swaps it for
its buildings. The glass of a wall's bay and storey is the wall's: by
day its panes, by night its lit windows, and the light a tile sends out
(`rules::lit_glass`). Sourced: shingles 0.05 to 0.25 and white tile or
metal about 0.70 (Berkeley Lab Heat Island Group), a cool low-sloped roof
at least 0.63 aged (Title 24, 2022, 140.3); every other colour and share
is an estimate, marked so in the code: walls (white paint, brick and
concrete within the ranges usually given for walls), the glass, the
mullions, the plant, how colours share a material, offices', flats' and
sheds' walls, and how large a house is. How often each is chosen is a
region's (`assets/buildings/styles.json`, which names its sources). A
part's two bytes are held only where the map says what a building is
made of, and for blocks; a building the map says nothing of is worked
out by the rule where its tile is read, from its part at level 15, and
its part a level down takes the same (`tile::LookFrom`). The tiles came
to 190.6 MB for the region, from 195.2 MB with the bytes held for every
building and 185.0 MB before there were any.

**At night** the land's light (Night) is, for buildings, the light of
their footprints by kind, which the grid of each tile of roads carries
apart. A lit window is as bright as its room behind the glass, lit to
its standard (`rules::WINDOW_LUMINANCE`: 500 lx for offices, shops and
schools by EN 12464-1, 300 for industry, 100 for homes by the IES
handbook; a room's mean reflectance of 0.5; glass of 0.65): 52 cd/m² for
an office, 10 for a home. Those luminances are scaled for each block so
that its lit windows send out, as diffuse sources (`π L A`), what the
land's light gives its buildings: 0.14 in San Francisco's block, 0.19,
0.26 and 0.28 in the others. The land's light is about a fifth of what
the standards would light every window with, a third of them lit. So in
San Francisco a lit office window is 7.2 cd/m², a home's 1.4. Near,
where a window's cell (a storey by a 3 m bay) is four pixels across or
more, the panes are drawn, each lit or dark by `noise` of the building,
the storey and the bay. Farther, the lit windows are points, as the
land's light is (`building_windows`, render/shaders/landmark.wgsl): each
lit window a blur 0.6 pixels wide carrying all its pane's light, the
same windows that are lit when the panes resolve, between four pixels
and two both in proportion; farther still, cells of 2^k storeys by 2^k
bays, each a point at a place and of a weight its hash gives, an
exponential draw whose mean is its windows times the lit share, the
octave whose cells are two pixels across. So a city's walls at night
are a scatter of lit windows and dark wall, not a glow, and over a wall
the mean is still the lit share (0.35) and the glass's share (0.39 for
an office) of a lit window: 0.98 cd/m², under the 2.8 cd/m² the same
lumens have as points over the ground. A point near a wall's edge may
fall off the wall, and is lost; one near the top may be of a storey
the wall does not have. Within 8 km
of the camera, fading out by 12 km, the windows send it out and the
ground's points leave it out where the page draws buildings
(`road::grid::BUILDINGS_WORD`); beyond, the ground's points carry it as
before, so the satellite's check of the totals and the sky's glow are
unchanged. A block's total is the land's; a building's is not its own
footprint's: a tower's many floors send out more, a house's less. And
each tile's is its buildings': a tile's lit windows are scaled apart
(`Tile::window_scale`, `scale_for` in modeller/src/buildings.rs) so
that its parts, as drawn, send out what the buildings filed under it
would, whatever its level merges, lowers, leaves out or draws without
walls, and a city's light does not change as the page swaps a tile for
its children. With one scale for the block, a district's tiles of
level 12 had sent out 39% (downtown San Francisco), 55% (downtown
Oakland) and 85% (Cupertino's houses) less than its buildings, those
of level 14 10 to 13% less; now every level is within 0.2%, each tile
within 0.2% of its children (`a_city_s_light_is_the_same_at_every_level`,
which holds it to 1%). Light is lost only in a tile whose parts all
have no walls.

**Tests** (`assets/buildings/buildings_test.rs`): the skyline; Microsoft's
heights against the map's; each of Palo Alto, Cupertino, Daly City and
Mountain View, bounded as the map bounds it, with a building for every
detached house the American Community Survey counts (2020-2024, table
B25024: 25,807 for 16,814, 17,845 for 12,765, 26,343 for 17,711, 21,288
for 10,584); nothing on water or a runway, every foot on the terrain; the
Salesforce Tower standing once; every height's basis; the light of
three districts' lit windows the same at every level; the tree's digests
and budget, the four blocks within their share of 200 MB for the region.
Three gallery scenes besides the others that show them:
`downtown-san-francisco`, `downtown-san-francisco-night`, and
`downtown-from-treasure-island`, from where and when Commons' "San
Francisco from Treasure Island" (The wub, 18 July 2023, CC BY 4.0) was
taken, to set beside it.

## Night

    bazelisk build //gallery:kpao-final-night //gallery:kpao-short-final-night //gallery:kpao-runway-night //gallery:bay-area-night //gallery:dumbarton-dusk

The sky at night is the atmosphere's own (Rendering; Time and the sky):
the moon where Meeus's ELP-2000/82 puts it, lit by the sun at its
phase, the Yale Bright Star Catalogue's stars, Krisciunas and
Schaefer's airglow, twilight from the same scattering as day. What
night adds is the light people make, and it is all made from data:
the lights an airport's record names, the obstacles the FAA lists, a
bridge's poles, the roads and buildings of OpenStreetMap, and the
aircraft's own.

**Lights that are points** (`lights/`, `render/shaders/lights.wgsl`,
`app/src/lights.rs`). A light is a place, its axes and a fixture, the
kind of light it is, whose intensity in every direction comes from the
standard it is built to (`lights/src/fixture.rs`, tested against each):

| Fixture | Standard | Intensity | Flashes |
|---|---|---|---|
| L-861 runway edge, white or yellow towards the caution zone | FAA AC 150/5345-46F table 3-3 | 125 cd average from 2 to 10 degrees, 40 to 15; step 2 of 3 at night, 30% (AC 150/5340-30J 2.6.4.2) | |
| L-861E threshold and end, green out and red in | table 3-2 | 300 cd in the middle of the green, nested rectangles to 90; red 10 | |
| L-861T taxiway edge, blue | table 3-3 | 2 cd from 0 to 6 degrees | |
| L-849 style E REIL | AC 150/5345-51B | 300 cd effective at night over 10 by 30 degrees, aimed 15 out and 10 up | 120 a minute, the pair together |
| PAPI box | AC 150/5345-28H figure 3-1 | 30,000 cd white in the middle by day, red half, 20% at night; red to white over 3 minutes of arc | |
| L-801A beacon | AC 150/5345-12F | 25,000 to 50,000 cd effective white, green 0.15 of it | 24 a minute, white and green, when it is seen depending on where from |
| L-810, L-864, L-865, dual, L-856 obstruction lights | AC 150/5345-43J | L-810 32.5 cd; L-864 2,000 cd effective; L-865 20,000 by day and twilight, 2,000 at night; L-856 270,000, 20,000 and 2,000 | 30 or 40 a minute, switched at the foot-candles of 3.4.4 |
| roadway head | rule, full cutoff | lumens by `road::lighting` | |
| bridge channel lights | 33 CFR 118.65 and 118.60, 33 CFR 84 annex I | 0.83 cd: seen at 2,000 yards | |
| position, anticollision | 14 CFR 23.1385 to 23.1401 | 40/30/5 cd forward, 20 aft, 400 cd effective, with the vertical factors | 50 a minute (strobes), 45 (beacon) |
| landing, taxi | rule | 100,000 and 25,000 cd, half at 5 and 12 degrees | |

Colours are each standard's chromaticity, brought into sRGB's gamut by
mixing with white of the same luminance where they lie outside it
(aviation green and blue do); whites are Planckian by Kim et al.'s fit.
A flash, a millisecond long, is drawn for 0.1 s at the intensity whose
effective intensity by Blondel and Rey's law is the standard's, so it
is the same at every frame rate. Glare is not seen as a flash is: the
veil goes as the illuminance at the eye, and what the eye takes in of a
flash is its effective intensity's light, so a flashing light's glare
is taken at the share D / (0.2 + D) of what it is drawn with, D the time
it is shown: exactly its effective intensity, in each mode (a strobe's
400 cd, an L-865's 20,000 by day and 2,000 at night), which
`glare_takes_a_flash_back_to_its_effective_intensity` checks. Each
mode's flash is shown for as long as it is drawn for, so an L-865 or
L-856 by day, under 100 ms, is shown for 0.1 s, at night for its night
flash. The eye adapts to a light at its mean, what it is drawn at over
the share of each period it shows (`Fixture::mean`). Palo Alto's beacon, 50,000 cd effective, 905 m
from the final of `kpao-final-night`, gives 0.061 lx at the eye, a veil
of 0.9 cd/m² at a degree and 0.04 at 3.5 degrees: as bright as the
city-lit sky behind it out to about 5 degrees, so it is drawn with a
glow that size and no disc. A light's phase is a hash of its place
on the noise lattice (stream `LIGHT_PHASE`); lights that flash together
share one. Each frame the page asks every light near enough what it
sends towards the camera in each of its control's modes, day, twilight
and night; the vertex shader picks the mode from the sky's light at the
light (half of what falls on level ground, as on a photocell facing
north), dims it by the haze, and draws a blur of 0.7 pixels, wider
where the light itself is, with the disability glare about it of CIE
146:2002's general glare equation, L / E = 10/θ³ + (5/θ² + 0.1 p/θ)
(1 + (A/62.5)⁴) + 0.0025 p, for an eye of 25 with brown irises (p = 0.5),
from a tenth of a degree out (inside it the light's own blur is drawn)
to where it is a hundredth of white or 160 pixels. A light is brought towards the camera by half a
metre and a hundredth of its distance, so that the ground drawn coarse
does not hide it, and is tested against depth without writing it.

- *Palo Alto's airport* (`landmark/src/aerodrome.rs`): every kind of
  light the FAA's record names, placed by AC 150/5340-30J, and blue
  taxiway edge lights along the mapped taxiways the lidar has the width
  of. The PAPI's boxes stand at the threshold crossing height over the
  tangent of the lowest on-course signal, 135 m in at 4 degrees less
  15 minutes; each box is aimed by table 7-3. Lights stand on the
  terrain the page draws.
- *Obstacles* (`surveyor/src/dof.rs`, `//assets/landmarks:obstacles`):
  every lit obstacle of the FAA's Digital Obstacle File in the bay
  area's box, 2,147 lights on 12,225 obstacles, by AC 70/7460-1N chapter
  5: red, dual, white medium and high intensity systems, with
  intermediate levels on towers over 150 ft.
- *The Dumbarton Bridge* (`landmark::girder::lights`): a roadway head
  under the end of each of its 73 poles' arms, and 33 CFR 118.65's
  channel lights under its longest span. The heads light the deck in
  the landmark's shader, as far as the deck sees the sky.
- *The aircraft's own* (`[[lights]]` in the model's record, written by
  `model.py`): position lights and strobes at the wing tips, the
  beacon, the tail light, landing and taxi lights, on two switches,
  N and H (Controls). The landing and taxi lights also light the ground
  and the landmarks they shine on (`spot_light`, common.wgsl). A
  light reaches only as far as its light still shows on the smoothest
  thing it falls on: by day a few tens of metres of road, and the page
  tells the terrain and the pavement, frame by frame, whether any of
  the ground drawn is within that (`render::Spot::ground`), and per
  fragment the distance is tested before anything else. From high, by
  day, the ground no longer works them out at all: 8.7 ms of a frame at
  bay-area-high on the user's Mac to 0.4. A building's glass, a mirror
  to them, reaches kilometres, and keeps them.

**Street lights** (`road/src/lighting.rs`, `render/shaders/roads.wgsl`).
The build reads each original way's `lit=yes`, `24/7`, `automatic` or
`no` for classes with a fixture schedule. Otherwise the presence of
buildings along the way determines whether it is lit. Municipal design
values are the midpoints of the published ranges for the corresponding
road class. An arterial has 12,000 lm heads with 165 ft between heads on
each side, modelled as alternate sides every 82.5 ft. Collectors have
10,000 lm heads every 205 ft and residential streets 6,000 lm every
350 ft on one side. These are fallback designs for the supported US
jurisdictions. [City of Albany, street lighting evaluation, pp. 22–24](https://www.albanyca.gov/files/assets/city/v/1/public-works/documents/albany-streetlighting-guidelines.pdf).

Ramps use a 0.8 foot-candle design and 180 ft spacing. The assumed
7.3 m width and 40% utilisation determine the head's lumens. The heads
are full cutoff and share a 3,000 K white. [Caltrans, Traffic Operations
Manual, chapter 205, part 1](https://dot.ca.gov/-/media/dot-media/programs/traffic-operations/documents/trafficops/202501-ch-205-part-1-roadway-lighting-a11y.pdf).

The terrain's shader works out, for every pixel near a lit road, the
illuminance of the heads along it, each head belonging to one
segment, pool by pool, lit on whatever is there. Where a pixel is long
beside the pools, along the road or across its band (the road and one
and a half mounting heights either side, where a full cutoff head's
light lands), it has instead the band's mean over the share of the
pixel the band covers, and farther the far field's mean of the lit
roads' heads over its cells: a few percent of a pool's luminance, not
the pool. And that mean is seen as points, not as an even band: from
afar a lit road is a chain of heads and pools, so its light, sent up
off ground of reflectance 0.1, is drawn with the land's points
(below). The report counts the lit ways and their lumens. They come on below 1.5 foot-candles on a surface
facing north, a rule.

**The land's light** (`paver/src/land.rs`). Kyba et al. (2021) measured
from space that a city's street lights are about a fifth of the light
it sends up. The rest, from windows, car parks, signs, is spread over
the map's buildings, car parks and commercial land, weighted by kind
per square metre: shops, offices, hotels and hospitals 1, industry
0.6, schools and the like 0.3, flats 0.1, houses 0.03, garages and
sheds 0.01, other buildings 0.05, car parks 1 and commercial land 0.3.
Each original mapped road supplies its local share. Its length times
head lumens divided by spacing gives its emitted lumens. Modelled ground
reflectance of 0.1 and the observed ratio 82/18 give an estimate of the
other light nearby. This is distributed among mapped emitters in the
same level-13 tile and its eight neighbours, with a separable 1, 2, 1
weight along each axis. Where all nine tiles lack emitters there is no
other light to draw. Each building block reads only its own light rates.
Trimming a bridge approach subsequently changes the road and its own
lamps where it meets the deck. It leaves the neighbourhood estimates intact. Each tile of roads carries a 64 by 64 grid of it, and
of the street lights of classes too fine for the tile, so a coarse
tile is as bright as its finer ones together. It is drawn as points,
not as a glow: each cell of the noise lattice the ground passes
through holds one light, at a hashed place and of an exponentially
drawn brightness whose mean is the cell's share; the lattice's octave
is the one whose lights are about two pixels apart, two octaves
cross-fading, and each light is a blur of 0.6 pixels in the picture
whatever the angle (`land_points`). So a town far off is a field of
points, as to an eye, and the mean over the ground is exactly the
land's exitance. Filmed, the points move with the ground; they do
not twinkle.

**Against the satellite.** `//assets/roads:roads_test` checks the
built tiles against what VIIRS's Day/Night Band sees of cities: the
light each tile's grid sends up, street lights off ground of
reflectance 0.1 and the land's own, as 3,000 K LED light (Ohno's
model) through the band's 500 to 900 nm with the CIE 1931 observer,
times 0.8 for the air, over a 750 m pixel. Tondelli et al. (2026) put
suburbs at 20 to 30 nW/cm²/sr and dense city centres above 50. The
test holds suburbs (Crescent Park, Midtown Palo Alto, Los Altos,
Waverly Park, Willow Glen) to 10 to 60 and downtown San José to 25 to
200. The five suburbs average 40.4 and downtown San José measures 108.9
in the model. The satellite and the estimate represent different hours: VIIRS passes at half past one in the morning, when some of
the light is off, and the Tucson estimate used here represents undimmed municipal lamps.

**The sky's glow and the eye.** The page makes a glow field around the
camera from the tiles of roads of one level, 9, whose grids of the
land's upward light, 64 cells a side, are 1.2 km cells
(`app/src/roads.rs`, `GLOW_LEVEL`): every one the field may reach is
fetched, and the picture is not complete without them. Made from
whichever tiles had arrived, the field, the sky's glow and the
exposure depended on what the page had fetched before, for this
scene or one set in the page before it, and a still came out a
little brighter or darker from one draw to the next. The field is
128 by 128 cells of 1 km on the heightfield's plane, and coarser levels each the mean of
four (`app/src/glowfield.rs`), kept in the heightfield's table below
its heights so that it takes no binding of its own: the meter's
pipeline is at WebGPU's default sixteen textures with it. The air above the land is lit from
below by it, as by level ground of that exitance, read at the level
whose cells are four times a point's height across, and scatters it
into every ray of the sky and the haze (`skyglow`, atmosphere.wgsl: 12
steps, single scattering, at sixteen wavelengths). The meter counts it
too: at night an eye over a city is lit from below, and the exposure
adapts to that as well as to the sky's light (meter.wgsl).

**What it costs**, from the gallery's records (`gallery/reference/gpu/`):

| | |
|---|---|
| lights drawn as points | 43 operations a fragment, two triangles a light, a flashing one between its flashes too, for its mean; their glare out to 160 pixels shades 42% of `kpao-final-night` and 144% of `kpao-runway-night`, whose chase camera is a dozen metres from the aircraft's lights |
| the terrain's shader | 5,272 operations as the budget counts them (4,380 before); the land's points, and the streets' light seen from afar, are two octaves of 27 cells, which the count takes once. None of it runs by day. |
| the sky and the haze | the glow's 12 steps in every ray of the sky-view table and the haze volume, 284 operations as counted, at night only |
| the meter | 825 operations (484 before): the brightest 2% of its points kept in order, the mean of what the lights add, and the light the surfaces write for it read beside their distance, which takes 12 bytes more a sample of the scene, 30 a pixel |
| memory | the glow field, 64 kB in the heightfield's table; a buffer of lights that grows to what a frame needs |
| downloads | 6.7 MB more of tiles of roads in all; 420 kB of obstacles, 21 kB for the airport, 16 kB for the bridge |

No device has timed it (Performance). `bay-area-night`, `kpao-final-night`,
`kpao-short-final-night`, `kpao-runway-night` and `dumbarton-dusk` are
the gallery's night and dusk scenes. Like every scene they are drawn
without the aircraft (Without the aircraft), and so without its
landing light, except `kpao-runway-night`, which is about the
aircraft's own lights and draws it.

## Credits

The page says whose work it is made from. A small "Credits" control at
the foot of the picture opens the Credits menu: every source the build
downloads with its licence, each opening a screen of who provides it,
its licence in full, what the simulator uses it for, how the build
changed it, and its links; and a row for the third-party Rust crates
linked into the page, which opens their list with their licences. A
licence's short name, for the list, is the build's (`SHORT` in
`credits/gather.py`); a licence without one fails the build. Its Close button and
Escape close it; like the other menus it holds the flight while open,
and it has no key. Beside the control, at all times, stand the credits
whose licence prescribes their words and wants them seen without anyone
looking for them: today OpenStreetMap's (Landmarks, "OpenStreetMap's
licence").

None of it is a list kept by hand in the page. The build gathers it,
`//credits:credits` (`credits/defs.bzl`), into `credits/credits.json`,
which the page fetches as it starts (`app/src/credits.rs`):

- **Sources.** Each module under `third_party/` has a credit record,
  `credits.toml`, beside its pins: a `[[source]]` for each thing it
  downloads, with `name`, `provider`, `licence`, `url` and `use`; the
  licence's own words, `licence_statement`, quoted from where they were
  read, `licence_source`, on the day, `licence_checked`; `licence_url`
  where the licence has a text; `changes`, how the build alters it,
  where the licence asks that be said; and `attribution` with
  `attribution_url` where the licence prescribes the credit's words:
  those are what the page keeps on screen. A module nothing of which
  reaches the page (Chrome, which draws the tests) says so instead,
  `not_in_page = "why"`. `credits/gather.py` documents the format and
  refuses a record with a field missing or unknown.
- **Crates.** An aspect walks what the page's wasm links, as it is
  built for wasm32, and reads each crate's name, version and licence
  from its own `Cargo.toml`. Procedural macros and build scripts are not
  linked and not listed; nor is Rust's standard library (MIT or Apache
  2.0), which is not a crate of the lockfile. The licences are named,
  their texts are not reproduced.

**To add a source:** write `third_party/<module>/credits.toml`, export
it from the module's `BUILD.bazel` (`exports_files(["credits.toml"])`),
and list `@<module>//:credits.toml` in `//credits:credits`.
`//credits:credits_test` fails for any module the root `MODULE.bazel`
takes from `third_party/` whose record is not gathered, and says this.
It also holds every source's licence to the list in `credits/check.py`,
`LICENCES`, each with the address of its text and whether it requires
that changes be indicated: a licence nobody read, a placeholder, a
statement that quotes nothing of the source, cannot pass
(`//credits:check_test`). `//app:credits_test` opens the menu in the
page and finds OpenStreetMap and the elevation data in it.

Not in the credits: published work the code cites (papers, standards,
handbooks), which is cited where it is used; the aircraft's figures,
which are entered from their handbooks and downloaded from nowhere
(`assets/aircraft/README.md`); and tools that only run during the build
(Blender, Chrome, the toolchains).

**Licences, as read on 2026-11-27.** Each record quotes its source. What
follows is how this repository's authors read them; it is not legal
advice.

- *Share-alike.* The CIE colour-matching functions are under CC BY-SA
  4.0 (the data set's own metadata). The build does not ship the table:
  it integrates it into the atmosphere's colour weights
  (`assets/sky/atmosphere.json`) and the stars' colours
  (`assets/sky/stars.bin`). Our reading is that numbers computed from it
  are not an adaptation of the table, so the share-alike condition does
  not reach those files, nor the terrain, which the CIE data does not
  touch. If they were adaptations, those two files would have to be
  offered under CC BY-SA 4.0 too. OpenStreetMap's share-alike is
  covered under "OpenStreetMap's licence".
- *Indicating changes.* CC BY 4.0 (TSIS-1) and CC BY-SA 4.0 (CIE) ask
  that modifications be indicated, and the USGS's metadata obliges
  anyone who modifies 3DEP data to describe how. The menu shows each
  record's `changes`. Neither CC licence prescribes words to keep on
  screen, so the menu is enough for them, as we read section 3(a)(2)
  ("in any reasonable manner based on the medium").
- *No licence stated.* Four sources state none. They are open
  questions, and no data set has been swapped for them:
  - The Bright Star Catalogue (CDS V/50). NASA's HEASARC says that Yale
    University Observatory or the authors may still hold its copyright,
    and that it can say nothing on use beyond research. Facts such as
    positions and magnitudes are not protected by copyright in the US,
    but a selection and arrangement can be, and the EU protects
    databases in their own right. Gaia DR3 (ESA, "open and free to use,
    provided credit is given to 'ESA/Gaia/DPAC'") is the clearly
    licensed alternative to look at, though ESA's archive terms name CC
    BY-NC 3.0 IGO for hosted data, and that needs settling first.
  - The ozone cross-sections of Serdyuchenko and Gorshelev (University
    of Bremen). Measurements, published with the papers of Atmos. Meas.
    Tech. 7 (2014). Written permission from the group would settle it.
  - The 2010 USGS lidar of San Francisco, as NOAA carries it. It is a
    USGS 3DEP survey flown by a contractor; its metadata says "Access
    Constraints: None" and nothing more. The build uses it only in tests: nothing of it reaches the page.

  - The 2020 Santa Clara County lidar distributed by NOAA lists no access
    constraints. Its use constraints describe accuracy and temporal changes.
    The survey metadata gives no explicit licence.

## Layout

| To find | Open |
|---|---|
| Flight dynamics, aircraft systems, and model tests | [Flight model](sim/), [flight tests](flightlab/), [aircraft data](assets/aircraft/README.md) |
| Controls, flight state, and instruments | [Controls](input/), [flight session](session/), [instruments](app/src/instruments.md) |
| Native program and Steam Deck installation | [Native guide](native/README.txt), [Steam Deck guide](deck/README.txt) |
| Browser application and public site | [Application](app/), [web files](web/), [server](server/), [deployment guide](deploy/README.md) |
| Coordinate systems and elevation data | [Geodesy](geodesy/), [tile formats](terrain/), [tile generator](tiler/) |
| Airports, buildings, bridges, and roads | [Source assets](assets/), [survey tools](surveyor/), [landmark models](modeller/), [road tiles](paver/) |
| Sky, clouds, lights, and sound | [Sky](sky/), [clouds](clouds/), [lights](lights/), [sound](sound/) |
| Graphics and visual tests | [Scene](scene/), [renderer](render/), [gallery](gallery/), [performance data](perf/) |
| Data sources and licences | [Source records](third_party/), [credits](credits/) |
| Development rules | [Contributor guide](CONTRIBUTING.md), [project rules](CLAUDE.md) |
