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
    // The drawn waves' slopes along the line of sight as the eye sees
    // them (`waves::seen`): what is added to a slope, for VISIBLE_SLOPES
    // values of a and WAVE_REMAP of the slope from -4 to 4 standard
    // deviations.
    seen: array<vec4f, 384>,
}

const VISIBLE_SLOPES = 48;
const WAVE_REMAP = 32u;
const WAVE_REMAP_REACH = 4.0;

const CUTOFFS = 20;

@group(0) @binding(13) var<uniform> water: Water;
#if SEA_SHADE
// The sea's state at each pixel of open water, worked out by the pass
// before (water_pass.wgsl, `fs_sea`; `render::gpu::sea_split`): the slope the
// eye sees (`seen_slope`) along the wind and across it, and the slope
// variances the drawn waves leave along and across; and the whitecaps'
// share. Bound in the
// places of two tables open water does not read (the multiple
// scattering's and the sky view's), within the sixteen textures a stage
// may have (`Targets::sea_frame_group`).
@group(0) @binding(4) var sea_slopes: texture_2d<f32>;
@group(0) @binding(6) var sea_foam: texture_2d<f32>;
// The pixel shaded, to read them at.
var<private> sea_pixel: vec2i;
#endif
#if WATER_COUNTS
// What the waves cost a fragment, counted (`Tuning::water_counts`): the
// bands read, the tiles' reads, and the bands read that hold under 1%
// of the sea's slope variance; and those drawn at under half their
// weight, fading out by the footprint.
var<private> wave_counts: vec4f;
#endif
// The table of the sky seen from the water in three dimensions: across,
// the azimuth from the light; down, the angle from the zenith, as within
// a tile below; in depth, the light's angle, a height's tiles one after
// another (`Tables::water_sky`, render/src/gpu.rs). Filtered in depth,
// one read mixes two angles of the light.
@group(0) @binding(14) var water_sky_lut: texture_3d<f32>;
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

// erf, Abramowitz and Stegun 7.1.26, for any x.
fn erf_scaled(x: f32) -> f32 {
    let e = 1.0 - erfc_scaled(abs(x)) * exp(-x * x);
    return select(-e, e, x >= 0.0);
}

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
    let place = within / vec2f(WATER_SKY_AZIMUTHS, WATER_SKY_ZENITHS);
    let depth = WATER_SKY_LIGHTS * WATER_SKY_HEIGHTS;
    // The light's angle as a slice, which the filter mixes with the next;
    // never past a height's last, so never into the next height's.
    let slice = light.first + light.between + 0.5;
    let near = textureSampleLevel(water_sky_lut, lut_sampler, vec3f(place, (rows.first * WATER_SKY_LIGHTS + slice) / depth), 0.0).rgb;
    var sky = near;
    if rows.between > 0.0 {
        let far = textureSampleLevel(water_sky_lut, lut_sampler, vec3f(place, (rows.second * WATER_SKY_LIGHTS + slice) / depth), 0.0).rgb;
        sky = mix(near, far, rows.between);
    }
    return sky / WATER_SKY_SCALE;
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
// The light a rough surface of water sends towards the eye `v`: the
// sky, the sun and the moon mirrored by its facets and the light from
// below. Its mean normal is `nrm`, tilted by the drawn waves, and its
// facets have the slope variances `slopes` along `wu` and `wc` about it;
// `up` is the vertical, which the sky is seen by.
fn water_rough(light: Lighting, v: vec3f, nrm: vec3f, up: vec3f, wu: vec3f, wc: vec3f, slopes: vec2f, height: f32, sunlit: f32, position: vec3f) -> vec3f {
    // Seen from behind, as a wave's back is, the surface is taken as seen
    // edge on.
    let v_z = max(dot(v, nrm), 1e-4);

    // The line of sight's axes on the surface: towards the eye, and across.
    let d = level_of(v, nrm);
    let q = cross(nrm, d);
    let s = sqrt(max(1.0 - v_z * v_z, 0.0));
    let du = vec2f(dot(d, wu), dot(d, wc));
    let qu = vec2f(dot(q, wu), dot(q, wc));
    let var_t = slopes.x * du.x * du.x + slopes.y * du.y * du.y;
    let var_q = slopes.x * qu.x * qu.x + slopes.y * qu.y * qu.y;
    let cov = slopes.x * du.x * qu.x + slopes.y * du.y * qu.y;
    let sigma_t = sqrt(var_t);
    let sigma_q = sqrt(max(var_q - cov * cov / var_t, 0.0));
    let lambda_v = water_lambda(v, nrm, wu, wc, slopes);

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

    // Whether the sun is down where the water is: the moon's sky then
    // counts.
    let moonlit = dot(sun, up) < 0.0;
    var mirrored = vec3f(0.0);
    var total = 0.0;
    // Fewer of the nodes, to time them (`Tuning::mirror_samples`).
#if MIRROR_ONE
    for (var k = 0u; k < 1u; k++) {
#else
    let skip = (1u << tuned_field(TUNED_MIRROR_SAMPLES, 2u)) - 1u;
    for (var k = 0u; k < 8u; k++) {
        if (k & skip) != 0u {
            continue;
        }
#endif
        let t = nodes[k / 2u] * sigma_t;
        let across = select(water.surface.z, water.surface.w, (k & 1u) == 1u);
        let p = cov / var_t * t + across * sigma_q;
        let m = normalize(nrm - t * d - p * q);
        let v_m = dot(v, m);
        let r = 2.0 * v_m * m - v;
        let r_z = dot(r, up);
        if r_z > 0.0 {
#if MIRROR_UNSHADOWED
            // To time it (`Tuning::mirror_unshadowed`).
            let shadowed = 1.0;
#else
            let shadowed = (1.0 + lambda_v) / (1.0 + lambda_v + water_lambda(r, nrm, wu, wc, slopes));
#endif
            let weight = weights[k / 2u] * 0.5 * water_fresnel(v_m) * shadowed;
            let r_level = level_of(r, up);
#if MIRROR_EVEN
            // The sky a constant (`Tuning::mirror_even`).
            mirrored += weight * frame.sun_light.xyz * 1e-5;
            total += weight;
            continue;
#endif
            var sky = frame.sun_light.xyz * water_sky(sun_tiles, rows, sky_within(r_z, dot(r_level, sun_level)));
            // By day the moon's sky is under a hundred-thousandth of the
            // sun's, and the night sky's own light, airglow and stars, under
            // a millionth (`moonlit`): neither is looked up.
            if moonlit {
                let through = transmittance_to_top(height, r_z);
                let x = 1.0 / sqrt(max(1.0 - 0.96 * (1.0 - r_z * r_z), 0.04));
                sky += frame.moon_light.xyz * water_sky(moon_tiles, rows, sky_within(r_z, dot(r_level, moon_level)))
                    + frame.night.xyz * (x * through / max(zenith, vec3f(1e-6)) + 1.0 - through);
            }
            mirrored += weight * sky;
            total += weight;
        }
    }
    var mirror = mirrored / max(total, 1e-6);
    // Under clouds, as much of the sky as they cover is their base, as
    // bright as the light they let through over π: a mirror of the
    // layers above the water taken as even, not of the clouds' shapes.
#if WATER_NO_CLOUDS
    if false {
#else
    if cloud_any() {
#endif
        let cover = cloud_light(position, height, max(dot(sun, up), 0.0), true).cover;
        mirror = mix(mirror, light.sky / PI, cover);
    }
#if WATER_FIXED_REFLECTANCE
    // To time the reflectance's table (`Tuning::water_fixed_reflectance`).
    let sky = mirror * (0.02 + var_t + v_z * 1e-3);
#else
    let sky = mirror * water_reflectance(v_z, var_t);
#endif

    // The sun and the moon, mirrored by the waves.
#if WATER_NO_GLITTER
    // To time it (`Tuning::water_no_glitter`).
    let lights = vec3f(0.0);
#else
    let lights = glitter(v, sun, nrm, wu, wc, slopes, lambda_v) * light.sun * sunlit
        + glitter(v, moon, nrm, wu, wc, slopes, lambda_v) * light.moon;
#endif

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

#if WATER_NO_BODY
    // To time it (`Tuning::water_no_body`).
    return sky + lights;
#else
    return sky + lights + body;
#endif
}

// The waves drawn at a point: the slope of the surface as a horizontal
// vector, ∇η, and its elevation, m; and what of the sea they draw, the
// slope variances along and across the wind and the elevation variance,
// and the whole sea's elevation variance. waves::surface.
struct Drawn {
    slope: vec3f,
    elevation: f32,
    upwind: f32,
    crosswind: f32,
    drawn_elevation: f32,
    elevation_variance: f32,
}

// The fetch at a point, m: from the map made with the heightfield, and
// beyond it as far as it is ever counted.
fn fetch_at(p: vec3f) -> f32 {
    let rel = p - frame.field_origin.xyz;
    let plane = vec2f(dot(rel, frame.field_east.xyz), dot(rel, frame.field_north.xyz));
    let uv = plane / (HEIGHTFIELD_SPACING[1] * HEIGHTFIELD_SIZE) + 0.5;
    let inside = all(uv > vec2f(0.0)) && all(uv < vec2f(1.0));
    // The coarse level's fourth channel (clouds.wgsl, `marine_map`).
    let km = textureSampleLevel(marine_map, lut_sampler, uv, 0.0).a;
    return select(WAVE_FETCH_LIMIT, km * 1000.0, inside);
}

fn waves_at(p: vec3f, up: vec3f, wu: vec3f, wc: vec3f, footprint: f32) -> Drawn {
    var out = Drawn(vec3f(0.0), 0.0, 0.0, 0.0, 0.0, 0.0);
    let wind = waves.misc.x;
    if wind <= 0.0 {
        return out;
    }
    // How young the sea is here: Ω from the fetch (waves::inverse_wave_age),
    // as a row of the tables.
#if WATER_FIXED_FETCH
    // To time the fetch's lookup (`Tuning::water_fixed_fetch`).
    let x = 9.80665 * 3.0e4 / (wind * wind);
#else
    let x = 9.80665 * fetch_at(p) / (wind * wind);
#endif
    let omega = clamp(0.84 * pow(max(tanh(pow(x / 2.2e4, 0.4)), 1e-9), -0.75), 0.84, WAVE_YOUNGEST);
    let f = clamp(log(omega / 0.84) / log(WAVE_YOUNGEST / 0.84), 0.0, 1.0) * f32(WAVE_ROWS - 1u);
    let row = min(u32(f), WAVE_ROWS - 2u);
    let g = f - f32(row);
    // The sea's elevation variance, drawn and not: whitecaps are on the
    // crests of the bands that hold a hundredth of it or more, whose
    // elevation is read; the rest's is taken as unresolved, as a band
    // too fine to draw is (`foam` below). Summed over the bands for each
    // age when the wind changes: the sum of the ages' mixes is the mix of
    // their sums.
    let total = mix(waves.whole[row / 4u][row % 4u], waves.whole[(row + 1u) / 4u][(row + 1u) % 4u], g);
    out.elevation_variance = total;
    let base = noise_at3(frame.noise_cell.xyz, frame.noise_frac.xyz, p / WAVE_ORIGIN_CELL);
    let bands = select(WAVE_BANDS, tuned_field(TUNED_WAVE_BANDS, 3u), tuned_field(TUNED_WAVE_BANDS, 3u) != 0u);
    var flat = vec2f(0.0);
    for (var b = 0u; b < WAVE_BANDS; b++) {
        let i0 = 2u * (row * WAVE_BANDS + b);
        let i1 = i0 + 2u * WAVE_BANDS;
        // waves::weight: all of a band where its shortest waves are eight
        // footprints long, none where they are two. A band not drawn here
        // is not looked up.
        let shortest = WAVE_LONGEST / f32(2u << b);
        let t = clamp((log2(shortest / footprint) - 1.0) * 0.5, 0.0, 1.0);
        let w = select(t * t * (3.0 - 2.0 * t), 0.0, tuned(TUNED_WAVES_OFF));
        if w <= 0.0 || b >= bands {
            continue;
        }
        let band = mix(waves.rows[i0], waves.rows[i1], g);
#if WATER_COUNTS
        wave_counts.x += 1.0;
        if band.x * band.x < 0.01 * (water.wind.x + water.wind.y) {
            wave_counts.z += 1.0;
        }
        if w < 0.5 {
            wave_counts.w += 1.0;
        }
#endif
        let elevation = mix(waves.rows[i0 + 1u], waves.rows[i1 + 1u], g).x;
#if FOAM_UNREAD
        // To time the elevations' reads (`Tuning::foam_unread`).
        let heights = false;
#else
        let heights = elevation >= 0.01 * total;
#endif
        let drawn = wave_band_read(base, b, wu, wc, band, heights);
        flat += drawn.xy * w;
        out.elevation += drawn.z * w;
        out.upwind += w * w * band.z;
        out.crosswind += w * w * band.w;
        out.drawn_elevation += select(0.0, w * w * elevation, heights);
    }
    // The slope along the wind and across it, both level: one value
    // fewer held through the bands than its three earth-centred parts.
    out.slope = flat.x * wu + flat.y * wc;
    return out;
}

// The light leaving open water towards the eye, cd/m²: the waves the
// pixel resolves (`waves_at`), each point of them a rough surface of
// what is left of the sea's slopes (`water_rough`), covering as much of
// the pixel as it faces the eye; and whitecaps on their crests.
// `footprint` is the pixel's size on the water, m.
// The wind's axes at a place whose vertical is `up`, along it and
// across: it is the same everywhere, in each place's own north and east.
fn wind_along(up: vec3f) -> vec3f {
    let north = level_of(vec3f(0.0, 0.0, 1.0), up);
    let east = cross(north, up);
    return normalize(water.wind.z * north + water.wind.w * east + 1e-6 * north);
}

// The waves drawn at `position`, on the water `height` above sea level,
// for a pixel `footprint` across there.
fn waves_here(position: vec3f, height: f32, footprint: f32) -> Drawn {
    let up = normalize(position + frame.up.xyz * frame.sphere.x);
    let wu = wind_along(up);
    // Where the point is on the water's surface, whatever triangle of
    // whichever tile drew it: moved along the vertical onto the sphere
    // of the water's height, which a flat triangle sags below.
    let radial = dot(position, frame.up.xyz);
    // |p - c|² - (R + h)², from small numbers: (alt - h)(2R + alt + h)
    // + 2 (R + alt) p·up + |p|².
    let excess = (frame.planet.w - height) * (2.0 * frame.planet.x + frame.planet.w + height) + 2.0 * frame.planet.z * radial + dot(position, position);
    let on = position - up * excess / (2.0 * (frame.planet.x + height));
    return waves_at(on, up, wu, cross(up, wu), footprint);
}

// The drawn slope along the line of sight moved to the one the eye sees
// there (waves::seen): the backs of waves are hidden by the crests in
// front, and the faces turned towards the eye fill more of the picture.
// `v` is towards the eye.
fn seen_slope(drawn: Drawn, v: vec3f, up: vec3f, wu: vec3f, wc: vec3f) -> vec3f {
    let v_up = max(dot(v, up), 1e-4);
    let d = level_of(v, up);
    let along = drawn.upwind * dot(d, wu) * dot(d, wu) + drawn.crosswind * dot(d, wc) * dot(d, wc);
    var slope = drawn.slope;
#if WATER_NO_SEEN
    // To time the slopes moved to the ones seen (`Tuning::water_no_seen`).
    if false {
#else
    if along > 0.0 {
#endif
        let sigma = sqrt(along);
        let t = dot(slope, d) / sigma;
        let a = v_up / max(sqrt(max(1.0 - v_up * v_up, 0.0)) * sigma, 1e-6);
        let fa = a / (1.0 + a) * f32(VISIBLE_SLOPES - 1);
        let i = min(u32(fa), u32(VISIBLE_SLOPES - 2));
        let ga = fa - f32(i);
        let ft = clamp((t + WAVE_REMAP_REACH) / (2.0 * WAVE_REMAP_REACH), 0.0, 1.0) * f32(WAVE_REMAP - 1u);
        let j = min(u32(ft), WAVE_REMAP - 2u);
        let gt = ft - f32(j);
        let k0 = i * WAVE_REMAP + j;
        let k1 = k0 + WAVE_REMAP;
        let low = mix(water.seen[k0 / 4u][k0 % 4u], water.seen[(k0 + 1u) / 4u][(k0 + 1u) % 4u], gt);
        let high = mix(water.seen[k1 / 4u][k1 % 4u], water.seen[(k1 + 1u) / 4u][(k1 + 1u) % 4u], gt);
        slope += d * mix(low, high, ga) * sigma;
    }
    return slope;
}

// The light leaving the water at `position` towards the eye, cd/m², lit
// by the sun's, the moon's and the sky's light there (`lighting_of`).
//
// The fragment that runs this is at the GPU's limit of registers: on the
// M1 Pro one more value kept alive through the waves' loop and the
// mirror's samples cost the open water 3 to 4 ms a frame (2026-12-01,
// `foam=fixed` against plain). So what can be worked out again from the
// position and the frame is, after the waves (the vertical, the eye's
// direction, the wind's axes, the light), and nothing the waves do not
// need is held through them. The compiler's allocation does not follow
// the WGSL's live values closely: working the light out after the
// mirror's samples, which holds fewer, cost the 3 to 4 ms again. So the
// instrument is a timing, not a count: `registers=probe` holds one more
// value through this fragment, the shore's and the land's, and costs
// nothing while each is under the limit; `foam=fixed` against plain saves
// only the foam's own arithmetic. With the waves and the whitecaps in one
// fragment the probe cost 0.8 to 1.3 ms (2026-12-01; before that day a
// scene's tuning did not remake the pipelines for it, and the probe
// timed nothing). So in the hybrid scene the waves are worked out in a
// pass of their own (`SEA_SHADE`, water_pass.wgsl's `fs_sea`), and this
// reads them: the open water 1.0 to 2.1 ms faster.
fn water_surface(position: vec3f, height: f32, sunlit: f32, footprint: f32, sun_in: vec3f, moon_in: vec3f, sky_in: vec3f) -> vec3f {
#if SEA_SHADE
    let state = textureLoad(sea_slopes, sea_pixel, 0);
#else
    let drawn = waves_here(position, height, footprint);
#endif
    let up = normalize(position + frame.up.xyz * frame.sphere.x);
    let v = normalize(-position);
    let wu = wind_along(up);
    let wc = cross(up, wu);
    let light = lighting_of(sun_in, moon_in, sky_in, up);

#if SEA_SHADE
    // The slope seen and the slopes left, from the sea's state.
    let slope = state.x * wu + state.y * wc;
    let slopes = state.zw;
#else
    let slope = seen_slope(drawn, v, up, wu, wc);
    let slopes = max(water.wind.xy - vec2f(drawn.upwind, drawn.crosswind), vec2f(1e-5));
#endif
    // The mean normal, tilted by the drawn waves.
    let nrm = normalize(up - slope);
    let water = water_rough(light, v, nrm, up, wu, wc, slopes, height, sunlit, position);

#if SEA_SHADE
#if FOAM_OFF
    return water;
#endif
    let foam = textureLoad(sea_foam, sea_pixel, 0).r;
#else
    // Whitecaps: where the sea, drawn and not, is above the height that
    // the fraction Monahan and O'Muircheartaigh measured is above
    // (waves::foam).
    let threshold = waves.misc.y * sqrt(drawn.elevation_variance);
    let unresolved = max(drawn.elevation_variance - drawn.drawn_elevation, 1e-8);
#if FOAM_OFF
    return water;
#endif
#if FOAM_FIXED
    // To time its share's working out (`Tuning::foam_fixed`).
    let foam = 0.01;
#else
#if FOAM_LINEAR
    // To time the error function (`Tuning::foam_linear`).
    let foam = select(0.0, clamp(0.5 - 0.5 * (threshold - drawn.elevation) / sqrt(2.0 * unresolved), 0.0, 1.0), waves.misc.x > 0.0);
#else
    let foam = select(0.0, 0.5 * (1.0 - erf_scaled((threshold - drawn.elevation) / sqrt(2.0 * unresolved))), waves.misc.x > 0.0);
#endif
#endif
#endif
    let mu_s = max(dot(frame.sun_dir.xyz, nrm), 0.0);
    let mu_m = max(dot(frame.moon_dir.xyz, nrm), 0.0);
    let lit = light.sun * sunlit * mu_s + light.moon * mu_m + ambient(light, nrm, up);
#if FOAM_UNLIT
    // To time its lighting (`Tuning::foam_unlit`).
    let white = vec3f(waves.misc.w, waves.misc.z, waves.misc.z) * 1000.0;
#else
    let white = vec3f(waves.misc.w, waves.misc.z, waves.misc.z) / PI * lit;
#endif
    return mix(water, white, foam);
}
