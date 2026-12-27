// Where the terrain hides the sun: for every point of the heightfield
// around the camera, how far above the ground a point there must be to
// see the sun's centre over the terrain towards it. Marched every frame,
// so that the shadows follow the sun, but in a clear sky only a band of
// its rows (render/src/sun_shadow.rs); `terrain_shadow` in common.wgsl
// reads it.
//
// The heightfield is two levels of HEIGHTFIELD_SIZE by HEIGHTFIELD_SIZE
// heights above the ellipsoid, one above the other: a fine one around
// the camera and a coarse one over a wider area, both on a plane
// tangent to the ellipsoid at their origin (render/src/lib.rs,
// `Heightfield`). The march follows the sun's ray over the curved
// earth: a ray leaving a point at elevation θ is s tan θ + s² / 2R above
// it after s metres.
//
// The second channel is how much of the sun the clouds let through to
// the ground there: the optical depth of the cloud along the sun's ray
// from the ground up through every layer, marched in CLOUD_SHADOW_STEPS
// steps, of the clouds' columns without their billows or detail, their
// edges as soft as a step is long (`cloud_extinction_shape`). `cloud_shadow` in common.wgsl
// reads it.

const CLOUD_SHADOW_STEPS = 6u;

// The clouds' transmittance to the sun from a point `p` from the
// camera, `z` m above sea level, the sun `sin_e` above its horizon.
fn clouds_to_sun(p: vec3f, z: f32, sin_e: f32) -> f32 {
    if !cloud_any() {
        return 1.0;
    }
    let extent = cloud_extent();
    let s = max(sin_e, 0.02);
    let a = max(extent.x - z, 0.0) / s;
    let b = min(max(extent.y - z, 0.0) / s, 80000.0);
    if b <= a {
        return 1.0;
    }
    let sun = frame.sun_dir.xyz;
    let dt = (b - a) / f32(CLOUD_SHADOW_STEPS);
    var tau = 0.0;
    for (var k = 0u; k < CLOUD_SHADOW_STEPS; k++) {
        let q = p + sun * (a + (f32(k) + 0.5) * dt);
        tau += cloud_extinction_shape(q, cloud_height_of(q), cloud_weather(q), dt, 0.0, CLOUD_SHADOW) * dt;
        // Extinction is nonnegative. At this depth even the remaining
        // upper bound exp(-18) rounds to zero in the rgba16float table.
        if tau >= 18.0 {
            return 0.0;
        }
    }
    return exp(-tau);
}

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let level = select(0u, 1u, at.y >= HEIGHTFIELD_SIZE);
    let texel = vec2i(i32(at.x), i32(at.y) - i32(level) * i32(HEIGHTFIELD_SIZE));
    let spacing = HEIGHTFIELD_SPACING[level];
    let plane = (vec2f(texel) + 0.5 - 0.5 * HEIGHTFIELD_SIZE) * spacing;
    let radius = frame.field_up.w;
    // The sun as seen from this point: its zenith leans from the
    // origin's by the distance over the radius.
    let up = normalize(frame.field_up.xyz + (plane.x * frame.field_east.xyz + plane.y * frame.field_north.xyz) / radius);
    let sun = frame.sun_dir.xyz;
    let sin_e = dot(sun, up);
    let toward = vec2f(dot(sun, frame.field_east.xyz), dot(sun, frame.field_north.xyz));
    let level_length = length(toward);
    // The ground here, kept in the third channel for what stands on it
    // away from the camera (`above_ground`, common.wgsl).
    let ground = height_at(level, vec2f(texel) + 0.5);
    if sin_e < -0.02 {
        // Below this point's horizon: the earth itself is in the way.
        return vec4f(1e4, 0.0, ground, 1.0);
    }
    // The ground here relative to the camera, on the curved earth.
    let point = frame.field_origin.xyz + plane.x * frame.field_east.xyz + plane.y * frame.field_north.xyz
        + frame.field_up.xyz * (ground + frame.field_origin.w - dot(plane, plane) / (2.0 * radius));
    let clouded = clouds_to_sun(point, cloud_height_of(point), sin_e);
    let tan_e = sin_e / max(sqrt(max(1.0 - sin_e * sin_e, 0.0)), 1e-4);
    let step = toward / max(level_length, 1e-6);
    var needed = -1e4;
    let steps = 96;
    for (var k = 1; k <= steps; k++) {
        let s = f32(k) * spacing;
        let h = height_at(level, vec2f(texel) + 0.5 + step * f32(k));
        needed = max(needed, h - s * tan_e - s * s / (2.0 * radius));
    }
    return vec4f(needed - ground, clouded, ground, 1.0);
}

// The heightfield's height at a point of a level, in texels from its
// corner, between its heights, clamped to its edge. Relative to the
// field's reference height, which a difference does not need.
fn height_at(level: u32, at: vec2f) -> f32 {
    let size = HEIGHTFIELD_SIZE;
    let c = clamp(at, vec2f(0.5), vec2f(size - 0.5));
    let uv = vec2f(c.x / size, (c.y + f32(level) * size) / HEIGHTFIELD_ROWS);
    return textureSampleLevel(heightfield, lut_sampler, uv, 0.0).r;
}
