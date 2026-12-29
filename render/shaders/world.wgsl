// The sky, drawn as one full-screen triangle behind everything else: at
// the farthest depth there is, after the rest of the scene, so that only
// the pixels nothing else covered are shaded. The sky itself comes from
// the sky-view table; the sun's and the moon's discs are drawn here.

struct VsOut {
    @builtin(position) position: vec4f,
    @location(0) ndc: vec2f,
}

@vertex
fn vs(@builtin(vertex_index) index: u32) -> VsOut {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u)) * 2.0 - 1.0;
    return VsOut(vec4f(corner, BEHIND, 1.0), corner);
}

// How much of a pixel looking along `dir` a disc of angular radius
// `radius` around `centre` covers. The sky is shaded once a pixel, not
// once a sample, so its discs are smoothed here over a pixel's width, or
// the moon, a few pixels across, would be a block of them.
fn in_disc(dir: vec3f, centre: vec3f, radius: f32) -> f32 {
    // The sine of the angle from the centre, which keeps its precision
    // at small angles where the cosine does not.
    let off = length(cross(dir, centre));
    let pixel = sqrt(frame.viewport.z);
    return (1.0 - smoothstep(radius - 0.5 * pixel, radius + 0.5 * pixel, off)) * step(0.0, dot(dir, centre));
}

// Whether `in_disc` may be more than 0. Its bound, the cosine of twice the
// angle that the disc and a pixel reach and some for the rounding, is wide.
fn near_disc(dir: vec3f, centre: vec3f, radius: f32) -> bool {
    let reach = radius + sqrt(frame.viewport.z);
    return dot(dir, centre) > 1.0 - 2.0 * reach * reach - 1e-3;
}

// The moon's luminance in a direction within its disc, cd/m²: the
// Lommel-Seeliger law, μ0 / (μ0 + μ), which gives the full moon its
// flat look, scaled so that the disc gives the moon's illuminance
// (`moon_light.w`, from `sky::moon_illuminance`).
fn moon_disc(dir: vec3f) -> vec3f {
    let centre = frame.moon_dir.xyz;
    let radius = frame.moon_dir.w;
    // Where on the disc, as a fraction of its radius, and the normal of
    // the sphere there.
    var q = (dir - centre * dot(dir, centre)) / sin(radius);
    // Within the pixel at its edge, the edge itself.
    q = q / max(length(q), 1.0);
    let mu = sqrt(max(1.0 - dot(q, q), 0.0));
    let normal = q - centre * mu;
    let mu0 = max(dot(normal, frame.sun_dir.xyz), 0.0);
    return frame.moon_light.xyz * frame.moon_light.w * mu0 / max(mu0 + mu, 1e-4);
}

// The sky behind an aircraft in a studio (`terrain=sky`): the clear sky
// away from the sun, from low at the foot of the picture to higher at its
// top, wherever the camera looks. Every view then has the same.
fn backdrop(y: f32) -> vec3f {
    let height = mix(0.06, 0.3, y * 0.5 + 0.5);
    let level = frame.sun_dir.xyz - dot(frame.sun_dir.xyz, frame.up.xyz) * frame.up.xyz;
    return height * frame.up.xyz - sqrt(1.0 - height * height) * level / max(length(level), 1e-4);
}

@fragment
fn fs(in: VsOut) -> FsOut {
    let ray = normalize(
        frame.cam_forward.xyz + in.ndc.x * frame.cam_right.xyz + in.ndc.y * frame.cam_up.xyz,
    );
    if tuned(TUNED_SKY_ALL_ROUND) {
        // The meter takes it for black: the daylight at the camera then
        // sets the exposure (metering.rs), the same in every view.
        return FsOut(exposed(sky_luminance(backdrop(in.ndc.y))), vec4f(FARTHEST_LOG2, 0.0, 0.0, 1.0));
    }
    let sky = sky_luminance(ray);
    // Nearly all of the sky has neither disc.
    if !near_disc(ray, frame.sun_dir.xyz, frame.sun_dir.w) && !near_disc(ray, frame.moon_dir.xyz, frame.moon_dir.w) {
        return fs_out_behind_stored(compressed(sky));
    }
    // The discs, seen through the air, where the ground is not in the way.
    let r = camera_radius();
    let mu = dot(ray, frame.up.xyz);
    let open = step(horizon_mu(r, ground_radius()), mu);
    let through = transmittance_to_top(r - ground_radius(), mu) * open;
    let moon = in_disc(ray, frame.moon_dir.xyz, frame.moon_dir.w);
    let sun = in_disc(ray, frame.sun_dir.xyz, frame.sun_dir.w) * (1.0 - moon);
    let sun_luminance = frame.sun_light.xyz / (PI * frame.sun_dir.w * frame.sun_dir.w);
    // Each disc is far brighter than white, so a pixel it only partly
    // covers is mixed as it will be shown, compressed: as the samples of
    // a pixel are averaged (`exposed` in common.wgsl).
    let stored = compressed(sky) * (1.0 - sun - moon)
        + compressed(sky + sun_luminance * through) * sun
        + compressed(sky + moon_disc(ray) * through) * moon;
    return fs_out_behind_stored(stored);
}
