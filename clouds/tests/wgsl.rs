//! render/shaders/clouds.wgsl against the crate, on the GPU: a compute
//! pass in the pinned headless Chrome works out `cloud_extinction_shape`
//! at a few thousand places for layers of cumulus, stratocumulus and
//! cirrus and a marine layer, from the uniform the renderer packs
//! (`render::clouds::uniform`), the noise the build makes and a marine
//! map; each is held to `clouds::field::extinction`. What the
//! instruments report is then what is drawn, but for the detail's
//! erosion at the edges, which only the GPU has.
//!
//! The renderer reads the noise and the weather map from textures
//! filtered by the GPU. Here the shader's reads of them are replaced by
//! the same filters worked out from their texels, the noise's from the
//! build's file and the weather map's from the crate's
//! `field::weather_texel`, so that the field and the shader are tested;
//! what is left out is the GPU's filtering, a few parts in ten thousand.
//! The weather map's texels as render/shaders/cloud_weather.wgsl draws
//! them are held to the crate's too.

use std::io;
use std::path::Path;

use browser::Chrome;
use clouds::field::{Setup, WEATHER_SIZE, extinction, weather_texel};
use clouds::marine::{MarineMap, build};
use clouds::{Clouds, Kind, Layer, Marine};
use glam::DVec3;
use noise::xxh32;

const PLACES: usize = 4096;

/// How far the shader's extinction may be from the crate's, per m: of
/// the largest a cumulus has, 0.15, a thousandth, and as much again of
/// the value.
fn tolerance(sigma: f64) -> f64 {
    1.5e-4 + 1e-3 * sigma
}

/// What stands in for the renderer's frame: the fields clouds.wgsl reads.
const PRELUDE: &str = "
struct Frame {
    field_origin: vec4f,
    field_east: vec4f,
    field_north: vec4f,
    up: vec4f,
    planet: vec4f,
}
@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(2) var lut_sampler: sampler;
const HEIGHTFIELD_SIZE = 256.0;
const HEIGHTFIELD_SPACING = array<f32, 2>(60.0, 480.0);
fn camera_radius() -> f32 {
    return frame.planet.z;
}
";

/// The textures' texels, filtered: what the GPU does with them.
const TABLE: &str = "
@group(1) @binding(0) var<storage, read> cloud_in: array<vec4f>;
@group(1) @binding(1) var<storage, read_write> cloud_out: array<f32>;
// The shapes' first level, a texel to a word, red in the low byte.
@group(1) @binding(2) var<storage, read> low_texels: array<u32>;
// The weather map's texels, as the crate has them.
@group(1) @binding(3) var<storage, read> weather_texels: array<vec4f>;
// Texels of the weather map to draw, and what they come to.
@group(1) @binding(4) var<storage, read> weather_in: array<vec2f>;
@group(1) @binding(5) var<storage, read_write> weather_out: array<vec4f>;

fn cloud_low_computed(c: vec3f) -> vec4f {
    let at = c - 0.5;
    let b = floor(at);
    let f = at - b;
    var sum = vec4f(0.0);
    for (var corner = 0u; corner < 8u; corner++) {
        let o = vec3f(f32(corner & 1u), f32((corner >> 1u) & 1u), f32((corner >> 2u) & 1u));
        let w = select(1.0 - f, f, o == vec3f(1.0));
        let t = vec3i(b + o);
        let texel = vec3u((t % 128 + 128) % 128);
        sum += w.x * w.y * w.z * unpack4x8unorm(low_texels[(texel.z * 128u + texel.y) * 128u + texel.x]);
    }
    return sum;
}

fn cloud_weather_computed(uv: vec2f) -> vec4f {
    let n = clouds.grid_east.w;
    let at = uv * n - 0.5;
    let i = min(vec2u(floor(at)), vec2u(u32(n) - 2u));
    let f = at - vec2f(i);
    let row = u32(n);
    let k = i.y * row + i.x;
    let below = mix(weather_texels[k], weather_texels[k + 1u], f.x);
    let above = mix(weather_texels[k + row], weather_texels[k + row + 1u], f.x);
    return mix(below, above, f.y);
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3u) {
    if id.x < arrayLength(&weather_in) {
        weather_out[id.x] = cloud_weather_texel(weather_in[id.x]);
    }
    if id.x >= arrayLength(&cloud_in) {
        return;
    }
    let q = cloud_in[id.x];
    let covers = cloud_weather(q.xyz);
    cloud_out[2u * id.x] = cloud_extinction_shape(q.xyz, q.w, covers, 0.0, 0.0, CLOUD_SEEN);
    cloud_out[2u * id.x + 1u] = cloud_rain(q.xyz, q.w, covers);
}
";

const RUN: &str = "
(async () => {
    const adapter = await navigator.gpu.requestAdapter();
    const device = await adapter.requestDevice({requiredLimits: {maxStorageBufferBindingSize: adapter.limits.maxStorageBufferBindingSize}});
    device.pushErrorScope('validation');
    const module = device.createShaderModule({code: __CODE__});
    const messages = (await module.getCompilationInfo()).messages.filter(m => m.type === 'error');
    if (messages.length) throw new Error(messages.map(m => `${m.lineNum}: ${m.message}`).join('; '));
    const pipeline = await device.createComputePipelineAsync({layout: 'auto', compute: {module, entryPoint: 'main'}});
    const uniform = (words) => {
        const data = new Uint32Array(words);
        const buffer = device.createBuffer({size: data.byteLength, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST});
        device.queue.writeBuffer(buffer, 0, data);
        return buffer;
    };
    const storage = (data) => {
        const buffer = device.createBuffer({size: data.byteLength, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST | GPUBufferUsage.COPY_SRC});
        device.queue.writeBuffer(buffer, 0, data);
        return buffer;
    };
    const base64 = (text) => Uint8Array.from(atob(text), c => c.charCodeAt(0)).buffer;
    const map = device.createTexture({size: [256, 256], format: 'rgba16float', usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST});
    device.queue.writeTexture({texture: map}, new Uint16Array(__MAP__), {bytesPerRow: 256 * 8}, [256, 256]);
    const sampler = device.createSampler({magFilter: 'linear', minFilter: 'linear'});
    const input = new Float32Array(__INPUT__);
    const inBuffer = storage(input);
    const outBuffer = storage(new Float32Array(input.length / 2));
    const weatherIn = new Float32Array(__WEATHER_IN__);
    const weatherInBuffer = storage(weatherIn);
    const weatherOutBuffer = storage(new Float32Array(weatherIn.length * 2));
    const low = storage(new Uint32Array(base64(__LOW__)));
    const weather = storage(new Float32Array(base64(__WEATHER__)));
    const frame = device.createBindGroup({layout: pipeline.getBindGroupLayout(0), entries: [
        {binding: 0, resource: {buffer: uniform(__FRAME__)}},
        {binding: 2, resource: sampler},
        {binding: 22, resource: {buffer: uniform(__CLOUDS__)}},
        {binding: 24, resource: map.createView()},
    ]});
    const io = device.createBindGroup({layout: pipeline.getBindGroupLayout(1), entries: [
        {binding: 0, resource: {buffer: inBuffer}},
        {binding: 1, resource: {buffer: outBuffer}},
        {binding: 2, resource: {buffer: low}},
        {binding: 3, resource: {buffer: weather}},
        {binding: 4, resource: {buffer: weatherInBuffer}},
        {binding: 5, resource: {buffer: weatherOutBuffer}},
    ]});
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginComputePass();
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, frame);
    pass.setBindGroup(1, io);
    pass.dispatchWorkgroups(Math.ceil(Math.max(input.length / 4, weatherIn.length / 2) / 64));
    pass.end();
    const read = (from) => {
        const buffer = device.createBuffer({size: from.size, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST});
        encoder.copyBufferToBuffer(from, 0, buffer, 0, from.size);
        return buffer;
    };
    const out = read(outBuffer);
    const weatherOut = read(weatherOutBuffer);
    device.queue.submit([encoder.finish()]);
    await out.mapAsync(GPUMapMode.READ);
    await weatherOut.mapAsync(GPUMapMode.READ);
    const error = await device.popErrorScope();
    if (error) throw new Error(error.message);
    return [Array.from(new Float32Array(out.getMappedRange())), Array.from(new Float32Array(weatherOut.getMappedRange()))];
})()
";

/// IEEE binary16, rounded to nearest, for the normal values the map has.
fn to_half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let e = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    if v == 0.0 || e <= 0 {
        return sign;
    }
    let m = bits & 0x7f_ffff;
    let mut h = ((e as u32) << 10) | (m >> 13);
    let rest = m & 0x1fff;
    if rest > 0x1000 || (rest == 0x1000 && h & 1 == 1) {
        h += 1;
    }
    sign | h as u16
}

fn from_half(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let e = ((h >> 10) & 0x1f) as i32;
    let m = (h & 0x3ff) as f32 / 1024.0;
    if e == 0 { sign * m * 2f32.powi(-14) } else { sign * (1.0 + m) * 2f32.powi(e - 15) }
}

/// Bytes as base 64, for the page: the noise is too much for a list of
/// numbers.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A coast with a ridge and a gap in it, as the map is built over.
fn terrain(n: usize) -> (Vec<f32>, Vec<bool>) {
    let mut ground = vec![0.0f32; n * n];
    let mut water = vec![false; n * n];
    for j in 0..n {
        for i in 0..n {
            let k = j * n + i;
            let x = i as f32;
            ground[k] = if x < 100.0 {
                water[k] = true;
                0.0
            } else if x < 120.0 {
                15.0 * (x - 100.0)
            } else if x < 126.0 {
                if (110..140).contains(&j) { 200.0 } else { 600.0 }
            } else {
                40.0 + 0.5 * (j as f32 % 17.0)
            };
        }
    }
    (ground, water)
}

#[test]
fn the_shader_is_the_crate() -> io::Result<()> {
    let noise = std::fs::read(std::env::var("CLOUD_NOISE").expect("CLOUD_NOISE is set by the build"))?;
    clouds::tables::install(&noise).map_err(io::Error::other)?;
    let tables = clouds::tables::installed();

    let camera = geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.75, -122.45, 600.0));
    let g = geodesy::from_ecef(camera);
    let frame = geodesy::ned_frame(g.lat, g.lon);
    let (north, east, up) = (frame * DVec3::X, frame * DVec3::Y, frame * DVec3::NEG_Z);
    let layer = |kind, oktas, base: f64, top: f64| Some(Layer { kind, oktas, base, top });
    let clouds = Clouds {
        layers: [layer(Kind::Cumulus, 5, 1200.0, 2700.0), layer(Kind::Stratocumulus, 4, 3000.0, 3400.0), layer(Kind::Cirrus, 6, 7600.0, 9400.0), layer(Kind::Cumulus, 4, 3600.0, 7400.0)],
        marine: Some(Marine::SUMMER),
    };
    let setup = Setup::new(&clouds, DVec3::new(-3.0, 7.0, 0.0), 1_784_000_123.5, camera, 0.6);

    // The marine map, centred 5 km east of the camera, in the GPU's
    // 16-bit floats; the crate reads the same values.
    let n = 256;
    let (ground, water) = terrain(n);
    let points = build(n, 480.0, &ground, &water, &water, Marine::SUMMER.inversion);
    let halves: Vec<u16> = points.iter().flat_map(|p| [to_half(p[0]), to_half(p[1]), to_half(p[2] / 1000.0), to_half(1.0)]).collect();
    let rounded: Vec<[f32; 3]> = halves.chunks(4).map(|h| [from_half(h[0]), from_half(h[1]), from_half(h[2]) * 1000.0]).collect();
    let origin = geodesy::to_ecef(geodesy::Geodetic { height: 0.0, ..g }) + east * 5000.0;
    let map = MarineMap { origin, east, north, size: n, spacing: 480.0, points: rounded };

    // The weather map's texels, as the crate has them, each layer a
    // channel; and some to have the GPU draw.
    let size = WEATHER_SIZE as usize;
    let mut weather = vec![0.0f32; size * size * 4];
    for (slot, l) in setup.layers.iter().flatten().enumerate() {
        for j in 0..size {
            for i in 0..size {
                weather[(j * size + i) * 4 + slot] = weather_texel(&setup, l, i as u32, j as u32) as f32;
            }
        }
    }
    let unit = |k: u32, n: u32| (xxh32(0xc10d, &[k, n]) >> 8) as f64 / 16_777_216.0;
    let drawn: Vec<[u32; 2]> = (0..512u32).map(|k| [(unit(k, 7) * size as f64) as u32, (unit(k, 8) * size as f64) as u32]).collect();
    let weather_in: Vec<f32> = drawn.iter().flat_map(|t| [t[0] as f32, t[1] as f32]).collect();

    let f4 = |v: DVec3, w: f64| [v.x as f32, v.y as f32, v.z as f32, w as f32];
    let frame_words: Vec<u32> = [f4(origin - camera, 0.0), f4(east, 0.0), f4(north, 0.0), f4(up, 0.0), [0.0, 0.0, camera.length() as f32, 600.0]]
        .concat()
        .iter()
        .map(|f| f.to_bits())
        .collect();
    let uniform = render::clouds::uniform(Some(&setup), 1.0, 0, None);
    let cloud_words: Vec<u32> = bytemuck::cast_slice::<_, u32>(bytemuck::bytes_of(&uniform)).to_vec();

    // Places all over the map and through every layer, from the hash of
    // their number.
    let places: Vec<(DVec3, f64)> = (0..PLACES as u32)
        .map(|k| {
            let height = match k % 4 {
                0 => 600.0 * unit(k, 0),
                1 => 1100.0 + 2500.0 * unit(k, 0),
                2 => 7500.0 + 2000.0 * unit(k, 0),
                _ => 6000.0 * unit(k, 0),
            };
            let offset = east * (unit(k, 1) - 0.3) * 50_000.0 + north * (unit(k, 2) - 0.5) * 50_000.0 + up * (height - 600.0);
            (offset, height)
        })
        .collect();
    let input: Vec<f32> = places.iter().flat_map(|(p, h)| f4(*p, *h)).collect();

    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(320, 240)?;
    chrome.open(&format!("http://localhost:{}/render/wgsl/clouds.wgsl", server.port))?;
    chrome.wait_for("document.readyState === 'complete' && !!navigator.gpu", std::time::Duration::from_secs(300))?;
    let served = chrome.evaluate("fetch(location.href).then(r => r.text())")?;
    let shader = include_str!(concat!(env!("SHADERS"), "/clouds.wgsl"));
    assert_eq!(served.as_str(), Some(shader));
    let reads = [
        ("return textureSampleLevel(cloud_low, cloud_sampler, c / CLOUD_LOW, lod);", "return cloud_low_computed(c);"),
        ("return textureSampleLevel(cloud_weather_map, cloud_sampler, uv, 0.0);", "return cloud_weather_computed(uv);"),
    ];
    let mut replaced = shader.to_string();
    for (read, computed) in reads {
        assert!(shader.contains(read), "clouds.wgsl reads its textures as this test expects: {read}");
        replaced = replaced.replace(read, computed);
    }
    let code = [
        include_str!(concat!(env!("SHADERS"), "/noise.wgsl")),
        PRELUDE,
        &replaced,
        include_str!(concat!(env!("SHADERS"), "/cloud_weather.wgsl")),
        TABLE,
    ]
    .join("\n");
    let low_bytes: Vec<u8> = tables.low.iter().flatten().copied().collect();
    let weather_bytes: Vec<u8> = bytemuck::cast_slice(&weather).to_vec();
    let script = RUN
        .replace("__FRAME__", &serde_json::to_string(&frame_words).unwrap())
        .replace("__CLOUDS__", &serde_json::to_string(&cloud_words).unwrap())
        .replace("__MAP__", &serde_json::to_string(&halves).unwrap())
        .replace("__INPUT__", &serde_json::to_string(&input).unwrap())
        .replace("__WEATHER_IN__", &serde_json::to_string(&weather_in).unwrap())
        .replace("__LOW__", &serde_json::to_string(&base64(&low_bytes)).unwrap())
        .replace("__WEATHER__", &serde_json::to_string(&base64(&weather_bytes)).unwrap())
        .replace("__CODE__", &serde_json::to_string(&code).unwrap());
    let output = chrome.evaluate(&script)?;
    let output = output.as_array().expect("two arrays");
    let numbers = |v: &serde_json::Value| -> Vec<f64> { v.as_array().expect("an array").iter().map(|v| v.as_f64().expect("a number")).collect() };
    let (sigmas, covers) = (numbers(&output[0]), numbers(&output[1]));
    assert_eq!(sigmas.len(), 2 * PLACES);

    // The weather map as the GPU draws it: the crate's texels, to the
    // 16-bit float's half step the crate rounds them to.
    for (k, t) in drawn.iter().enumerate() {
        for (slot, l) in setup.layers.iter().flatten().enumerate() {
            let want = weather_texel(&setup, l, t[0], t[1]);
            let got = covers[4 * k + slot];
            assert!((got - want).abs() <= 1e-3, "weather texel {t:?}, layer {slot}: drawn {got}, the crate {want}");
        }
    }

    let (mut worst, mut cloudy, mut marine, mut cirrus, mut rainy) = (0.0f64, 0, 0, 0, 0);
    for ((offset, height), drawn) in places.iter().zip(sigmas.chunks(2)) {
        let want = clouds::rain::extinction(clouds::rain::rate(&setup, *offset, *height));
        rainy += (want > 1e-5) as usize;
        // The rain begins steeply where the cloud is deep enough: to a
        // twentieth of that of 1 mm/h.
        assert!((drawn[1] - want).abs() <= 1.3e-5, "at {offset}, {height} m: rain drawn {}, the crate {want}", drawn[1]);
        let drawn = drawn[0];
        let want = extinction(&setup, Some(&map), *offset, *height);
        worst = worst.max((drawn - want).abs());
        cloudy += (want > 0.0) as usize;
        marine += (want > 0.0 && *height < 500.0) as usize;
        // Ice is optically thin enough that the water-cloud tolerance
        // would permit most of a cirrus strand to disappear.
        let limit = if *height >= 7500.0 {
            cirrus += (want > 0.0) as usize;
            3e-6
        } else {
            tolerance(want)
        };
        assert!((drawn - want).abs() <= limit, "at {offset}, {height} m: drawn {drawn}, the crate {want}");
    }
    // The places found cloud, in the layers and the marine deck both.
    assert!(cloudy > PLACES / 8 && marine > 20, "{cloudy} places in cloud, {marine} in the marine layer");
    assert!((100..900).contains(&cirrus), "{cirrus} of 1024 places in cirrus");
    assert!(rainy > PLACES / 40, "{rainy} places in rain");
    println!("cloud_extinction_shape: within {worst:.2e} per m of the crate on {}", chrome.gpu()?.device);
    Ok(())
}
