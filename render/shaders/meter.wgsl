// The light meter, in one pixel read back for the exposure of the frames
// to come (render/src/metering.rs makes the exposure from it):
//
// - in red and green, the picture's log-average luminance, cd/m²: the
//   mean of the logarithm of luminance over a grid of points across the
//   scene (Reinhard et al., "Photographic Tone Reproduction for Digital
//   Images", SIGGRAPH 2002), what the eye looking at it adapts to;
// - in blue and alpha, the illuminance where the camera is, lx, on a
//   level surface facing up, from the sun, the moon and the sky through
//   the air (`lighting` in common.wgsl) and the clouds, not counting
//   hills that shade the camera: what an incident-light meter held up in the open reads.
//
// Each is log2, in two bytes: the high one and what is left.

// The scene, with the clouds over it, is read through composite.wgsl.

// The range of log2 values a reading can have: from starlight to the
// sun's disc.
const LOWEST = -24.0;
const RANGE = 48.0;

fn bytes(log2_value: f32) -> vec2f {
    let v = clamp((log2_value - LOWEST) / RANGE, 0.0, 1.0) * 255.0;
    let high = floor(v);
    return vec2f(high / 255.0, v - high);
}

@fragment
fn fs() -> @location(0) vec4f {
    // The picture.
    let size = vec2f(textureDimensions(scene));
    let columns = 48u;
    let rows = 27u;
    var sum = 0.0;
    for (var j = 0u; j < rows; j++) {
        for (var i = 0u; i < columns; i++) {
            let at = vec2i((vec2f(f32(i), f32(j)) + 0.5) / vec2f(f32(columns), f32(rows)) * size);
            let c = composited_unmatched(at);
            sum += log2(max(dot(c, vec3f(0.2126, 0.7152, 0.0722)), 1e-12));
        }
    }
    let picture = sum / f32(columns * rows) - log2(frame.exposure.x);

    // The light where the camera is.
    let up = frame.up.xyz;
    let light = lighting(camera_radius() - ground_radius(), up);
    // The sun as far as the clouds let it through to the aircraft, where
    // the camera is (`clouds.aircraft`, 1 without clouds).
    let e = light.sun * clouds.aircraft.x * max(dot(up, frame.sun_dir.xyz), 0.0) + light.moon * max(dot(up, frame.moon_dir.xyz), 0.0)
        + light.sky;
    let incident = log2(max(dot(e, vec3f(0.2126, 0.7152, 0.0722)), 1e-12));
    return vec4f(bytes(picture), bytes(incident));
}
