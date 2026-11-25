// The stars: each a few pixels' blur at infinity, behind everything,
// added to the sky. Their light is dimmed by the air on its way down,
// and the sky's own light, which the sky pass has already drawn, hides
// them by day.

struct StarIn {
    // Unit vector in the mean equator and equinox of J2000.0, at the
    // date of the flight.
    @location(0) direction: vec3f,
    // Illuminance outside the atmosphere, lx.
    @location(1) illuminance: vec3f,
}

struct VsOut {
    @builtin(position) clip: vec4f,
    // Where in the blur, in pixels from its centre.
    @location(0) offset: vec2f,
    // The luminance at the blur's centre, cd/m².
    @location(1) peak: vec3f,
}

// The blur's standard deviation and half the quad's width, pixels.
const SIGMA = 0.7;
const REACH = 2.5;

@vertex
fn vs(@builtin(vertex_index) index: u32, star: StarIn) -> VsOut {
    let corners = array(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0), vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0));
    let corner = corners[index];
    let dir = frame.celestial * star.direction;
    var clip = frame.view_proj * vec4f(dir, 0.0);
    let r = camera_radius();
    let mu = dot(dir, frame.up.xyz);
    // Below the horizon, or behind the camera: nowhere.
    if mu < horizon_mu(r, ground_radius()) || clip.w <= 0.0 {
        return VsOut(vec4f(2.0, 2.0, 0.0, 1.0), vec2f(0.0), vec3f(0.0));
    }
    let offset = corner * REACH;
    clip = vec4f(clip.xy + offset * 2.0 / frame.viewport.xy * clip.w, BEHIND * clip.w, clip.w);
    let through = transmittance_to_top(r - ground_radius(), mu);
    // A Gaussian blur gathers 2π σ² pixels' worth of its peak.
    let peak = star.illuminance * through / (2.0 * PI * SIGMA * SIGMA * frame.viewport.z);
    return VsOut(clip, offset, peak);
}

@fragment
fn fs(in: VsOut) -> FsOut {
    let weight = exp(-dot(in.offset, in.offset) / (2.0 * SIGMA * SIGMA));
    return fs_out_behind(in.peak * weight);
}
