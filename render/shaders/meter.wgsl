// The light meter, in one pixel read back for the exposure of the frames
// to come (render/src/metering.rs makes the exposure from it):
//
// - in red and green, the picture's log-average luminance, cd/m²: the
//   mean of the logarithm of luminance over a grid of points across the
//   scene (Reinhard et al., "Photographic Tone Reproduction for Digital
//   Images", SIGGRAPH 2002), what the eye looking at it adapts to;
// - in blue and alpha, the illuminance where the camera is, lx
//   (`camera_incident` in common.wgsl): what an incident-light meter
//   held up in the open reads.
//
// Each is log2, in two bytes: the high one and what is left.

// The clouds over the scene are read through composite.wgsl.

// The scene's distance target, resolved: log2 of the distance, the
// world's metered luminance, what of it the eye adapts to apart, and 1
// plus the lights' cores (`distance_out` and `fs_out_light`,
// common.wgsl).
@group(1) @binding(4) var scene_distance: texture_2d<f32>;

// What the meter reads, a texel a cell of the grid (`CELLS` below): in
// red the cell's mean luminance, exposed, without what the highlights
// leave out; in green its middle's, all of it; and in the first texel of
// the row below them, in red, the lights' veil where the eye looks. The
// meter's own pass reads these alone, the scene, the clouds and the
// glare having been read for them: so that neither pass has more than
// the 16 textures WebGPU allows a stage by default.
@group(1) @binding(5) var meter_cells: texture_2d<f32>;

// The grid the meter reads, across the picture: the target of `CELLS`
// is as large (render/src/gpu.rs, `METER_GRID`).
const COLUMNS = 48u;
const ROWS = 27u;
// Samples a side within a cell for its mean.
const CELL_SAMPLES = 8u;

// The cells a read of the grid asks for at once, a divisor of
// `COLUMNS`. One pixel reads the whole grid: read a cell at a time,
// each read waits for the one before it.
const BATCH = 8u;

fn batch(i: u32, j: u32) -> array<vec4f, BATCH> {
    let at = vec2i(i32(i), i32(j));
    return array<vec4f, BATCH>(
        textureLoad(meter_cells, at, 0),
        textureLoad(meter_cells, at + vec2i(1, 0), 0),
        textureLoad(meter_cells, at + vec2i(2, 0), 0),
        textureLoad(meter_cells, at + vec2i(3, 0), 0),
        textureLoad(meter_cells, at + vec2i(4, 0), 0),
        textureLoad(meter_cells, at + vec2i(5, 0), 0),
        textureLoad(meter_cells, at + vec2i(6, 0), 0),
        textureLoad(meter_cells, at + vec2i(7, 0), 0),
    );
}

// The range of log2 values a reading can have: from starlight to the
// sun's disc.
const LOWEST = -24.0;
const RANGE = 48.0;

fn bytes(log2_value: f32) -> vec2f {
    let v = clamp((log2_value - LOWEST) / RANGE, 0.0, 1.0) * 255.0;
    let high = floor(v);
    return vec2f(high / 255.0, v - high);
}

// The world's luminance at a point, exposed: what the surfaces there
// show (`distance_out`, common.wgsl), the land's lights at their mean,
// the lights drawn as points at their mean over their flashes, with the
// clouds laid over it (`laid_over`, composite.wgsl); and, for
// `highlights`, without the light the aircraft's own landing and taxi
// lights throw, nor the lights' cores and veils, nor what shines over it
// with the rotors' discs: Air Combat's tracers, flashes and fire are
// shares of the picture's white (effects.wgsl), brighter the darker it is
// exposed, and `highlights` would follow them for ever. Read as written,
// not from the colour, so that no exposure changes it but by its scale.
fn world(at: vec2i, highlights: bool) -> f32 {
    let c = clouds_at(at);
    let m = textureLoad(scene_distance, at, 0);
    // The glare beyond the lights' own quads, at its mean (composite.wgsl).
    let seen = select(m.g + glare_at(at).a, max(m.g - m.b - max(m.a - 1.0, 0.0), 0.0), highlights);
    // The rotors' discs over it all.
    let d = disc_at(at);
    let y = vec3f(0.2126, 0.7152, 0.0722);
    return (seen * c.a + dot(c.rgb, y)) * (1.0 - d.a) + select(dot(d.rgb, y), 0.0, highlights);
}

// What the lights add at a point that the eye adapts to, exposed: their
// veils and the ground the aircraft's own lights light, with the clouds'
// transmittance over it.
fn veiled(at: vec2i) -> f32 {
    return (textureLoad(scene_distance, at, 0).b + glare_at(at).a) * clouds_at(at).a * (1.0 - disc_at(at).a);
}

#if CELLS
// Each cell's mean luminance, as `highlight` reads it, from 8 by 8 points
// across it: the brightest cells, not the brightest single pixels, so
// that how a city's light falls into pixels, which a coarser level of
// its tiles changes, does not set the exposure; nor does whether one of
// the grid's points lands on a lit window or beside it.
@fragment
fn fs(@builtin(position) at_pixel: vec4f) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(scene_distance));
    let cell = size / vec2f(f32(COLUMNS), f32(ROWS));
    let here = vec2u(at_pixel.xy);
    // The row below the grid: the lights' veil where the eye looks, the
    // middle of the picture, the mean over the fovea's 2 degrees in 7 by
    // 7 points (`highlight`).
    if here.y >= ROWS {
        if here.x > 0u {
            return vec4f(0.0);
        }
        let centre = 0.5 * size;
        let degree = 1.0 / degrees(sqrt(frame.viewport.z));
        var lights = 0.0;
        for (var j = 0; j < 7; j++) {
            for (var i = 0; i < 7; i++) {
                let at = vec2i(centre + (vec2f(f32(i), f32(j)) / 3.0 - 1.0) * degree);
                lights += veiled(at);
            }
        }
        return vec4f(lights / 49.0, 0.0, 0.0, 1.0);
    }
    let corner = vec2f(here) * cell;
    var sum = 0.0;
    for (var b = 0u; b < CELL_SAMPLES; b++) {
        for (var a = 0u; a < CELL_SAMPLES; a++) {
            let at = vec2i(corner + (vec2f(f32(a), f32(b)) + 0.5) / f32(CELL_SAMPLES) * cell);
            sum += world(at, true);
        }
    }
    // And the middle's, all of it, which the picture's log-average is of
    // (`fs` below): the same point of the cell it always read.
    let middle = world(vec2i(corner + 0.5 * cell), false);
    return vec4f(sum / f32(CELL_SAMPLES * CELL_SAMPLES), middle, 0.0, 1.0);
}
#else
@fragment
fn fs(@builtin(position) at_pixel: vec4f) -> @location(0) vec4f {
    if at_pixel.x > 1.0 {
        return highlight();
    }
    // The picture: the log-average over the grid's middles.
    var sum = 0.0;
    for (var j = 0u; j < ROWS; j++) {
        for (var i = 0u; i < COLUMNS; i += BATCH) {
            let cells = batch(i, j);
            for (var k = 0u; k < BATCH; k++) {
                sum += log2(max(cells[k].g, 1e-12));
            }
        }
    }
    let picture = sum / f32(COLUMNS * ROWS) - log2(frame.exposure.x);

    // The light where the camera is.
    let incident = log2(max(camera_incident(), 1e-12));
    return vec4f(bytes(picture), bytes(incident));
}
#endif

// The second pixel: in red and green, the log-average luminance of the
// brightest HIGHLIGHTS of the grid's cells, each its mean (`CELLS`), log2
// of cd/m². An
// average of the brightest, not a histogram's bin: it moves as little
// as the points do, so that a picture whose brightest points come back
// a little different at another exposure (their light is stored
// compressed, in 16-bit floats) still has an exposure that reads as
// asking for itself. In blue and alpha, the luminance the lights add
// where the eye looks, the middle of the picture, log2 of cd/m²: the
// veils of the lights drawn as points (at their mean over their
// flashes) and the ground the aircraft's own landing and taxi lights
// light, over the fovea's 2 degrees. The eye adapts to the background
// and the veil at its fixation point, as the disability glare
// equations have it (CIE 146), however dark the rest of the picture
// (`render::metering::adapting_luminance`). Not a mean over the
// picture: a light's core, a few pixels wide, would count for the
// share of the picture one of the meter's sparse points stands for.
const HIGHLIGHT_POINTS = 26u; // HIGHLIGHTS of the 48 by 27 points

fn highlight() -> vec4f {
    let columns = COLUMNS;
    let rows = ROWS;
    // The brightest so far, brightest first.
    var top: array<f32, HIGHLIGHT_POINTS>;
    let exposure = log2(frame.exposure.x);
    for (var n = 0u; n < HIGHLIGHT_POINTS; n++) {
        top[n] = LOWEST;
    }
    for (var j = 0u; j < rows; j++) {
        for (var i = 0u; i < columns; i += BATCH) {
            let cells = batch(i, j);
            for (var k = 0u; k < BATCH; k++) {
                var l = clamp(log2(max(cells[k].r, 1e-12)) - exposure, LOWEST, LOWEST + RANGE);
                if l <= top[HIGHLIGHT_POINTS - 1u] {
                    continue;
                }
                // Into its place, the rest moved down one: without a
                // branch, so that the loop unrolls and `top` is held in
                // registers, not in memory.
                for (var n = 0u; n < HIGHLIGHT_POINTS; n++) {
                    let was = top[n];
                    top[n] = max(was, l);
                    l = min(was, l);
                }
            }
        }
    }
    var sum = 0.0;
    for (var n = 0u; n < HIGHLIGHT_POINTS; n++) {
        sum += top[n];
    }
    // What the lights add where the eye looks, the middle of the
    // picture: the mean over the fovea's 2 degrees, in 7 by 7 points,
    // which the cells' pass worked out.
    let lights = textureLoad(meter_cells, vec2i(0, i32(ROWS)), 0).r;
    let lit = log2(max(lights, 1e-12)) - log2(frame.exposure.x);
    return vec4f(bytes(sum / f32(HIGHLIGHT_POINTS)), bytes(lit));
}

// Whether the lights' glare was drawn this frame: not where no light's
// could be seen (`glare_drawn`, composite.wgsl; the frame's uniform).
fn glare_drawn() -> bool {
    return frame.glare_weights[0].x > 0.5;
}

// Whether the rotors' discs may be at a pixel (`disc_at`): drawn this
// frame, and it within their rectangle. Read at every point the meter
// reads, they cost the M1 Pro 0.35 ms a frame.
fn disc_here(pixel: vec2i) -> bool {
    let p = vec2f(pixel);
    return frame.tuning.y > 0u && all(p >= frame.disc_rect.xy) && all(p <= frame.disc_rect.zw);
}

// Whether the clouds were drawn this frame: not for a clear sky
// (composite.wgsl).
fn clouds_drawn() -> bool {
    return cloud_any();
}
