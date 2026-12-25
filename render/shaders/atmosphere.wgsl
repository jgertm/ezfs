// The atmosphere: what it is made of, the tables precomputed from it,
// and how light is scattered and absorbed on its way through.
//
// The method is Hillaire's, "A Scalable and Production Ready Sky and
// Atmosphere Rendering Technique", Eurographics Symposium on Rendering
// 2020 (Computer Graphics Forum 39(4)): a transmittance table, a table
// of light scattered more than once, and every frame a table of the sky
// seen from the camera and a volume of the haze in front of it. The
// transmittance table is parametrised as in Bruneton, "Precomputed
// Atmospheric Scattering: a New Implementation" (2017,
// https://ebruneton.github.io/precomputed_atmospheric_scattering/),
// whose irradiance table is used for the light the sky sheds on the
// ground.
//
// The atmosphere is spherically symmetric about the centre of a sphere
// that fits the WGS 84 ellipsoid at the camera (`frame.planet`), with
// sea level as its ground. Its tables are indexed by height above sea
// level, not by radius, so they hold wherever the camera is.
//
// Light through the air is carried at sixteen wavelengths, 400 to
// 700 nm, four to a vector (`Spectrum`), and turned into the three
// channels of linear sRGB only where it leaves the air: `colour`, by
// the weights sky/src/atmosphere.rs fits. At sunset the path through
// the air is so long that three wavelengths cannot follow how its
// light changes across the spectrum; sky/tests/spectral.rs says how
// close sixteen come to all of it.
//
// Lengths are in metres. Lines starting with # choose between variants;
// see render/src/shader.rs.

// Sixteen wavelengths, four to a vector.
const GROUPS = 4u;
alias Spectrum = array<vec4f, 4>;

// Mirrors `AtmosphereUniform` in render/src/gpu.rs.
struct Atmosphere {
    // Per metre, at each wavelength, at a density of 1.
    rayleigh_scattering: Spectrum,
    mie_scattering: Spectrum,
    mie_extinction: Spectrum,
    ozone_absorption: Spectrum,
    // What light at each wavelength contributes to red, green and blue,
    // per unit of the sun's light outside the atmosphere there, over
    // the sun's own red, green and blue: red's four vectors, green's,
    // blue's. A transfer of 1 everywhere comes to (1, 1, 1).
    to_rgb: array<vec4f, 12>,
    // x: the Mie phase function's asymmetry g. y: the height of the top
    // of the atmosphere above sea level. z: the reflectance of the
    // ground, for light that comes back up from it.
    misc: vec4f,
    // The density of air (x), aerosol (y) and ozone (z) relative to
    // that each coefficient is given at, at DENSITY_SAMPLES heights
    // evenly from sea level to the top. Air and aerosol are natural
    // logarithms, ozone as it is.
    density: array<vec4f, 64>,
}

const DENSITY_SAMPLES = 64;

@group(0) @binding(1) var<uniform> atmosphere: Atmosphere;
@group(0) @binding(2) var lut_sampler: sampler;
@group(0) @binding(3) var transmittance_lut: texture_2d<f32>;
@group(0) @binding(4) var multiple_scattering_lut: texture_2d<f32>;
@group(0) @binding(5) var irradiance_lut: texture_2d<f32>;
@group(0) @binding(6) var sky_view_lut: texture_2d<f32>;
// The haze volume: the light added in the left half, the light let
// through in the right.
@group(0) @binding(7) var aerial_lut: texture_2d<f32>;

// Written out, not `Spectrum(vec4f(x), ...)`: Safari (27.2, iOS) turns a
// value made by an alias of an array into Metal that Metal refuses
// ("no matching constructor for initialization of 'array<vec<float, 4>,
// 4>'").
fn spectrum(x: f32) -> Spectrum {
    var s: Spectrum;
    for (var k = 0u; k < GROUPS; k++) {
        s[k] = vec4f(x);
    }
    return s;
}

// The colour of light whose transfer at each wavelength is `s`, per
// unit of the sun's colour outside the atmosphere: multiplied by the
// sun's illuminance in each channel it is the light's.
fn colour(s: Spectrum) -> vec3f {
    var rgb = vec3f(0.0);
    for (var k = 0u; k < GROUPS; k++) {
        rgb += vec3f(dot(atmosphere.to_rgb[k], s[k]), dot(atmosphere.to_rgb[4u + k], s[k]), dot(atmosphere.to_rgb[8u + k], s[k]));
    }
    return rgb;
}

// The transmittance at each wavelength through columns of air, aerosol
// and ozone, m at a density of 1.
fn through_columns(c: vec3f) -> Spectrum {
    var t: Spectrum;
    for (var k = 0u; k < GROUPS; k++) {
        // The air adds no light: the exponent is never positive. The bound
        // changes nothing but Metal's code: without it, with the loop
        // written out (render/strip.rs), an M1 Pro (macOS, through wgpu)
        // drew the sky by day visibly too dark.
        t[k] = exp(-max(atmosphere.rayleigh_scattering[k] * c.x + atmosphere.mie_extinction[k] * c.y + atmosphere.ozone_absorption[k] * c.z, vec4f(0.0)));
    }
    return t;
}

// The radius of sea level that the precomputed tables are made with, m:
// the earth's mean radius, R1 of the IUGG (Moritz, "Geodetic Reference
// System 1980", Bulletin Géodésique 54, 1980). Only the geometry of the
// horizon depends on it, which differs from the ellipsoid's by less than
// 0.03 degrees of dip anywhere up to the top of the atmosphere.
const R_TABLES = 6371008.8;

// The sizes of the tables, texels: of each tile, for the tables that
// are several side by side. Mirrored in render/src/gpu.rs.
//
// The transmittance table is two tiles: the colour of sunlight that
// comes through, and the columns of air, aerosol and ozone it comes
// through, in km at a density of 1, from which the transmittance at
// any wavelength follows. The multiple scattering table is four, a
// group of four wavelengths each. The irradiance table is five: four
// of wavelengths, then the colour.
const TRANSMITTANCE_SIZE = vec2f(256.0, 64.0);
const TRANSMITTANCE_TILES = 2.0;
const MULTIPLE_SCATTERING_SIZE = vec2f(64.0, 32.0);
const IRRADIANCE_SIZE = vec2f(64.0, 16.0);
const IRRADIANCE_TILES = 5.0;
const SKY_VIEW_SIZE = vec2f(192.0, 108.0);
const AERIAL_SIZE = 32.0;

fn top_height() -> f32 {
    return atmosphere.misc.y;
}

// What the air holds at a height above sea level: densities of air,
// aerosol and ozone.
fn densities(height: f32) -> vec3f {
    let x = clamp(height / top_height(), 0.0, 1.0) * f32(DENSITY_SAMPLES - 1);
    let i = min(u32(x), u32(DENSITY_SAMPLES - 2));
    let f = x - f32(i);
    let d = mix(atmosphere.density[i], atmosphere.density[i + 1u], f);
    return vec3f(exp(d.x), exp(d.y), d.z);
}

// The light the multiple scattering and irradiance tables hold falls
// by orders of magnitude as the sun goes below the horizon, and
// changes fastest with height near the ground, where the haze is. Both
// tables are indexed so that their texels gather there: by the square
// root of the sun's cosine from the zenith, either side of the horizon,
// and of the height. These are where in a table, from 0 to 1, a sun
// cosine and a height are, and back.
fn sun_coord(mu_s: f32) -> f32 {
    return 0.5 + 0.5 * sign(mu_s) * sqrt(abs(mu_s));
}

fn sun_from_coord(x: f32) -> f32 {
    let c = 2.0 * x - 1.0;
    return sign(c) * c * c;
}

fn height_coord(height: f32) -> f32 {
    return sqrt(clamp(height / top_height(), 0.0, 1.0));
}

fn height_from_coord(x: f32) -> f32 {
    return x * x * top_height();
}

// Where in a table of `tiles` side by side the point `uv` of tile
// `tile` is. `uv` is at texel centres, so a filtered read stays within
// the tile.
fn tile_uv(uv: vec2f, tile: f32, tiles: f32) -> vec2f {
    return vec2f((tile + uv.x) / tiles, uv.y);
}

// The Rayleigh phase function, per steradian.
fn rayleigh_phase(nu: f32) -> f32 {
    return 3.0 / (16.0 * PI) * (1.0 + nu * nu);
}

// The Cornette-Shanks phase function for aerosol (Cornette and Shanks,
// "Physically reasonable analytic expression for the single-scattering
// phase function", Applied Optics 31(16), 1992), per steradian, as
// Bruneton (2008, 2017) uses.
fn mie_phase(nu: f32) -> f32 {
    let g = atmosphere.misc.x;
    let k = 3.0 / (8.0 * PI) * (1.0 - g * g) / (2.0 + g * g);
    return k * (1.0 + nu * nu) / pow(max(1.0 + g * g - 2.0 * g * nu, 1e-6), 1.5);
}

// Distance from a point at radius r, looking at cosine mu from the
// zenith, to the sphere of radius `radius` outwards, or -1 if the ray
// misses it.
fn to_sphere(r: f32, mu: f32, radius: f32) -> f32 {
    let disc = r * r * (mu * mu - 1.0) + radius * radius;
    if disc < 0.0 {
        return -1.0;
    }
    return -r * mu + sqrt(disc);
}

// Distance to the ground below, or -1 where the ray misses it.
fn to_ground(r: f32, mu: f32, bottom: f32) -> f32 {
    let disc = r * r * (mu * mu - 1.0) + bottom * bottom;
    if disc < 0.0 || mu > 0.0 {
        return -1.0;
    }
    return max(-r * mu - sqrt(disc), 0.0);
}

// The texture coordinate of a value from 0 to 1 at texel centres.
fn texel_coord(x: f32, size: f32) -> f32 {
    return 0.5 / size + x * (1.0 - 1.0 / size);
}

fn unit_from_texel(u: f32, size: f32) -> f32 {
    return (u - 0.5 / size) / (1.0 - 1.0 / size);
}

// Where the transmittance from height h towards the top, at cosine mu
// from the zenith, is kept: Bruneton (2017), GetTransmittanceTextureUvFromRMu.
fn transmittance_uv(height: f32, mu: f32) -> vec2f {
    let bottom = R_TABLES;
    let top = R_TABLES + top_height();
    let r = R_TABLES + clamp(height, 0.0, top_height());
    let h = sqrt(top * top - bottom * bottom);
    let rho = sqrt(max(r * r - bottom * bottom, 0.0));
    let d = max(to_sphere(r, mu, top), 0.0);
    let d_min = top - r;
    let d_max = rho + h;
    let x_mu = (d - d_min) / (d_max - d_min);
    return vec2f(texel_coord(clamp(x_mu, 0.0, 1.0), TRANSMITTANCE_SIZE.x), texel_coord(rho / h, TRANSMITTANCE_SIZE.y));
}

// The height and cosine that a texel of a tile of the transmittance
// table is for.
fn transmittance_at(uv: vec2f) -> vec2f {
    let bottom = R_TABLES;
    let top = R_TABLES + top_height();
    let x_mu = unit_from_texel(uv.x, TRANSMITTANCE_SIZE.x);
    let x_r = unit_from_texel(uv.y, TRANSMITTANCE_SIZE.y);
    let h = sqrt(top * top - bottom * bottom);
    let rho = h * x_r;
    let r = sqrt(rho * rho + bottom * bottom);
    let d_min = top - r;
    let d_max = rho + h;
    let d = d_min + x_mu * (d_max - d_min);
    var mu = 1.0;
    if d > 0.0 {
        mu = clamp((h * h - rho * rho - d * d) / (2.0 * r * d), -1.0, 1.0);
    }
    return vec2f(r - R_TABLES, mu);
}

// The colour of sunlight that comes through from a height towards the
// top at cosine mu, for a ray that does not meet the ground, per unit
// of the sun's colour outside the atmosphere.
fn transmittance_to_top(height: f32, mu: f32) -> vec3f {
    let uv = tile_uv(transmittance_uv(height, mu), 0.0, TRANSMITTANCE_TILES);
    return textureSampleLevel(transmittance_lut, lut_sampler, uv, 0.0).rgb;
}

// The columns of air, aerosol and ozone along the same ray, m at a
// density of 1.
fn columns_to_top(height: f32, mu: f32) -> vec3f {
    let uv = tile_uv(transmittance_uv(height, mu), 1.0, TRANSMITTANCE_TILES);
    return textureSampleLevel(transmittance_lut, lut_sampler, uv, 0.0).rgb * 1000.0;
}

// The fraction of a light of angular radius `radius` (rad) at cosine
// mu_s from the zenith that the ground below leaves in sight, at a
// height: 0 below the horizon, 1 above it, and in between while the
// horizon cuts the disc. Bruneton (2017), GetTransmittanceToSun.
fn above_horizon(height: f32, mu_s: f32, radius: f32) -> f32 {
    let r = R_TABLES + max(height, 0.0);
    let sin_h = R_TABLES / r;
    let cos_h = -sqrt(max(1.0 - sin_h * sin_h, 0.0));
    return smoothstep(-sin_h * radius, sin_h * radius, mu_s - cos_h);
}

// The light that reaches a point at a height from a light at cosine
// mu_s from its zenith, per unit of the light's illuminance outside the
// atmosphere, as colour.
fn transmittance_to_light(height: f32, mu_s: f32, radius: f32) -> vec3f {
    return transmittance_to_top(height, mu_s) * above_horizon(height, mu_s, radius);
}

// The same at each wavelength.
fn light_through(height: f32, mu_s: f32, radius: f32) -> Spectrum {
    let seen = above_horizon(height, mu_s, radius);
    var t = through_columns(columns_to_top(height, mu_s));
    for (var k = 0u; k < GROUPS; k++) {
        t[k] *= seen;
    }
    return t;
}

// Light scattered more than once, per unit of illuminance outside the
// atmosphere and per unit of scattering coefficient, at each
// wavelength: Hillaire's Ψms.
fn multiple_scattering(height: f32, mu_s: f32) -> Spectrum {
    let uv = vec2f(
        texel_coord(sun_coord(mu_s), MULTIPLE_SCATTERING_SIZE.x),
        texel_coord(height_coord(height), MULTIPLE_SCATTERING_SIZE.y),
    );
    var ms: Spectrum;
    for (var k = 0u; k < GROUPS; k++) {
        ms[k] = textureSampleLevel(multiple_scattering_lut, lut_sampler, tile_uv(uv, f32(k), f32(GROUPS)), 0.0);
    }
    return ms;
}

fn irradiance_uv(height: f32, mu_s: f32) -> vec2f {
    return vec2f(
        texel_coord(sun_coord(mu_s), IRRADIANCE_SIZE.x),
        texel_coord(height_coord(height), IRRADIANCE_SIZE.y),
    );
}

// The illuminance the sky sheds on level ground at a height, per unit
// of the illuminance of a light at cosine mu_s from the zenith outside
// the atmosphere: everything the air scatters towards it, the light
// itself not included. As colour.
fn sky_irradiance(height: f32, mu_s: f32) -> vec3f {
    let uv = tile_uv(irradiance_uv(height, mu_s), 4.0, IRRADIANCE_TILES);
    return textureSampleLevel(irradiance_lut, lut_sampler, uv, 0.0).rgb;
}

// The same at each wavelength.
fn sky_irradiance_spectrum(height: f32, mu_s: f32) -> Spectrum {
    let uv = irradiance_uv(height, mu_s);
    var e: Spectrum;
    for (var k = 0u; k < GROUPS; k++) {
        e[k] = textureSampleLevel(irradiance_lut, lut_sampler, tile_uv(uv, f32(k), IRRADIANCE_TILES), 0.0);
    }
    return e;
}

// A light as the atmosphere sees it at the start of a ray: cosine from
// the zenith and from the ray, and its angular radius.
struct Light {
    mu_s: f32,
    nu: f32,
    radius: f32,
}

// What a ray through the air gathers, at each wavelength: light
// scattered towards its start from each of two lights, per unit of each
// light's irradiance outside the atmosphere, and the transmittance
// along it.
struct Gathered {
    first: Spectrum,
    second: Spectrum,
    transmittance: Spectrum,
    // The fraction of light that the air along the ray would scatter
    // towards its start if it came evenly from everywhere: the f_ms of
    // Hillaire's multiple scattering, before the average over directions.
    scattered: Spectrum,
}

// Marches a ray from radius r (from the planet's centre, ground at
// `bottom`), at cosine mu from the zenith, for `length` metres in
// `steps` steps, and gathers what the air scatters towards its start
// from two lights. With `isotropic` the lights are scattered evenly in
// every direction and not at all more than once, which is how the table
// of multiple scattering is made.
// With `clouded`, each light at each step is dimmed by what the cloud
// layers above the step let through of it on average (`cloud_light`):
// the haze and the sky under an overcast are lit by little sunlight.
fn march(r: f32, mu: f32, length: f32, bottom: f32, first: Light, second: Light, steps: u32, isotropic: bool, clouded: bool) -> Gathered {
    var gathered = Gathered(spectrum(0.0), spectrum(0.0), spectrum(1.0), spectrum(0.0));
    // Steps growing as the square of their number: short near the
    // start, where a ray from low down crosses the haze and the densest
    // air, long where the air is thin.
    var phase_1 = vec2f(1.0 / (4.0 * PI));
    var phase_2 = vec2f(1.0 / (4.0 * PI));
    if !isotropic {
        phase_1 = vec2f(rayleigh_phase(first.nu), mie_phase(first.nu));
        phase_2 = vec2f(rayleigh_phase(second.nu), mie_phase(second.nu));
    }
    for (var i = 0u; i < steps; i++) {
        let t0 = length * pow(f32(i) / f32(steps), 2.0);
        let t1 = length * pow(f32(i + 1u) / f32(steps), 2.0);
        let t = 0.5 * (t0 + t1);
        let dt = t1 - t0;
        let r_t = sqrt(max(t * t + 2.0 * r * mu * t + r * r, 0.0));
        let height = r_t - bottom;
        let d = densities(height);
        let mu_1 = (r * first.mu_s + t * first.nu) / r_t;
        let mu_2 = (r * second.mu_s + t * second.nu) / r_t;
        var sun_1 = light_through(height, mu_1, first.radius);
        var sun_2 = light_through(height, mu_2, second.radius);
        var ms_1 = spectrum(0.0);
        var ms_2 = spectrum(0.0);
        if !isotropic {
            ms_1 = multiple_scattering(height, mu_1);
            ms_2 = multiple_scattering(height, mu_2);
        }
        if clouded && cloud_any() {
            // Under clouds the air is lit by what the layers above let
            // through: the direct light as much as they leave it, and
            // the sky's and the sun's that they spread, evenly, as
            // `lighting_at` has it for a surface. In clear air nothing
            // changes.
            ms_1 = clouded_air(&sun_1, ms_1, height, mu_1, first.radius);
            ms_2 = clouded_air(&sun_2, ms_2, height, mu_2, second.radius);
        }
        for (var k = 0u; k < GROUPS; k++) {
            let rayleigh = atmosphere.rayleigh_scattering[k] * d.x;
            let mie = atmosphere.mie_scattering[k] * d.y;
            let scattering = rayleigh + mie;
            let extinction = rayleigh + atmosphere.mie_extinction[k] * d.y + atmosphere.ozone_absorption[k] * d.z;
            let step = exp(-extinction * dt);
            // The light scattered in the step reaches the start of the
            // ray through what lies before the step, and through the
            // step itself as far as it got: the integral of
            // exp(-extinction s) over it.
            let through = gathered.transmittance[k] * (1.0 - step) / max(extinction, vec4f(1e-12));
            let once_1 = sun_1[k] * (rayleigh * phase_1.x + mie * phase_1.y) + ms_1[k] * scattering;
            let once_2 = sun_2[k] * (rayleigh * phase_2.x + mie * phase_2.y) + ms_2[k] * scattering;
            gathered.scattered[k] += scattering * through;
            gathered.first[k] += once_1 * through;
            gathered.second[k] += once_2 * through;
            gathered.transmittance[k] *= step;
        }
    }
    return gathered;
}

// Where a ray from radius r at cosine mu starts and stops in the air:
// from where it enters the atmosphere, if it starts outside, to where it
// meets the ground or leaves. x: start, y: end; y < 0 if it misses the
// atmosphere altogether.
fn through_air(r: f32, mu: f32, bottom: f32) -> vec2f {
    let top = bottom + top_height();
    let exit = to_sphere(r, mu, top);
    if exit < 0.0 {
        return vec2f(0.0, -1.0);
    }
    var start = 0.0;
    if r > top {
        // Outside: it enters where it first meets the top, if it comes
        // in at all.
        let disc = r * r * (mu * mu - 1.0) + top * top;
        start = -r * mu - sqrt(max(disc, 0.0));
        if start < 0.0 {
            return vec2f(0.0, -1.0);
        }
    }
    let ground = to_ground(r, mu, bottom);
    return vec2f(start, select(exit, ground, ground >= 0.0));
}

// A ray and its lights moved `t` metres along it: the radius, the
// cosine from the zenith, and the lights' cosines from it, there.
struct Ray {
    r: f32,
    mu: f32,
    first: Light,
    second: Light,
}

fn advance(r: f32, mu: f32, first: Light, second: Light, t: f32) -> Ray {
    let r_t = sqrt(max(t * t + 2.0 * r * mu * t + r * r, 1.0));
    return Ray(
        r_t,
        (r * mu + t) / r_t,
        Light((r * first.mu_s + t * first.nu) / r_t, first.nu, first.radius),
        Light((r * second.mu_s + t * second.nu) / r_t, second.nu, second.radius),
    );
}

// The planet, seen from the camera: its centre relative to the camera
// is -up * planet.z.
fn camera_radius() -> f32 {
    return frame.planet.z;
}

fn ground_radius() -> f32 {
    return frame.planet.x;
}

// The cosine of the angle below which a ray from the camera meets the
// ground, as a cosine from the zenith.
fn horizon_mu(r: f32, bottom: f32) -> f32 {
    let s = min(bottom / r, 1.0);
    return -sqrt(1.0 - s * s);
}

// The camera's radius and the planet's the sky-view table was made for,
// which may be a frame or more before (render/src/sky_view.rs): its
// rows are placed by them.
fn sky_view_radii() -> vec2f {
    return vec2f(frame.sky_x.w, frame.sky_y.w);
}

// Where a direction from the camera is kept in a table of the
// directions around it, `rows` high: Hillaire's mapping, with texels
// gathered at the horizon of a camera at radius `radii.x` over ground
// at radius `radii.y`, and around it the azimuth from the sun, gathered
// towards the sun. Fixed to the world, not to the view: what the table
// holds for a direction does not change as the camera turns. The
// sky-view table and the haze volume both use it.
fn around_uv(dir: vec3f, radii: vec2f, rows: f32) -> vec2f {
    let r = radii.x;
    let bottom = radii.y;
    let up = frame.up.xyz;
    let mu = clamp(dot(dir, up), -1.0, 1.0);
    let cos_beta = sqrt(max(1.0 - (bottom / max(r, bottom)) * (bottom / max(r, bottom)), 0.0));
    let beta = acos(cos_beta);
    let zenith_horizon = PI - beta;
    let zenith = acos(mu);
    var v: f32;
    if zenith < zenith_horizon {
        let x = zenith / zenith_horizon;
        v = (1.0 - sqrt(1.0 - x)) * 0.5;
    } else {
        let x = (zenith - zenith_horizon) / max(beta, 1e-5);
        v = sqrt(clamp(x, 0.0, 1.0)) * 0.5 + 0.5;
    }
    let azimuth = atan2(dot(dir, frame.sky_y.xyz), dot(dir, frame.sky_x.xyz));
    let a = azimuth / PI;
    let u = 0.5 + 0.5 * sign(a) * sqrt(abs(a));
    return vec2f(u, texel_coord(v, rows));
}

// The direction a texel of such a table is for.
fn around_dir(uv: vec2f, radii: vec2f, rows: f32) -> vec3f {
    let s = radii.y / max(radii.x, radii.y);
    let cos_beta = sqrt(max(1.0 - s * s, 0.0));
    let beta = acos(cos_beta);
    let zenith_horizon = PI - beta;
    let v = unit_from_texel(uv.y, rows);
    var zenith: f32;
    if v < 0.5 {
        let c = 1.0 - 2.0 * v;
        zenith = (1.0 - c * c) * zenith_horizon;
    } else {
        let c = 2.0 * v - 1.0;
        zenith = zenith_horizon + c * c * beta;
    }
    let a = 2.0 * uv.x - 1.0;
    let azimuth = sign(a) * a * a * PI;
    let horizontal = cos(azimuth) * frame.sky_x.xyz + sin(azimuth) * frame.sky_y.xyz;
    return cos(zenith) * frame.up.xyz + sin(zenith) * horizontal;
}

fn sky_view_uv(dir: vec3f) -> vec2f {
    return around_uv(dir, sky_view_radii(), SKY_VIEW_SIZE.y);
}

// The direction a texel of the sky-view table is for.
fn sky_view_dir(uv: vec2f) -> vec3f {
    return around_dir(uv, sky_view_radii(), SKY_VIEW_SIZE.y);
}

// The haze volume's directions: around the camera where it was when the
// volume was made. It is made and kept with the sky-view table
// (render/src/sky_view.rs), for the same radii.
fn haze_uv(dir: vec3f) -> vec2f {
    return around_uv(dir, sky_view_radii(), AERIAL_SIZE);
}

fn haze_dir(uv: vec2f) -> vec3f {
    return around_dir(uv, sky_view_radii(), AERIAL_SIZE);
}

// The sky's luminance in a direction from the camera, sun and moon not
// included, cd/m², and below the horizon the ground's at the distance
// the sea-level sphere is met.
fn sky_luminance(dir: vec3f) -> vec3f {
    // The table holds it times the exposure it was made with, as the
    // scene does, to keep a night sky within what 16-bit floats resolve.
    return textureSampleLevel(sky_view_lut, lut_sampler, sky_view_uv(dir), 0.0).rgb / frame.exposure.y;
}

// The camera's sun and moon, as `march` takes them, for a ray from the
// camera.
fn camera_light(dir: vec3f, light: vec3f, radius: f32) -> Light {
    return Light(dot(light, frame.up.xyz), dot(dir, light), radius);
}

// The haze between the camera and a point `distance` metres away along
// a pixel's ray: the light it adds, cd/m², and how much of what is
// behind it comes through. `pixel` is the fragment's position in pixels.
struct Haze {
    added: vec3f,
    transmittance: vec3f,
}

// The height below which the haze volume's slices lie, m: nearly all
// the air's mass and all its haze.
const HAZE_TOP = 30000.0;

// Where along a ray from the camera the haze volume's slices start: at
// the camera, or, from above HAZE_TOP, where the ray comes down to it.
// Most of a ray from near space crosses air too thin to show, and the
// slices are spent where it does.
fn haze_start(dir: vec3f) -> f32 {
    let r = camera_radius();
    let top = ground_radius() + HAZE_TOP;
    if r <= top {
        return 0.0;
    }
    let mu = dot(dir, frame.up.xyz);
    let disc = r * r * (mu * mu - 1.0) + top * top;
    if disc < 0.0 || mu > 0.0 {
        return 0.0;
    }
    return max(-r * mu - sqrt(disc), 0.0);
}

// The distance along a ray from the camera of a slice of the haze
// volume, numbered from 0 and in between: they lie at distances growing
// as the square of their number after their start.
fn slice_distance(start: f32, slice: f32) -> f32 {
    let s = (slice + 0.5) / AERIAL_SIZE;
    return start + frame.aerial.x * s * s;
}

// The haze between the camera and a point `distance` metres away along
// the ray `dir`.
fn haze(dir: vec3f, distance: f32) -> Haze {
    // No aerial perspective (`Tuning::no_aerial`): the air is not read.
    if tuned(TUNED_NO_AERIAL) {
        return Haze(vec3f(0.0), vec3f(1.0));
    }
    let uv = haze_uv(dir);
    // The inverse of slice_distance.
    let w = sqrt(max(distance - haze_start(dir), 0.0) * frame.aerial.y) * AERIAL_SIZE - 0.5;
    let slice = clamp(floor(w), -1.0, AERIAL_SIZE - 1.0);
    let f = clamp(w - slice, 0.0, 1.0);
    // Within a slice, texel centres only, so as not to read the next.
    let x = clamp(uv.x * AERIAL_SIZE, 0.5, AERIAL_SIZE - 0.5);
    let y = uv.y;
    let atlas = AERIAL_SIZE * AERIAL_SIZE;
    let near = vec2f((max(slice, 0.0) * AERIAL_SIZE + x) / atlas, y);
    let far = vec2f((min(slice + 1.0, AERIAL_SIZE - 1.0) * AERIAL_SIZE + x) / atlas, y);
    // Each half of the atlas is `atlas` wide; the transmittance's is the
    // right one.
    let half_way = vec2f(0.5, 0.0);
    let to_half = vec2f(0.5, 1.0);
    var s0 = textureSampleLevel(aerial_lut, lut_sampler, near * to_half, 0.0).rgb;
    var t0 = textureSampleLevel(aerial_lut, lut_sampler, near * to_half + half_way, 0.0).rgb;
    let s1 = textureSampleLevel(aerial_lut, lut_sampler, far * to_half, 0.0).rgb;
    let t1 = textureSampleLevel(aerial_lut, lut_sampler, far * to_half + half_way, 0.0).rgb;
    // Before the first slice, nothing between.
    if slice < 0.0 {
        s0 = vec3f(0.0);
        t0 = vec3f(1.0);
    }
    // Beyond the last slice, the last.
    let g = select(f, 1.0, w >= AERIAL_SIZE - 1.0);
    // The volume holds the light times the exposure it was made with, as
    // the sky-view table does.
    return Haze(mix(s0, s1, g) / frame.exposure.y, mix(t0, t1, g));
}

// The light of the night sky itself, airglow and stars too faint to be
// drawn, in a direction `mu` from the camera's zenith, seen through
// `transmittance` of air, cd/m². It is brighter towards the horizon, where
// a line of sight crosses more of the glowing layer high up, and dimmer
// where the air below takes more of it out: Krisciunas and Schaefer, "A
// model of the brightness of moonlight", PASP 103, 1033 (1991),
// equations 2 and 3, B(Z) = B_zen 10^(-0.4 k (X - 1)) X with
// X = (1 - 0.96 sin² Z)^-1/2, the extinction taken from this atmosphere
// as the transmittance along the line of sight over that straight up.
// `frame.night` is B_zen, the zenith's as seen from the ground.
fn night_sky(mu: f32, transmittance: vec3f) -> vec3f {
    let x = 1.0 / sqrt(max(1.0 - 0.96 * (1.0 - mu * mu), 0.04));
    let zenith = transmittance_to_top(camera_radius() - ground_radius(), 1.0);
    return frame.night.xyz * x * transmittance / max(zenith, vec3f(1e-6));
}

// The light that reaches level ground at a height from a light at
// cosine mu_s from its zenith, directly and from the sky, per unit of
// the light's irradiance outside the atmosphere, at each wavelength.
fn ground_light(height: f32, mu_s: f32, radius: f32) -> Spectrum {
    var e = sky_irradiance_spectrum(height, mu_s);
    let direct = light_through(height, mu_s, radius);
    for (var k = 0u; k < GROUPS; k++) {
        e[k] += direct[k] * max(mu_s, 0.0);
    }
    return e;
}

// The light a step of air `height` m above sea level scatters from a
// light at cosine mu_s under the cloud layers: its direct light
// `direct` (`light_through`) dimmed in place by what the layers let
// through, and the light scattered more than once `ms` as much, with
// the diffuse light the layers let through (`cloud_light`) added as
// even light, per steradian, less what the clear sky's diffuse light
// would have been, which `ms` and the scattering of the sky's light
// already stand for. Returns the new `ms`.
fn clouded_air(direct: ptr<function, Spectrum>, ms: Spectrum, height: f32, mu_s: f32, radius: f32) -> Spectrum {
    let c = cloud_light(vec3f(0.0), height, max(mu_s, 0.0), false);
    let sky = sky_irradiance_spectrum(height, mu_s);
    var out: Spectrum;
    for (var k = 0u; k < GROUPS; k++) {
        let d = (*direct)[k];
        let down = sky[k] * c.sky + d * max(mu_s, 0.0) * c.diffused;
        out[k] = ms[k] * c.direct + max(down - sky[k] * c.direct, vec4f(0.0)) / (4.0 * PI);
        (*direct)[k] = d * c.direct;
    }
    return out;
}

// The light `e` that reaches level ground at sea level from a light at
// cosine mu_s (`ground_light`), under the cloud layers: the direct part
// as much as they let through, the sky's as much as they let through
// diffusely, with the direct light they spread (`cloud_light`).
fn clouded_ground(e: Spectrum, mu_s: f32, radius: f32) -> Spectrum {
    let c = cloud_light(vec3f(0.0), 0.0, max(mu_s, 0.0), false);
    let direct = light_through(0.0, mu_s, radius);
    var out: Spectrum;
    for (var k = 0u; k < GROUPS; k++) {
        let d = direct[k] * max(mu_s, 0.0);
        out[k] = (e[k] - d) * c.sky + d * (c.direct + c.diffused);
    }
    return out;
}

// The light of the land's lights scattered by the air into a ray from
// the camera between `t0` and `t1` metres along it, cd/m²: the sky's
// glow over a city at night. A point of the air is lit from below by
// the land's light under it, as by a level ground of the exitance the
// glow field has there (`city_glow`), through the air between; its
// radiance is M / π from every direction below, and what it scatters
// towards the eye, its phase function taken as even over the lower
// half of the sphere, is β M / 2π. Marched in 12 steps growing as the
// square of their number, to at most 300 km. Single scattering only:
// the glow's light scattered again is left out.
fn skyglow(dir: vec3f, t0: f32, t1: f32) -> vec3f {
    let night = city_night();
    let far = min(t1, t0 + 3e5);
    if night <= 0.0 || far <= t0 {
        return vec3f(0.0);
    }
    let r = camera_radius();
    let bottom = ground_radius();
    let ground = columns_to_top(0.0, 1.0);
    var sum = spectrum(0.0);
    var through = spectrum(1.0);
    let steps = 12u;
    for (var s = 0u; s < steps; s++) {
        let a = t0 + (far - t0) * pow(f32(s) / f32(steps), 2.0);
        let b = t0 + (far - t0) * pow(f32(s + 1u) / f32(steps), 2.0);
        let t = 0.5 * (a + b);
        let dt = b - a;
        let p = dir * t;
        let height = length(p + frame.up.xyz * r) - bottom;
        let m = city_glow(p, max(height, 0.0));
        let d = densities(max(height, 0.0));
        let up = through_columns(max(ground - columns_to_top(max(height, 0.0), 1.0), vec3f(0.0)));
        for (var k = 0u; k < GROUPS; k++) {
            let scattering = atmosphere.rayleigh_scattering[k] * d.x + atmosphere.mie_scattering[k] * d.y;
            let extinction = atmosphere.rayleigh_scattering[k] * d.x + atmosphere.mie_extinction[k] * d.y + atmosphere.ozone_absorption[k] * d.z;
            let step = exp(-extinction * dt);
            sum[k] += through[k] * (1.0 - step) / max(extinction, vec4f(1e-12)) * scattering * up[k] * (m / (2.0 * PI));
            through[k] *= step;
        }
    }
    return colour(sum) * frame.city_light.rgb * night;
}

// The light the air adds along a ray from the camera, up to `distance`
// metres or the ground, cd/m², and its transmittance, marched in
// `steps`. With `ground`, where the ray meets the ground the ground at
// sea level is added, lit by the sun, the moon and the sky: what is seen
// where no terrain is drawn.
//
// The transmittance is of light at sixteen wavelengths, and what it is
// applied to, a surface's light, is in three channels. It is the
// transmittance of the light a grey level surface at the end of the ray
// sends back, lit by the sun and the sky there: within each channel the
// wavelengths count as much as that light has of them. At sunset a
// surface's light is as red within the red channel as the sunlight that
// lights it, and the haze takes out its shorter wavelengths more.
fn along(dir: vec3f, distance: f32, steps: u32, with_ground: bool) -> Haze {
    let r = camera_radius();
    let bottom = ground_radius();
    let mu = clamp(dot(dir, frame.up.xyz), -1.0, 1.0);
    let path = through_air(r, mu, bottom);
    if path.y < 0.0 || distance <= path.x {
        return Haze(vec3f(0.0), vec3f(1.0));
    }
    // The haze volume's rays (`with_ground` false) go on through the
    // sea-level sphere as through air at sea level: land beyond where a
    // texel's ray meets that sphere is seen through haze that changes
    // smoothly from texel to texel.
    let end = min(select(to_sphere(r, mu, bottom + top_height()), path.y, with_ground), distance);
    let sun = camera_light(dir, frame.sun_dir.xyz, frame.sun_dir.w);
    let moon = camera_light(dir, frame.moon_dir.xyz, frame.moon_dir.w);
    let start = advance(r, mu, sun, moon, path.x);
    let g = march(start.r, start.mu, end - path.x, bottom, start.first, start.second, steps, false, true);
    let transmittance = colour(g.transmittance);
    // The night sky's own light lights the air too, from every side: a
    // path lit evenly by a luminance B glows towards B as it grows thick,
    // as B (1 - T) for a transmittance T along it. Without it the
    // horizon of a moonless night, where a line of sight crosses the
    // most air, would be black.
    var added = colour(g.first) * frame.sun_light.xyz + colour(g.second) * frame.moon_light.xyz
        + frame.night.xyz * (1.0 - transmittance) + skyglow(dir, path.x, end);
    let ground = to_ground(r, mu, bottom);
    if ground >= 0.0 && ground <= distance && with_ground {
        let at = advance(r, mu, sun, moon, ground);
        var e_sun = ground_light(0.0, at.first.mu_s, sun.radius);
        var e_moon = ground_light(0.0, at.second.mu_s, moon.radius);
        // Under clouds, what the layers above let through to it: an
        // overcast's ground beyond the terrain is not in sunshine.
        if cloud_any() {
            e_sun = clouded_ground(e_sun, at.first.mu_s, sun.radius);
            e_moon = clouded_ground(e_moon, at.second.mu_s, moon.radius);
        }
        var seen_sun: Spectrum;
        var seen_moon: Spectrum;
        for (var k = 0u; k < GROUPS; k++) {
            seen_sun[k] = e_sun[k] * g.transmittance[k];
            seen_moon[k] = e_moon[k] * g.transmittance[k];
        }
        added += atmosphere.misc.z / PI * (colour(seen_sun) * frame.sun_light.xyz + colour(seen_moon) * frame.moon_light.xyz);
    } else if ground < 0.0 && distance > 1e11 {
        added += night_sky(mu, transmittance);
    }
    if with_ground {
        return Haze(added, transmittance);
    }
    // What a grey surface at the end sends back, lit by the sun and the
    // sky, and a little of the sun's light as it is outside the air, so
    // that at night, or where nothing lights it, the wavelengths count
    // as the sun has them.
    let at = advance(r, mu, sun, moon, end);
    let lit = ground_light(max(at.r - bottom, 0.0), at.first.mu_s, sun.radius);
    var surface: Spectrum;
    var seen: Spectrum;
    for (var k = 0u; k < GROUPS; k++) {
        surface[k] = lit[k] + vec4f(1e-6);
        seen[k] = surface[k] * g.transmittance[k];
    }
    return Haze(added, colour(seen) / max(colour(surface), vec3f(1e-12)));
}

// Henyey and Greenstein's phase function, per steradian.
fn hg(g: f32, nu: f32) -> f32 {
    let d = max(1.0 + g * g - 2.0 * g * nu, 1e-4);
    return (1.0 - g * g) / (4.0 * PI * d * sqrt(d));
}

fn cloud_phase(nu: f32, scale: f32) -> f32 {
    return mix(hg(-0.3 * scale, nu), hg(0.8 * scale, nu), 0.75);
}

// Where along a ray from the camera at cosine `mu` the air is below
// `h` m above sea level: from x to y, empty if y < x.
fn below(h: f32, mu: f32) -> vec2f {
    let r = camera_radius();
    let c = (frame.planet.w - h) * (2.0 * ground_radius() + h + frame.planet.w);
    let b = r * mu;
    let disc = b * b - c;
    if disc < 0.0 {
        return vec2f(1.0, -1.0);
    }
    // The two roots of t² + 2 b t + c, without cancellation.
    let q = -(b + select(-1.0, 1.0, b >= 0.0) * sqrt(disc));
    let t0 = q;
    let t1 = c / select(q, -1e-30, q == 0.0);
    return vec2f(min(t0, t1), max(t0, t1));
}
