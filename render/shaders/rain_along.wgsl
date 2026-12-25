// The rain along a ray, from the rain's map (rain_map.wgsl): for the march of
// the clouds and for their resolve.

@group(1) @binding(11) var rain_map: texture_2d<f32>;

// The rain along a ray up to `limit` m: the light it sends to the eye, and
// what share of what is behind it shows; and in `middle` how far it is.
struct Rain {
    light: vec3f,
    through: f32,
    middle: f32,
}

// The highest base of a layer that rains, m above sea level.
fn rain_top() -> f32 {
    var top = -1e9;
    for (var i = 0u; i < clouds.count.x; i++) {
        let h = clouds.layers[i].heights;
        if h.w != KIND_CIRRUS && cloud_rain_of_depth(h.y - h.x) > 0.0 {
            top = max(top, h.x);
        }
    }
    return top;
}

// The rain's map at `far` m along the ground in the direction `azimuth`, of
// a whole turn, in its third `part`.
fn rain_at(azimuth: f32, far: f32, part: f32) -> vec4f {
    let row = clamp(sqrt(far / RAIN_FARTHEST), 0.5 / RAIN_MAP.y, 1.0 - 0.5 / RAIN_MAP.y);
    return textureSampleLevel(rain_map, cloud_sampler, vec2f(azimuth, (part + row) / 3.0), 0.0);
}

fn rain_along(dir: vec3f, mu: f32, limit: f32) -> Rain {
    let under = below(rain_top(), mu);
    let level = sqrt(max(1.0 - mu * mu, 1e-6));
    let a = max(under.x, 0.0);
    let b = min(min(under.y, limit), RAIN_FARTHEST / level);
    if b <= a {
        return Rain(vec3f(0.0), 1.0, 0.0);
    }
    // A ray nearly straight up or down, or a short one, meets the rain of
    // the ground about its start.
    let azimuth = atan2(dot(dir, clouds.grid_east.xyz), dot(dir, clouds.grid_north.xyz)) / (2.0 * PI);
    let over = max((b - a) * level, 300.0);
    let met = rain_at(azimuth, a * level + over, 0.0) - rain_at(azimuth, a * level, 0.0);
    let tau = max(met.x, 0.0) * (b - a) / over;
    let through = exp(-tau);
    if through > 0.9999 {
        return Rain(vec3f(0.0), 1.0, 0.0);
    }
    // The middle of what is seen of it: of all of it, or where it is thick,
    // of the part nearer to the eye.
    let middle = clamp(min(1000.0 * met.y / (met.x * level), a + (b - a) / tau), a, b);
    let ambient = rain_at(azimuth, middle * level, 1.0);
    let direct = rain_at(azimuth, middle * level, 2.0).rgb;
    let towards = select(frame.sun_dir.xyz, frame.moon_dir.xyz, ambient.a > 0.5);
    let light = ambient.rgb + direct * (clamp(met.z / met.x, 0.0, 1.0) * cloud_phase(dot(dir, towards), 1.0));
    // The map's light is exposed.
    return Rain(light * ((1.0 - through) / frame.exposure.x), through, middle);
}
