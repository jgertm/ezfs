// How much rain is between the camera and each place about it, and what
// light is in it, drawn every frame that the clouds can rain: a column for
// each direction, a row for each distance along the ground. The rain under a
// cloud is the same at all heights, so one map of the ground serves every ray
// (rain_along.wgsl): what it meets is the difference of two reads.
//
// `fs_cells` finds the rain of each row by itself, and `fs_map` adds the rows
// up. The map's first third has the optical depth of the rain from the camera
// to there along the ground, the same with each part times its distance, km,
// and the same with each part times how much of the sun's light the clouds let
// through to it. The second has the light in the rain there from all but the
// sun, and whether the moon takes the sun's place; the last has the sun's
// light above the clouds, or the moon's. Both are exposed: a 16-bit float
// ends at 65,504, and the sun's light in lx does not.

// How deep in the clouds the sun's ray to the rain is looked at, m.
const RAIN_SHADE = 900.0;

// The place `far` m ahead along the ground, at `height` m above the sea.
fn rain_place(ahead: vec3f, far: f32, height: f32) -> vec3f {
    let above = ahead * far;
    return above + cloud_up_at(above) * (height - cloud_height_of(above));
}

// The direction of a column, along the ground.
fn rain_ahead(x: f32) -> vec3f {
    let azimuth = x / RAIN_MAP.x * 2.0 * PI;
    return clouds.grid_north.xyz * cos(azimuth) + clouds.grid_east.xyz * sin(azimuth);
}

// The light in the rain `far` m ahead, half way up to the clouds.
fn rain_lit(ahead: vec3f, far: f32) -> Lit {
    let height = 0.5 * max(rain_top(), 0.0);
    return cloud_lit(rain_place(ahead, far, height), height, far, frame.sun_dir.xyz, frame.moon_dir.xyz);
}

// A row's share of the map's first third: from the middle of the row before
// to the middle of this one.
@fragment
fn fs_cells(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let ends = vec2f(max(at.y - 1.0, 0.0), at.y) / RAIN_MAP.y;
    let middle = 0.5 * (ends.x + ends.y);
    let far = RAIN_FARTHEST * middle * middle;
    let ahead = rain_ahead(at.x);
    let p = rain_place(ahead, far, 0.0);
    let depth = cloud_rain(p, 0.0, cloud_weather(p)) * RAIN_FARTHEST * (ends.y * ends.y - ends.x * ends.x);
    if depth <= 0.0 {
        return vec4f(0.0);
    }
    // Where the ray of the sun, or of the moon, to it enters the clouds.
    let light = select(frame.sun_dir.xyz, frame.moon_dir.xyz, rain_lit(ahead, 0.0).by_moon > 0.5);
    let top = rain_top();
    let height = 0.5 * max(top, 0.0);
    let from_sun = rain_place(ahead, far, height);
    let steep = max(dot(cloud_up_at(from_sun), light), 0.03);
    let s = from_sun + light * ((top + 0.5 * RAIN_SHADE - height) / steep);
    let sigma = cloud_extinction_shape(s, cloud_height_of(s), cloud_weather(s), RAIN_SHADE, 0.0, CLOUD_SHADOW);
    return vec4f(depth * vec3f(1.0, 0.001 * far, exp(-(1.0 - CLOUD_G) * sigma * RAIN_SHADE)), 0.0);
}

// The map, from the cells in `rain_map`.
@fragment
fn fs_map(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let part = floor(at.y / RAIN_MAP.y);
    let row = at.y - part * RAIN_MAP.y;
    if part > 0.0 {
        let lit = rain_lit(rain_ahead(at.x), RAIN_FARTHEST * row * row / (RAIN_MAP.y * RAIN_MAP.y));
        if part == 1.0 {
            return vec4f(min(lit.ambient * frame.exposure.x, vec3f(HELD_MOST)), lit.by_moon);
        }
        return vec4f(min(select(lit.sunlight, lit.moonlight, lit.by_moon > 0.5) * frame.exposure.x, vec3f(HELD_MOST)), 1.0);
    }
    var sum = vec3f(0.0);
    for (var i = 0; i <= i32(row); i++) {
        sum += textureLoad(rain_map, vec2i(i32(at.x), i), 0).rgb;
    }
    return vec4f(sum, 0.0);
}
