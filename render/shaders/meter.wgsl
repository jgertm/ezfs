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
// lights throw, nor the lights' cores and veils. Read as written, not
// from the colour, so that no exposure changes it but by its scale.
fn world(at: vec2i, highlights: bool) -> f32 {
    let c = clouds_at(at);
    let m = textureLoad(scene_distance, at, 0);
    // The glare beyond the lights' own quads, at its mean (composite.wgsl).
    let seen = select(m.g + glare_at(at).a, max(m.g - m.b - max(m.a - 1.0, 0.0), 0.0), highlights);
    return seen * c.a + dot(c.rgb, vec3f(0.2126, 0.7152, 0.0722));
}

// What the lights add at a point that the eye adapts to, exposed: their
// veils and the ground the aircraft's own lights light, with the clouds'
// transmittance over it.
fn veiled(at: vec2i) -> f32 {
    return (textureLoad(scene_distance, at, 0).b + glare_at(at).a) * clouds_at(at).a;
}

@fragment
fn fs(@builtin(position) at_pixel: vec4f) -> @location(0) vec4f {
    if at_pixel.x > 1.0 {
        return highlight();
    }
    // The picture.
    let size = vec2f(textureDimensions(scene_distance));
    let columns = 48u;
    let rows = 27u;
    var sum = 0.0;
    for (var j = 0u; j < rows; j++) {
        for (var i = 0u; i < columns; i++) {
            let at = vec2i((vec2f(f32(i), f32(j)) + 0.5) / vec2f(f32(columns), f32(rows)) * size);
            sum += log2(max(world(at, false), 1e-12));
        }
    }
    let picture = sum / f32(columns * rows) - log2(frame.exposure.x);

    // The light where the camera is.
    let incident = log2(max(camera_incident(), 1e-12));
    return vec4f(bytes(picture), bytes(incident));
}

// The second pixel: in red and green, the log-average luminance of the
// brightest HIGHLIGHTS of the same grid of points, log2 of cd/m². An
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
    let size = vec2f(textureDimensions(scene_distance));
    let columns = 48u;
    let rows = 27u;
    // The brightest so far, brightest first.
    var top: array<f32, HIGHLIGHT_POINTS>;
    for (var n = 0u; n < HIGHLIGHT_POINTS; n++) {
        top[n] = LOWEST;
    }
    for (var j = 0u; j < rows; j++) {
        for (var i = 0u; i < columns; i++) {
            let at = vec2i((vec2f(f32(i), f32(j)) + 0.5) / vec2f(f32(columns), f32(rows)) * size);
            let without = world(at, true);
            var l = clamp(log2(max(without, 1e-12)) - log2(frame.exposure.x), LOWEST, LOWEST + RANGE);
            if l <= top[HIGHLIGHT_POINTS - 1u] {
                continue;
            }
            // Into its place, the rest moved down one.
            for (var n = 0u; n < HIGHLIGHT_POINTS; n++) {
                if l > top[n] {
                    let was = top[n];
                    top[n] = l;
                    l = was;
                }
            }
        }
    }
    var sum = 0.0;
    for (var n = 0u; n < HIGHLIGHT_POINTS; n++) {
        sum += top[n];
    }
    // What the lights add where the eye looks, the middle of the
    // picture: the mean over the fovea's 2 degrees, in 7 by 7 points.
    let centre = 0.5 * size;
    let degree = 1.0 / degrees(sqrt(frame.viewport.z));
    var lights = 0.0;
    for (var j = 0; j < 7; j++) {
        for (var i = 0; i < 7; i++) {
            let at = vec2i(centre + (vec2f(f32(i), f32(j)) / 3.0 - 1.0) * degree);
            lights += veiled(at);
        }
    }
    let lit = log2(max(lights / 49.0, 1e-12)) - log2(frame.exposure.x);
    return vec4f(bytes(sum / f32(HIGHLIGHT_POINTS)), bytes(lit));
}

// Whether the lights' glare was drawn this frame: not where no light's
// could be seen (`glare_drawn`, composite.wgsl; the frame's uniform).
fn glare_drawn() -> bool {
    return frame.glare_weights[0].x > 0.5;
}

// Whether the clouds were drawn this frame: not for a clear sky
// (composite.wgsl).
fn clouds_drawn() -> bool {
    return cloud_any();
}
