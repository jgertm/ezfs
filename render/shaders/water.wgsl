// Water: the sea's surface as the slopes of its waves, reflecting the
// sky, the sun and the moon, and the light that comes back up out of
// it. The physics, its sources and the tests that hold it are in
// render/src/water.rs, which this mirrors function for function; the
// renderer hands it the wind and the constants worked out there in
// `water`.
//
// From flying heights a pixel spans many waves, and the surface is the
// statistics of their slopes: a Gaussian whose widths grow with the
// wind (Bréon and Henriot, 2006, after Cox and Munk, 1954). The sun and
// the moon are mirrored by the facets whose slopes send them to the eye:
// the glitter. The sky is mirrored by every facet seen, each with its
// own Fresnel reflectance, which is summed at the nodes of a quadrature
// over the slopes seen; the sky each facet mirrors is the sky seen from
// the water, from a table made once (water_sky.wgsl), and the total is
// held to the exact share of an even sky the sea reflects, from another
// (water_reflectance.wgsl).
//
// Vectors are camera-relative ECEF, as everywhere; `up` is the
// vertical at the water. Lines starting with # choose between variants.

// Mirrors `water::Uniform` in render/src/water.rs.
struct Water {
    // x, y: the slopes' mean squares upwind and crosswind. z, w: the
    // wind's direction, north and east parts of a unit vector.
    wind: vec4f,
    // rgb: the water's remote-sensing reflectance beneath its surface,
    // sr⁻¹. w: its index of refraction.
    body: vec4f,
    // x: the share of an even sky level water reflects; y: of even light
    // from below. z, w: the two nodes across the line of sight, each of
    // weight 1/2.
    surface: vec4f,
    // Along it, four nodes for each of CUTOFFS values of c and, within
    // each, VISIBLE_SLOPES of a; then their weights.
    along: array<vec4f, 1920>,
}

const VISIBLE_SLOPES = 48;
const CUTOFFS = 20;

@group(0) @binding(13) var<uniform> water: Water;
@group(0) @binding(14) var water_sky_lut: texture_2d<f32>;
@group(0) @binding(15) var water_reflectance_lut: texture_2d<f32>;

// The table of the sky seen from the water: for each height of the
// water above sea level and each angle of a light from its zenith, a
// tile of directions, by azimuth from the light (across) and angle from
// the zenith (down). Tiles lie side by side by the light's angle and in
// rows by height. Mirrored in render/src/gpu.rs.
const WATER_SKY_AZIMUTHS = 32.0;
const WATER_SKY_ZENITHS = 64.0;
const WATER_SKY_LIGHTS = 32.0;
const WATER_SKY_HEIGHTS = 6.0;
const WATER_SKY_SIZE = vec2f(1024.0, 384.0);
// The highest water the table holds, m above sea level: none on earth
// lies above 6,400 m.
const WATER_SKY_TOP = 10000.0;
// What the table's values are multiplied by, to keep the sky of a sun
// below the horizon within what 16-bit floats hold: cd/m² per lx of the
// light outside the atmosphere, times this.
const WATER_SKY_SCALE = 1.0e4;
// The angular radius the table takes a light to have, rad: the sun's
// mean, 959.63 arcseconds (IAU 2015 Resolution B3, nominal solar
// radius, at one astronomical unit). The moon's differs by a few
// percent, which only softens the edge of the earth's shadow in the
// air.
const WATER_SKY_LIGHT_RADIUS = 0.0046524;

// The table of the share of an even sky the sea reflects: by the
// square root of the cosine of the view from the vertical (across) and
// of the slopes' variance along the line of sight over
// WATER_SLOPES_TOP (down).
const WATER_REFLECTANCE_SIZE = vec2f(64.0, 32.0);
const WATER_SLOPES_TOP = 0.5;

// erfc, Abramowitz and Stegun 7.1.26, for x >= 0, without its exp(-x²).
fn erfc_scaled(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.3275911 * x);
    return t * (0.254829592 + t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
}

// The Fresnel reflectance of unpolarised light at cosine c from the
// normal: water::fresnel.
fn water_fresnel(cos_i: f32) -> f32 {
    let n = water.body.w;
    let c = min(abs(cos_i), 1.0);
    let g = sqrt(max(n * n - 1.0 + c * c, 0.0));
    let a = (g - c) / (g + c);
    let b = (c * (g + c) - 1.0) / (c * (g - c) + 1.0);
    return 0.5 * a * a * (1.0 + b * b);
}

// Smith's Λ for a direction `d` above slopes of the variances `slopes`
// along the axes `wu`, `wc`: water::lambda.
fn water_lambda(d: vec3f, up: vec3f, wu: vec3f, wc: vec3f, slopes: vec2f) -> f32 {
    let z = dot(d, up);
    let flat = d - up * z;
    let horizontal = length(flat);
    let along = flat / max(horizontal, 1e-12);
    let variance = slopes.x * dot(along, wu) * dot(along, wu) + slopes.y * dot(along, wc) * dot(along, wc);
    let a = z / max(horizontal * sqrt(2.0 * variance), 1e-12);
    if a <= 1e-6 {
        return 1e6;
    }
    return 0.5 * exp(-a * a) * max(1.0 / (a * sqrt(PI)) - erfc_scaled(a), 0.0);
}

// The glitter of a light far smaller than the slopes' spread, sr⁻¹:
// water::glitter.
fn glitter(v: vec3f, l: vec3f, up: vec3f, wu: vec3f, wc: vec3f, slopes: vec2f, lambda_v: f32) -> f32 {
    let v_z = dot(v, up);
    let l_z = dot(l, up);
    if v_z <= 0.0 || l_z <= 0.0 {
        return 0.0;
    }
    let h = normalize(v + l);
    let h_z = dot(h, up);
    let zeta = -vec2f(dot(h, wu), dot(h, wc)) / h_z;
    let density = exp(-0.5 * (zeta.x * zeta.x / slopes.x + zeta.y * zeta.y / slopes.y)) / (2.0 * PI * sqrt(slopes.x * slopes.y));
    let g2 = 1.0 / (1.0 + lambda_v + water_lambda(l, up, wu, wc, slopes));
    let h_z2 = h_z * h_z;
    return water_fresnel(dot(v, h)) * density * g2 / (4.0 * v_z * h_z2 * h_z2);
}

// Where a light's tiles are in the water's sky table, for the water at
// tile row `row` and a light at cosine `mu_s` from the zenith there: the
// two tiles about it, and how far between.
struct SkyTiles {
    first: f32,
    second: f32,
    between: f32,
}

fn sky_tiles(mu_s: f32) -> SkyTiles {
    // The light's angle is kept as the signed square root of its
    // cosine, gathered at the horizon where the sky changes fastest.
    let x = (sign(mu_s) * sqrt(abs(mu_s)) * 0.5 + 0.5) * (WATER_SKY_LIGHTS - 1.0);
    let first = clamp(floor(x), 0.0, WATER_SKY_LIGHTS - 2.0);
    return SkyTiles(first, first + 1.0, clamp(x - first, 0.0, 1.0));
}

// The height of the water as rows of the table: kept as the square root
// of the height over WATER_SKY_TOP.
fn sky_rows(height: f32) -> SkyTiles {
    let x = sqrt(clamp(height / WATER_SKY_TOP, 0.0, 1.0)) * (WATER_SKY_HEIGHTS - 1.0);
    let first = clamp(floor(x), 0.0, WATER_SKY_HEIGHTS - 2.0);
    return SkyTiles(first, first + 1.0, clamp(x - first, 0.0, 1.0));
}

// Where a direction at cosine `mu` from the zenith and `cos_phi` in
// azimuth from a light is within a tile, texels.
fn sky_within(mu: f32, cos_phi: f32) -> vec2f {
    let phi = acos(clamp(cos_phi, -1.0, 1.0));
    return vec2f(
        sqrt(phi / PI) * (WATER_SKY_AZIMUTHS - 1.0) + 0.5,
        sqrt(clamp(mu, 0.0, 1.0)) * (WATER_SKY_ZENITHS - 1.0) + 0.5,
    );
}

// The sky seen from the water in a direction `within` a tile
// (`sky_within`), per lx of the light's illuminance outside the
// atmosphere, cd/m², the light's disc not included: the four tiles
// about the light's angle and the water's height, mixed.
fn water_sky(light: SkyTiles, rows: SkyTiles, within: vec2f) -> vec3f {
    let size = vec2f(WATER_SKY_AZIMUTHS, WATER_SKY_ZENITHS);
    let first = (vec2f(light.first, rows.first) * size + within) / WATER_SKY_SIZE;
    let across = vec2f(WATER_SKY_AZIMUTHS, 0.0) / WATER_SKY_SIZE;
    let down = vec2f(0.0, WATER_SKY_ZENITHS) / WATER_SKY_SIZE;
    let a = textureSampleLevel(water_sky_lut, lut_sampler, first, 0.0).rgb;
    let b = textureSampleLevel(water_sky_lut, lut_sampler, first + across, 0.0).rgb;
    let c = textureSampleLevel(water_sky_lut, lut_sampler, first + down, 0.0).rgb;
    let d = textureSampleLevel(water_sky_lut, lut_sampler, first + across + down, 0.0).rgb;
    return mix(mix(a, b, light.between), mix(c, d, light.between), rows.between) / WATER_SKY_SCALE;
}

// The horizontal part of `d` as a unit vector, or nothing where it has
// none.
fn level_of(d: vec3f, up: vec3f) -> vec3f {
    let flat = d - up * dot(d, up);
    let l = length(flat);
    return select(vec3f(0.0), flat / l, l > 1e-6);
}

// The share of an even sky the sea reflects towards a view at cosine
// `v_z` from the vertical, over slopes of variance `variance` along the
// line of sight: water::reflectance.
fn water_reflectance(v_z: f32, variance: f32) -> f32 {
    let uv = vec2f(
        texel_coord(sqrt(clamp(v_z, 0.0, 1.0)), WATER_REFLECTANCE_SIZE.x),
        texel_coord(sqrt(clamp(variance / WATER_SLOPES_TOP, 0.0, 1.0)), WATER_REFLECTANCE_SIZE.y),
    );
    return textureSampleLevel(water_reflectance_lut, lut_sampler, uv, 0.0).r;
}

// The light leaving open water towards the eye, cd/m²: the sky, the
// sun and the moon mirrored, and the light from below. `to_eye` and `up`
// are unit vectors, `height` the water's above sea level, m, `light` the
// light there, and `sunlit` how much of the sun the terrain and the
// aircraft leave it.
fn water_surface(light: Lighting, position: vec3f, to_eye: vec3f, up: vec3f, height: f32, sunlit: f32) -> vec3f {
    let v = to_eye;
    // Seen from below, as from a camera that has gone under, the surface
    // is taken as seen edge on.
    let v_z = max(dot(v, up), 1e-4);

    // The wind's axes here: it is the same everywhere, in each place's
    // own north and east.
    let north = level_of(vec3f(0.0, 0.0, 1.0), up);
    let east = cross(north, up);
    let wu = normalize(water.wind.z * north + water.wind.w * east + 1e-6 * north);
    let wc = cross(up, wu);
    let slopes = water.wind.xy;

    // The line of sight's axes on the water: towards the eye, and across.
    let d = level_of(v, up);
    let q = cross(up, d);
    let s = sqrt(max(1.0 - v_z * v_z, 0.0));
    let du = vec2f(dot(d, wu), dot(d, wc));
    let qu = vec2f(dot(q, wu), dot(q, wc));
    let var_t = slopes.x * du.x * du.x + slopes.y * du.y * du.y;
    let var_q = slopes.x * qu.x * qu.x + slopes.y * qu.y * qu.y;
    let cov = slopes.x * du.x * qu.x + slopes.y * du.y * qu.y;
    let sigma_t = sqrt(var_t);
    let sigma_q = sqrt(max(var_q - cov * cov / var_t, 0.0));
    let lambda_v = water_lambda(v, up, wu, wc, slopes);

    // The nodes along the line of sight, from the table by a / (1 + a)
    // and c / (1 + c), a = tan e / σ_t and c = tan(e / 2) / σ_t for the
    // view e above the horizontal: water::table_nodes.
    let a = v_z / max(s * sigma_t, 1e-6);
    let c = min(v_z / (1.0 + s) / max(sigma_t, 1e-6), a);
    let fa = a / (1.0 + a) * f32(VISIBLE_SLOPES - 1);
    let fc = c / (1.0 + c) * f32(CUTOFFS - 1);
    let i = min(u32(fa), u32(VISIBLE_SLOPES - 2));
    let j = min(u32(fc), u32(CUTOFFS - 2));
    let ga = fa - f32(i);
    let gc = fc - f32(j);
    let k0 = j * u32(VISIBLE_SLOPES) + i;
    let k1 = k0 + u32(VISIBLE_SLOPES);
    let half = u32(VISIBLE_SLOPES * CUTOFFS);
    let nodes = mix(mix(water.along[k0], water.along[k0 + 1u], ga), mix(water.along[k1], water.along[k1 + 1u], ga), gc);
    let weights = mix(
        mix(water.along[half + k0], water.along[half + k0 + 1u], ga),
        mix(water.along[half + k1], water.along[half + k1 + 1u], ga),
        gc,
    );

    // The sky from the water: where the lights are in its table, and
    // the night sky's own light, Krisciunas and Schaefer's as `along`
    // has it, seen from the water's height.
    let rows = sky_rows(height);
    let sun = frame.sun_dir.xyz;
    let moon = frame.moon_dir.xyz;
    let sun_tiles = sky_tiles(dot(sun, up));
    let moon_tiles = sky_tiles(dot(moon, up));
    let sun_level = level_of(sun, up);
    let moon_level = level_of(moon, up);
    let zenith = transmittance_to_top(height, 1.0);

    var mirrored = vec3f(0.0);
    var total = 0.0;
    for (var k = 0u; k < 8u; k++) {
        let t = nodes[k / 2u] * sigma_t;
        let across = select(water.surface.z, water.surface.w, (k & 1u) == 1u);
        let p = cov / var_t * t + across * sigma_q;
        let m = normalize(up - t * d - p * q);
        let v_m = dot(v, m);
        let r = 2.0 * v_m * m - v;
        let r_z = dot(r, up);
        if r_z > 0.0 {
            let shadowed = (1.0 + lambda_v) / (1.0 + lambda_v + water_lambda(r, up, wu, wc, slopes));
            let weight = weights[k / 2u] * 0.5 * water_fresnel(v_m) * shadowed;
            let r_level = level_of(r, up);
            let through = transmittance_to_top(height, r_z);
            let x = 1.0 / sqrt(max(1.0 - 0.96 * (1.0 - r_z * r_z), 0.04));
            let sky = frame.sun_light.xyz * water_sky(sun_tiles, rows, sky_within(r_z, dot(r_level, sun_level)))
                + frame.moon_light.xyz * water_sky(moon_tiles, rows, sky_within(r_z, dot(r_level, moon_level)))
                + frame.night.xyz * (x * through / max(zenith, vec3f(1e-6)) + 1.0 - through);
            mirrored += weight * sky;
            total += weight;
        }
    }
    let sky = mirrored / max(total, 1e-6) * water_reflectance(v_z, var_t);

    // The sun and the moon, mirrored by the waves.
    let lights = glitter(v, sun, up, wu, wc, slopes, lambda_v) * light.sun * sunlit
        + glitter(v, moon, up, wu, wc, slopes, lambda_v) * light.moon;

    // Light that went in, was scattered back up by the water and got
    // out again towards the eye: L = r_rs E_d (1 - F) / n² / (1 - r π r_rs),
    // E_d the light just under the surface, r_rs the water's, the
    // radiance under the surface crossing it as the n² law has it, and
    // the light rising evenly from below that the surface sends back
    // down, r, going round again (Mobley, "Light and Water", 1994,
    // section 4.3; Lee et al. 1998, eq. 25, which this comes to looking
    // straight down).
    let mu_s = max(dot(sun, up), 0.0);
    let mu_m = max(dot(moon, up), 0.0);
    let down = light.sun * sunlit * mu_s * (1.0 - water_fresnel(mu_s))
        + light.moon * mu_m * (1.0 - water_fresnel(mu_m))
        + light.sky * (1.0 - water.surface.x);
    let r_rs = water.body.rgb;
    let n = water.body.w;
    let body = r_rs * down / (1.0 - water.surface.y * PI * r_rs) * (1.0 - water_fresnel(v_z)) / (n * n);

    return sky + lights + body;
}
