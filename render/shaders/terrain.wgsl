// The ground: terrain tiles as meshes, coloured by height and slope until
// there is imagery, with water, shadows of the hills and of the
// aircraft, and a runway painted where the airport is.

// Open water. Its colour is what comes back out of the water itself, a
// few percent and mostly blue-green. It reflects 2% head on, for an index
// of refraction of 1.33. Its roughness stands for the waves: Cox and Munk,
// "Measurement of the roughness of the sea surface from photographs of
// the sun's glitter", J. Opt. Soc. Am. 44, 1954, give the mean square
// slope of the sea as 0.003 + 0.00512 U for a wind of U m/s. For a light
// breeze of 4 m/s that is 0.0235; the microfacet alpha is the square root
// of twice that, 0.22, and roughness is the square root of alpha.
const WATER = Surface(vec3f(0.015, 0.06, 0.10), 0.0, 0.47, 0.02);

struct Tile {
    // The tile's origin relative to the camera.
    offset: vec4f,
}

@group(1) @binding(0) var<uniform> tile: Tile;

struct VsIn {
    // Relative to the tile's origin.
    @location(0) position: vec3f,
    // xyz: the surface normal. w: the fraction of water, 0 to 1.
    @location(1) normal_water: vec4f,
    // Height above sea level, m.
    @location(2) height: f32,
}

struct VsOut {
    @builtin(position) clip: vec4f,
    // Relative to the camera.
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) height: f32,
    @location(3) water: f32,
    @location(4) distance: f32,
    // The light here, as `lighting` gives it, and the haze between here
    // and the camera. Both change over kilometres, not over a pixel, and
    // are worked out at the vertices.
    @location(5) sun: vec3f,
    @location(6) moon: vec3f,
    @location(7) sky: vec3f,
    @location(8) added: vec3f,
    @location(9) through: vec3f,
}

// Up, at a point relative to the camera: away from the centre of the
// earth, which is straight down from the camera.
fn up_at(position: vec3f) -> vec3f {
    return normalize(position + frame.up.xyz * frame.sphere.x);
}

@vertex
fn vs(in: VsIn) -> VsOut {
    let position = in.position + tile.offset.xyz;
    let clip = frame.view_proj * vec4f(position, 1.0);
    let light = lighting(in.height, up_at(position));
    let ndc = clip.xy / max(abs(clip.w), 1e-6);
    let pixel = (vec2f(ndc.x, -ndc.y) * 0.5 + 0.5) * frame.viewport.xy;
    let haze = haze(pixel, normalize(position), length(position));
    return VsOut(
        clip,
        position,
        in.normal_water.xyz,
        in.height,
        in.normal_water.w,
        clip.w,
        light.sun,
        light.moon,
        light.sky,
        haze.added,
        haze.transmittance,
    );
}

// Values from 0 to 1 at the four corners of a cell of whole-number
// coordinates, (0, 0), (1, 0), (0, 1) and (1, 1) from it: an integer
// hash, Chris Wellons's "lowbias32" (2018,
// https://nullprogram.com/blog/2018/07/31/), of the coordinates mixed by
// multiplying them with odd constants. A corner has the same value
// whichever of its four cells it is worked out for, on any GPU. A hash in
// floating point does not: it turns the smallest difference in rounding
// into a different value, and a compiler may round the same expression
// differently where it is inlined. Under NVIDIA's Vulkan driver the
// floating-point hash gave a corner different values in different cells,
// and the ground a seam along every cell's edge.
fn corners(cell: vec2f) -> vec4f {
    let c = bitcast<vec2u>(vec2i(cell));
    let x = vec4u(c.x, c.x + 1u, c.x, c.x + 1u);
    let y = vec4u(c.y, c.y, c.y + 1u, c.y + 1u);
    var h = (x * 0x9e3779b1u) ^ (y * 0x85ebca77u);
    h = (h ^ (h >> vec4u(16u))) * 0x7feb352du;
    h = (h ^ (h >> vec4u(15u))) * 0x846ca68bu;
    h = h ^ (h >> vec4u(16u));
    // The top 24 bits, which a float holds exactly.
    return vec4f(h >> vec4u(8u)) / 16777216.0;
}

fn noise(p: vec2f) -> f32 {
    let h = corners(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(h.x, h.y, u.x), mix(h.z, h.w, u.x), u.y);
}

// How much of a pattern with the given feature size survives at this
// pixel footprint; fades detail out before it can alias.
fn visible(feature: f32, footprint: f32) -> f32 {
    return 1.0 - smoothstep(0.3 * feature, 1.2 * feature, footprint);
}

// 1 inside [lo, hi], with edges softened over one pixel footprint.
fn band(x: f32, lo: f32, hi: f32, footprint: f32) -> f32 {
    let soft = 0.5 * footprint + 1e-4;
    return smoothstep(lo - soft, lo + soft, x) * (1.0 - smoothstep(hi - soft, hi + soft, x));
}

// The reflectance of bare ground by height above sea level and steepness:
// green lowland drying to grass and scrub, rock where it is steep, snow
// at the top. A stand-in until there is imagery; it knows nothing of
// climate.
fn land(height: f32, steepness: f32, g: vec2f, grain: f32) -> vec3f {
    let lowland = vec3f(0.13, 0.22, 0.07);
    let upland = vec3f(0.28, 0.27, 0.13);
    let high = vec3f(0.30, 0.25, 0.19);
    let rock = vec3f(0.24, 0.22, 0.20);
    let snow = vec3f(0.85, 0.87, 0.90);
    var color = mix(lowland, upland, smoothstep(50.0, 700.0, height));
    color = mix(color, high, smoothstep(900.0, 2600.0, height));
    color = mix(color, rock, smoothstep(0.25, 0.6, steepness));
    color = mix(color, snow, smoothstep(3200.0, 4200.0, height) * (1.0 - smoothstep(0.5, 0.9, steepness)));
    // Mottling at three scales, so there is texture at every altitude.
    let mottle = 0.4 * (noise(g / 90.0) - 0.5) * visible(90.0, grain)
        + 0.35 * (noise(g / 6.0) - 0.5) * visible(6.0, grain)
        + 0.35 * (noise(g * 2.5) - 0.5) * visible(0.4, grain);
    return color * (1.0 + mottle);
}

// The reflectance of the ground with the runway painted on it.
// `r` is the position relative to the runway centre as (across, along)
// and `footprint` the pixel's extent along each, so markings stay crisp
// across the runway even where pixels stretch far along it.
fn runway(r: vec2f, footprint: vec2f, g: vec2f, ground: vec3f) -> vec3f {
    let half_width = frame.runway_size.x;
    let half_length = frame.runway_size.y;
    let across = abs(r.x);
    let along = abs(r.y);
    let on_runway = band(across, -1.0, half_width, footprint.x)
        * band(along, -1.0, half_length, footprint.y);

    let grain = sqrt(footprint.x * footprint.y);
    let asphalt = vec3f(0.05, 0.05, 0.055)
        * (1.0 + 0.35 * (noise(g * 4.0) - 0.5) * visible(0.25, grain)
            + 0.25 * (noise(g / 7.0) - 0.5) * visible(7.0, grain));

    let dash = band(fract((r.y + half_length) / 50.0), 0.0, 0.6, footprint.y / 50.0);
    let centre = band(across, -1.0, 0.45, footprint.x)
        * dash
        * band(along, -1.0, half_length - 60.0, footprint.y);
    let edges = band(across, half_width - 1.4, half_width - 0.6, footprint.x);
    let keys = band(fract(across / 3.0), 0.25, 0.75, footprint.x / 3.0)
        * band(across, 0.9, half_width - 2.4, footprint.x)
        * band(along, half_length - 35.0, half_length - 8.0, footprint.y);
    let aiming = band(across, 0.3 * half_width, 0.6 * half_width, footprint.x)
        * band(along, half_length - 170.0, half_length - 125.0, footprint.y);
    let paint = clamp(centre + edges + keys + aiming, 0.0, 1.0);

    return mix(ground, mix(asphalt, vec3f(0.62), paint), on_runway);
}

@fragment
fn fs(in: VsOut) -> FsOut {
    // Where this is on the ground, east and north of the pattern origin.
    // Derivatives are taken here, before any branching.
    let offset = vec2f(dot(in.position, frame.ground_east.xyz), dot(in.position, frame.ground_north.xyz));
    let g = frame.ground_camera.zw + offset;
    let from_runway = frame.ground_camera.xy + offset;
    let r = vec2f(dot(from_runway, frame.runway_axes.xy), dot(from_runway, frame.runway_axes.zw));
    let grain = sqrt(fwidth(g.x) * fwidth(g.y));
    let runway_grain = fwidth(r);

    let up = up_at(in.position);
    let sun = frame.sun_dir.xyz;
    let to_eye = normalize(-in.position);

    let normal = normalize(in.normal);
    let steepness = 1.0 - dot(normal, up);
    let sunlit = terrain_shadow(in.position, 0.0) * aircraft_shadow(in.position);

    let light = lighting_of(in.sun, in.moon, in.sky, up);

    // Land is matt. The moon casts no shadow.
    let albedo = runway(r, runway_grain, g, land(in.height, steepness, g, grain));
    let illuminance = light.sun * max(dot(normal, sun), 0.0) * sunlit
        + light.moon * max(dot(normal, frame.moon_dir.xyz), 0.0) + ambient(light, normal, up);
    let ground = albedo / PI * illuminance;

    // Water is level, and mirrors the sky, the sun and the moon.
    let water = lit(WATER, light, up, to_eye, up, sunlit);
    let surface = mix(ground, water, smoothstep(0.35, 0.65, in.water));

    // Aerial perspective: the air between scatters light in and takes
    // some of the ground's out.
    return fs_out(surface * in.through + in.added, in.distance);
}
