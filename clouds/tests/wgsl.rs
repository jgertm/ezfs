//! render/shaders/clouds.wgsl against the crate, on the GPU: a compute
//! pass in the pinned headless Chrome works out `cloud_extinction` at a
//! few thousand places for layers of cumulus, stratocumulus and cirrus
//! and a marine layer, from the uniform the renderer packs
//! (`render::clouds::uniform`) and a marine map; each is held to
//! `clouds::field::extinction`. What the instruments report is then what
//! is drawn.
//!
//! The renderer reads the shapes from a table made once by
//! render/shaders/cloud_noise.wgsl and filtered by the GPU. Here the
//! shader's read of the table is replaced by the same filter worked out
//! from cloud_noise.wgsl's own texels, so that the table's make, the
//! field and the shader are all tested; what is left out is the GPU's
//! filtering, a few parts in ten thousand. The spline that smooths the
//! shapes between texels (`field::smooth`, `cloud_smooth`) is tested
//! with the rest, its eight reads through the same replaced read.

use std::io;
use std::path::Path;

use browser::Chrome;
use clouds::field::{Setup, extinction};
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

/// The table's texels, filtered: what the GPU does with the 3D table.
const TABLE: &str = "
fn half_round(x: f32) -> f32 {
    if x == 0.0 {
        return 0.0;
    }
    let step = exp2(max(floor(log2(abs(x))), -14.0) - 10.0);
    return round(x / step) * step;
}

fn cloud_table_computed(c: vec3f) -> vec2f {
    let b = floor(c);
    let f = c - b;
    var sum = vec2f(0.0);
    for (var corner = 0u; corner < 8u; corner++) {
        let o = vec3f(f32(corner & 1u), f32((corner >> 1u) & 1u), f32((corner >> 2u) & 1u));
        let w = select(1.0 - f, f, o == vec3f(1.0));
        let t = vec3i(b + o);
        let texel = vec3u((t % 128 + 128) % 128);
        // As the table's 16-bit floats hold it, rounded as the crate
        // rounds them (`field::stored`): to nearest, ties to even.
        let v = cloud_noise_texel(texel);
        sum += w.x * w.y * w.z * vec2f(half_round(v.x), half_round(v.y));
    }
    return sum;
}

@group(1) @binding(0) var<storage, read> cloud_in: array<vec4f>;
@group(1) @binding(1) var<storage, read_write> cloud_out: array<f32>;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= arrayLength(&cloud_in) {
        return;
    }
    let q = cloud_in[id.x];
    cloud_out[id.x] = cloud_extinction(q.xyz, q.w, 1.0);
}
";

const RUN: &str = "
(async () => {
    const adapter = await navigator.gpu.requestAdapter();
    const device = await adapter.requestDevice();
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
    const map = device.createTexture({size: [256, 256], format: 'rgba16float', usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST});
    device.queue.writeTexture({texture: map}, new Uint16Array(__MAP__), {bytesPerRow: 256 * 8}, [256, 256]);
    const sampler = device.createSampler({magFilter: 'linear', minFilter: 'linear'});
    const input = new Float32Array(__INPUT__);
    const inBuffer = device.createBuffer({size: input.byteLength, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST});
    device.queue.writeBuffer(inBuffer, 0, input);
    const size = input.length;
    const outBuffer = device.createBuffer({size, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC});
    const read = device.createBuffer({size, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST});
    const frame = device.createBindGroup({layout: pipeline.getBindGroupLayout(0), entries: [
        {binding: 0, resource: {buffer: uniform(__FRAME__)}},
        {binding: 2, resource: sampler},
        {binding: 22, resource: {buffer: uniform(__CLOUDS__)}},
        {binding: 24, resource: map.createView()},
    ]});
    const io = device.createBindGroup({layout: pipeline.getBindGroupLayout(1), entries: [
        {binding: 0, resource: {buffer: inBuffer}},
        {binding: 1, resource: {buffer: outBuffer}},
    ]});
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginComputePass();
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, frame);
    pass.setBindGroup(1, io);
    pass.dispatchWorkgroups(Math.ceil(input.length / 4 / 64));
    pass.end();
    encoder.copyBufferToBuffer(outBuffer, 0, read, 0, size);
    device.queue.submit([encoder.finish()]);
    await read.mapAsync(GPUMapMode.READ);
    const error = await device.popErrorScope();
    if (error) throw new Error(error.message);
    return Array.from(new Float32Array(read.getMappedRange()));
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
    let camera = geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.75, -122.45, 600.0));
    let g = geodesy::from_ecef(camera);
    let frame = geodesy::ned_frame(g.lat, g.lon);
    let (north, east, up) = (frame * DVec3::X, frame * DVec3::Y, frame * DVec3::NEG_Z);
    let layer = |kind, oktas, base: f64, top: f64| Some(Layer { kind, oktas, base, top });
    let clouds = Clouds {
        layers: [layer(Kind::Cumulus, 5, 1200.0, 2700.0), layer(Kind::Stratocumulus, 4, 3000.0, 3400.0), layer(Kind::Cirrus, 6, 7600.0, 9400.0), None],
        marine: Some(Marine::SUMMER),
    };
    let setup = Setup::new(&clouds, DVec3::new(-3.0, 7.0, 0.0), 1_784_000_123.5, camera, 0.6);

    // The map, centred 5 km east of the camera, in the GPU's 16-bit
    // floats; the crate reads the same values.
    let n = 256;
    let (ground, water) = terrain(n);
    let points = build(n, 480.0, &ground, &water, &water, Marine::SUMMER.inversion);
    let halves: Vec<u16> = points.iter().flat_map(|p| [to_half(p[0]), to_half(p[1]), to_half(p[2] / 1000.0), to_half(1.0)]).collect();
    let rounded: Vec<[f32; 3]> = halves.chunks(4).map(|h| [from_half(h[0]), from_half(h[1]), from_half(h[2]) * 1000.0]).collect();
    let origin = geodesy::to_ecef(geodesy::Geodetic { height: 0.0, ..g }) + east * 5000.0;
    let map = MarineMap { origin, east, north, size: n, spacing: 480.0, points: rounded };

    let f4 = |v: DVec3, w: f64| [v.x as f32, v.y as f32, v.z as f32, w as f32];
    let frame_words: Vec<u32> = [f4(origin - camera, 0.0), f4(east, 0.0), f4(north, 0.0), f4(up, 0.0), [0.0, 0.0, camera.length() as f32, 600.0]]
        .concat()
        .iter()
        .map(|f| f.to_bits())
        .collect();
    let uniform = render::clouds::uniform(Some(&setup), 1.0);
    let cloud_words: Vec<u32> = bytemuck::cast_slice::<_, u32>(bytemuck::bytes_of(&uniform)).to_vec();

    // Places all over the map and through every layer, from the hash of
    // their number.
    let unit = |k: u32, n: u32| (xxh32(0xc10d, &[k, n]) >> 8) as f64 / 16_777_216.0;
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
    let chrome = &mut Chrome::launch(320, 240, browser::Renderer::of_test()?)?;
    chrome.open(&format!("http://localhost:{}/render/shaders/clouds.wgsl", server.port))?;
    chrome.wait_for("document.readyState === 'complete' && !!navigator.gpu", std::time::Duration::from_secs(300))?;
    let served = chrome.evaluate("fetch(location.href).then(r => r.text())")?;
    let shader = include_str!("../../render/shaders/clouds.wgsl");
    assert_eq!(served.as_str(), Some(shader));
    let read = "return textureSampleLevel(cloud_noise, cloud_sampler, (c + 0.5) / CLOUD_PERIOD, 0.0).rg;";
    assert!(shader.contains(read), "clouds.wgsl reads its table as this test expects");
    let code = [
        include_str!("../../render/shaders/noise.wgsl"),
        include_str!("../../render/shaders/cloud_noise.wgsl"),
        PRELUDE,
        &shader.replace(read, "return cloud_table_computed(c);"),
        TABLE,
    ]
    .join("\n");
    let script = RUN
        .replace("__FRAME__", &serde_json::to_string(&frame_words).unwrap())
        .replace("__CLOUDS__", &serde_json::to_string(&cloud_words).unwrap())
        .replace("__MAP__", &serde_json::to_string(&halves).unwrap())
        .replace("__INPUT__", &serde_json::to_string(&input).unwrap())
        .replace("__CODE__", &serde_json::to_string(&code).unwrap());
    let output = chrome.evaluate(&script)?;
    let output: Vec<f64> = output.as_array().expect("an array").iter().map(|v| v.as_f64().expect("a number")).collect();
    assert_eq!(output.len(), PLACES);

    let (mut worst, mut cloudy, mut marine) = (0.0f64, 0, 0);
    for ((offset, height), drawn) in places.iter().zip(&output) {
        let want = extinction(&setup, Some(&map), *offset, *height);
        worst = worst.max((drawn - want).abs());
        cloudy += (want > 0.0) as usize;
        marine += (want > 0.0 && *height < 500.0) as usize;
        assert!((drawn - want).abs() <= tolerance(want), "at {offset}, {height} m: drawn {drawn}, the crate {want}");
    }
    // The places found cloud, in the layers and the marine deck both.
    assert!(cloudy > PLACES / 8 && marine > 20, "{cloudy} places in cloud, {marine} in the marine layer");
    println!("cloud_extinction: within {worst:.2e} per m of the crate on {}", chrome.gpu()?.device);
    Ok(())
}
