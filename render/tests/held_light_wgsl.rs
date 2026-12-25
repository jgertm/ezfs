//! Light kept in 16-bit floats, which end at 65,504: what
//! render/shaders/rain_map.wgsl stores of the sun's light, and what the
//! clouds' march and their resolve pack. A compute pass in the pinned
//! headless Chrome runs the shaders' own code with the highest sun, at the
//! exposures from the brightest day's to the darkest night's. None may store
//! more than the floats hold, and at a day's exposure the light must come
//! back as it was.
//!
//! In a browser because only a GPU runs the shaders.

use std::io;

use compute::{FLOATS, Pass};
use render::Metered;
use render::metering::target;

/// The largest finite 16-bit float (IEEE 754-2019, binary16).
const LARGEST: f64 = 65504.0;

/// The most a 16-bit float is off by, of the value.
const ROUNDING: f64 = 1.0 / 1024.0;

/// More than the sun's illuminance above the air in any channel, lx: 133.8
/// klx at one astronomical unit (Darula, Kittler and Gueymard, Solar Energy
/// 79, 2005), 1.034 times that at perihelion, and a quarter more, for a
/// channel of linear sRGB may be above the luminance.
const SUN: f32 = 133_800.0 * 1.034 * 1.25;

macro_rules! shader {
    ($name:literal) => {
        include_str!(concat!(env!("SHADERS"), "/", $name, ".wgsl"))
    };
}

/// What the clouds' shaders are joined of (`Draw::sources`, gpu.rs).
const COMMON: [&str; 6] = [shader!("common"), shader!("atmosphere"), shader!("noise"), shader!("clouds"), shader!("lut"), shader!("rain_along")];

/// The light that the rain's map stores, from the highest sun: `cloud_lit`
/// without its tables.
const MAP: &str = "
fn cloud_lit(q: vec3f, zq: f32, t: f32, sun: vec3f, moon: vec3f) -> Lit {
    return Lit(vec3f(LIGHT), vec3f(0.0), vec3f(LIGHT), 0.0, 1.0, zq, t);
}
fn stored() -> array<vec4f, 3> {
    let light = vec4f(vec3f(LIGHT) * frame.exposure.x, 1.0);
    let w = pack(Out(light, vec2f(0.0), vec2f(0.0), 0.0));
    return array(fs_map(vec4f(0.5, RAIN_MAP.y + 0.5, 0.0, 1.0)), fs_map(vec4f(0.5, 2.0 * RAIN_MAP.y + 0.5, 0.0, 1.0)), vec4f(unpack2x16float(w.x), unpack2x16float(w.y)));
}
";

/// The light that the clouds' resolve keeps.
const RESOLVE: &str = "
fn stored() -> array<vec4f, 3> {
    let light = kept(pack(Kept(vec4f(vec3f(LIGHT) * frame.exposure.x, 1.0), vec2f(0.0), 0.0))).light;
    return array(light, light, light);
}
";

const MAIN: &str = "
@group(0) @binding(0) var<storage, read> exposures: array<f32>;
@group(0) @binding(1) var<storage, read_write> given: array<f32>;
@compute @workgroup_size(1)
fn main(@builtin(global_invocation_id) id: vec3u) {
    frame.exposure = vec4f(exposures[id.x]);
    var lights = stored();
    for (var i = 0u; i < 9u; i++) {
        given[9u * id.x + i] = lights[i / 3u][i % 3u];
    }
}
";

/// `text` with `from`, which must be there once, as `to`.
fn swapped(text: &str, from: &str, to: &str) -> String {
    assert_eq!(text.matches(from).count(), 1, "{from}");
    text.replace(from, to)
}

/// The shader's code for the pass: the renderer's, its frame a variable, and
/// `own` after it.
fn code(parts: &[&str], own: &str) -> String {
    let joined = [&COMMON[..], parts].concat().join("\n");
    let joined = render::shader::preprocess(&joined, &["RAIN"]).expect("the shaders preprocess");
    let joined = swapped(&joined, "@group(0) @binding(0) var<uniform> frame: Frame;", "var<private> frame: Frame;");
    let joined = swapped(&joined, "@group(0) @binding(22) var<uniform> clouds: Clouds;", "var<private> clouds: Clouds;");
    format!("{joined}{}{MAIN}", own.replace("LIGHT", &format!("{SUN:.1}")))
}

#[test]
fn the_light_kept_fits_16_bit_floats() -> io::Result<()> {
    let read = |incident: f64, picture: f64, sun: f64| {
        let metered = Metered { picture: picture.log2(), incident: incident.log2(), highlight: -24.0, lights: -24.0, ev100: 0.0, sun, frame: 0 };
        render::exposure(target(metered))
    };
    // The brightest day; and the darkest that the meter reads, below any
    // night: the first frames after a jump of the clock have its exposure.
    let day = read(SUN as f64, 1e-6, 90.0);
    let night = read(2f64.powi(-24), 2f64.powi(-24), -90.0);
    assert!(night as f64 * SUN as f64 > 10.0 * LARGEST, "the night's exposure, {night}, is no trial");
    let steps = 64;
    let exposures: Vec<f32> = (0..=steps).map(|k| day * (night / day).powf(k as f32 / steps as f32)).collect();
    let input: Vec<u32> = exposures.iter().map(|e| e.to_bits()).collect();

    let march = shader!("cloud_march").replace("fn cloud_lit(", "fn cloud_lit_computed(");
    // An entry point cannot be called.
    let map = swapped(shader!("rain_map"), "@fragment\nfn fs_map(@builtin(position) at: vec4f) -> @location(0) vec4f", "fn fs_map(at: vec4f) -> vec4f");
    let texture = "device => [[], [{binding: 11, resource: device.createTexture({size: [1, 1], format: 'rgba16float', usage: GPUTextureUsage.TEXTURE_BINDING}).createView()}]]";
    let (_server, mut chrome) = compute::page("rain_map.wgsl")?;
    for (name, code, bindings) in [
        ("the rain's map and the march", code(&[&march, &map], MAP), texture),
        ("the resolve", code(&[shader!("cloud_resolve")], RESOLVE), compute::NO_BINDINGS),
    ] {
        let given = compute::run(&mut chrome, &Pass { code: &code, input: &input, output: 9 * input.len(), workgroups: input.len(), bindings, gather: FLOATS })?;
        assert_eq!(given.len(), 9 * exposures.len());
        for (stored, &exposure) in given.chunks(9).zip(&exposures) {
            let light = SUN as f64 * exposure as f64;
            for (i, &c) in stored.iter().enumerate() {
                assert!((0.0..=LARGEST).contains(&c), "{name}, {i}: {c} at the exposure {exposure}");
                if light < 0.9 * LARGEST {
                    assert!((c / light - 1.0).abs() <= ROUNDING, "{name}, {i}: {c}, not {light}, at the exposure {exposure}");
                }
            }
        }
    }
    Ok(())
}
