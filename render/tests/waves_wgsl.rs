//! The waves as render/shaders/waves.wgsl draws them, on the GPU, against
//! render/src/waves.rs: a compute pass in the pinned headless Chrome works
//! out every band of the waves at places all over the earth, each from
//! two floating origins, a few metres and 20 km away, as the renderer
//! would from two cameras. The two must agree with each other and with
//! the crate: the same place at the same time has the same waves,
//! whoever looks.

use std::io;
use std::path::Path;

use browser::Chrome;
use glam::DVec3;
use noise::Point;
use render::waves::{self, At, BANDS};

const IN: usize = 16;
const OUT: usize = 4 * BANDS;

const MAIN: &str = "
const PI = 3.14159265;
@group(0) @binding(0) var<storage, read> wave_in: array<u32>;
@group(0) @binding(1) var<storage, read_write> wave_out: array<f32>;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x * 16u;
    let o = id.x * 44u;
    if i >= arrayLength(&wave_in) {
        return;
    }
    let cell = bitcast<vec3i>(vec3u(wave_in[i], wave_in[i + 1u], wave_in[i + 2u]));
    let frac = bitcast<vec3f>(vec3u(wave_in[i + 3u], wave_in[i + 4u], wave_in[i + 5u]));
    let offset = bitcast<vec3f>(vec3u(wave_in[i + 6u], wave_in[i + 7u], wave_in[i + 8u]));
    let wu = bitcast<vec3f>(vec3u(wave_in[i + 9u], wave_in[i + 10u], wave_in[i + 11u]));
    let wc = bitcast<vec3f>(vec3u(wave_in[i + 12u], wave_in[i + 13u], wave_in[i + 14u]));
    let base = noise_at3(cell, frac, offset);
    for (var b = 0u; b < 11u; b++) {
        let r = wave_band(base, b, wu, wc, waves.rows[2u * b]);
        wave_out[o + 4u * b] = r.x;
        wave_out[o + 4u * b + 1u] = r.y;
        wave_out[o + 4u * b + 2u] = r.z;
        wave_out[o + 4u * b + 3u] = r.w;
    }
}
";

const RUN: &str = "
(async () => {
    const adapter = await navigator.gpu.requestAdapter();
    const device = await adapter.requestDevice();
    device.pushErrorScope('validation');
    const module = device.createShaderModule({code: CODE});
    const messages = (await module.getCompilationInfo()).messages.filter(m => m.type === 'error');
    if (messages.length) throw new Error(messages.map(m => `${m.lineNum}: ${m.message}`).join('; '));
    const pipeline = await device.createComputePipelineAsync({layout: 'auto', compute: {module, entryPoint: 'main'}});
    // The waves' tiles, as the renderer uploads them (Renderer::set_wave_tiles):
    // the site ships them packed (packed/src/lib.rs), unpacked here
    // apart from the app's code. Each block is one layer deep, so the
    // filter's prediction is a(x-1) + a(y-1) - a(x-1, y-1).
    const packed = new Uint8Array(await (await fetch('/assets/waves/tiles.bin.fspk')).arrayBuffer());
    const view = new DataView(packed.buffer);
    const [length, prefix, count] = [view.getUint32(8, true), view.getUint32(16, true), view.getUint32(20, true)];
    const deflated = new Blob([packed.subarray(24 + 16 * count)]).stream().pipeThrough(new DecompressionStream('deflate'));
    const filtered = new Uint8Array(await new Response(deflated).arrayBuffer());
    const file = new Uint8Array(length);
    file.set(filtered.subarray(0, prefix));
    let at = prefix;
    for (let b = 0; b < count; b++) {
        const [w, h, d, c] = [0, 4, 8, 12].map(o => view.getUint32(24 + 16 * b + o, true));
        if (d !== 1) throw new Error('a block of depth ' + d);
        const n = w * h;
        for (let ch = 0; ch < c; ch++) for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
            const a = (dx, dy) => (x < dx || y < dy) ? 0 : file[at + ((y - dy) * w + x - dx) * c + ch];
            file[at + (y * w + x) * c + ch] = (filtered[at + ch * n + y * w + x] + a(1, 0) + a(0, 1) - a(1, 1)) & 255;
        }
        at += n * c;
    }
    file.set(filtered.subarray(at), at);
    const tiles = device.createTexture({size: [TILE_SIDE, TILE_SIDE, TILE_LAYERS], format: 'rgba8snorm', usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST});
    device.queue.writeTexture({texture: tiles}, file.subarray(8), {bytesPerRow: TILE_SIDE * 4, rowsPerImage: TILE_SIDE}, [TILE_SIDE, TILE_SIDE, TILE_LAYERS]);
    const sampler = device.createSampler({addressModeU: 'repeat', addressModeV: 'repeat', magFilter: 'linear', minFilter: 'linear'});
    const input = new Uint32Array(INPUT);
    const uniform = new Uint32Array(UNIFORM_WORDS);
    const size = input.length / IN_WORDS * OUT_WORDS * 4;
    const inBuffer = device.createBuffer({size: input.byteLength, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST});
    device.queue.writeBuffer(inBuffer, 0, input);
    const uniformBuffer = device.createBuffer({size: uniform.byteLength, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST});
    device.queue.writeBuffer(uniformBuffer, 0, uniform);
    const outBuffer = device.createBuffer({size, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC});
    const read = device.createBuffer({size, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST});
    const group = device.createBindGroup({layout: pipeline.getBindGroupLayout(0), entries: [
        {binding: 0, resource: {buffer: inBuffer}},
        {binding: 1, resource: {buffer: outBuffer}},
        {binding: 17, resource: {buffer: uniformBuffer}},
    ]});
    const tileGroup = device.createBindGroup({layout: pipeline.getBindGroupLayout(1), entries: [
        {binding: 3, resource: tiles.createView({dimension: '2d-array'})},
        {binding: 4, resource: sampler},
    ]});
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginComputePass();
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, group);
    pass.setBindGroup(1, tileGroup);
    pass.dispatchWorkgroups(Math.ceil(input.length / IN_WORDS / 64));
    pass.end();
    encoder.copyBufferToBuffer(outBuffer, 0, read, 0, size);
    device.queue.submit([encoder.finish()]);
    await read.mapAsync(GPUMapMode.READ);
    const error = await device.popErrorScope();
    if (error) throw new Error(error.message);
    return Array.from(new Float32Array(read.getMappedRange()));
})()
";

/// A place on the water: the ellipsoid there, 32 m below.
fn place(lat: f64, lon: f64, east: f64, north: f64) -> DVec3 {
    let p = geodesy::to_ecef(geodesy::Geodetic { lat: lat.to_radians(), lon: lon.to_radians(), height: -32.0 });
    let (_, n, e) = axes(p);
    p + e * east + n * north
}

fn axes(p: DVec3) -> (DVec3, DVec3, DVec3) {
    let up = p.normalize();
    let north = (DVec3::Z - up * up.z).normalize();
    (up, north, north.cross(up))
}

#[test]
fn the_shader_draws_the_crates_waves_from_any_origin() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(320, 240, browser::Renderer::of_test()?)?;
    chrome.open(&format!("http://localhost:{}/render/wgsl/waves.wgsl", server.port))?;
    chrome.wait_for("document.readyState === 'complete' && !!navigator.gpu", std::time::Duration::from_secs(300))?;

    let utc = 1_782_010_800.75;
    let mut uniform = waves::uniform(10.0);
    waves::at_time(&mut uniform, utc);
    let bands = waves::bands(&waves::Spectrum::new(10.0, waves::row_omega(0)));
    let motions = waves::motions(utc);
    let tiles = waves::tiles::Tiles::decode(&std::fs::read(std::env::var("WAVE_TILES").expect("WAVE_TILES is set by the build"))?).map_err(io::Error::other)?;
    // The wind blows towards 30 degrees east of north.
    let wind = [0.5, 0.866_025_403_784_438_6];

    let mut inputs: Vec<u32> = Vec::new();
    let mut expected: Vec<[f64; OUT]> = Vec::new();
    // How far each point is from its origin, m.
    let mut distances: Vec<f64> = Vec::new();
    let sites = [(37.6, -122.2), (37.45, -122.6), (-33.9, 151.25), (0.0, 179.999), (0.0, -179.999), (89.5, 10.0), (-62.0, -60.0)];
    for (s, &(lat, lon)) in sites.iter().enumerate() {
        for k in 0..20 {
            let p = place(lat, lon, 37.3 * k as f64 + 0.11 * s as f64, 13.7 * k as f64);
            let (up, north, east) = axes(p);
            let downwind = east * wind[0] + north * wind[1];
            let across = up.cross(downwind);
            for origin in [p + DVec3::new(2.0, -3.0, 1.5), place(lat + 0.13, lon - 0.11, 0.0, 0.0)] {
                let base = Point::new(noise::volume(origin, waves::ORIGIN_CELL));
                let offset = ((p - origin) / waves::ORIGIN_CELL).as_vec3();
                distances.push((p - origin).length());
                inputs.extend(base.cell.map(|c| c as u32));
                inputs.extend(base.frac.map(|f| (f as f32).to_bits()));
                inputs.extend(offset.to_array().map(f32::to_bits));
                inputs.extend(downwind.as_vec3().to_array().map(f32::to_bits));
                inputs.extend(across.as_vec3().to_array().map(f32::to_bits));
                inputs.push(0);
                // The crate, from the place itself, band by band.
                let at = At { place: base.offset(((p - origin) / waves::ORIGIN_CELL).to_array()), east, north, wind };
                let mut out = [0.0; OUT];
                for b in 0..BANDS {
                    let mut weights = [0.0; BANDS];
                    weights[b] = 1.0;
                    let w = waves::surface(&at, &bands, &weights, &motions, &tiles);
                    let slope = east * w.slope[0] + north * w.slope[1];
                    out[4 * b..4 * b + 4].copy_from_slice(&[slope.x, slope.y, slope.z, w.elevation]);
                }
                expected.push(out);
            }
        }
    }
    // Prepared as the page prepares it, its variants for timing left out.
    let waves_wgsl = render::shader::preprocess(include_str!(concat!(env!("SHADERS"), "/waves.wgsl")), &[]).expect("waves.wgsl preprocesses");
    let code = format!("{}{}{MAIN}", include_str!(concat!(env!("SHADERS"), "/noise.wgsl")), waves_wgsl);
    let uniform_words: &[u32] = bytemuck::cast_slice(std::slice::from_ref(&uniform));
    let script = RUN
        .replace("TILE_SIDE", &waves::tiles::SIDE.to_string())
        .replace("TILE_LAYERS", &(BANDS * waves::tiles::LAYERS).to_string())
        .replace("IN_WORDS", &IN.to_string())
        .replace("OUT_WORDS", &OUT.to_string())
        .replace("UNIFORM_WORDS", &serde_json::to_string(uniform_words).unwrap())
        .replace("INPUT", &serde_json::to_string(&inputs).unwrap())
        .replace("CODE", &serde_json::to_string(&code).unwrap());
    let output = chrome.evaluate(&script)?;
    let output: Vec<f64> = output.as_array().expect("an array").iter().map(|x| x.as_f64().expect("a number")).collect();
    assert_eq!(output.len(), expected.len() * OUT);

    // Each band's size: its root slope variance, and that over its
    // lowest wavenumber.
    let scale = |b: usize, i: usize| if i < 3 { bands[b].slope } else { bands[b].slope / waves::band_lowest(b) };
    // What f32 allows: the origin's place is a fraction of a 4096 m cell
    // and a point's offset from it a few cells, each held to its last
    // bits, a quarter of a millimetre and more with the distance; the
    // band's shortest waves turn that into a phase. From 20 km, a few
    // millimetres: a tenth of a radian on the 25 cm waves, which no pixel
    // 20 km away is small enough to draw.
    // And the GPU's filtering, which may weigh the texels to 1/256.
    let allowed = |n: usize, b: usize| 1e-2 + 2.0 * waves::band_lowest(b) * (distances[n] + waves::ORIGIN_CELL) * 2.4e-7;
    let mut worst: f64 = 0.0;
    for (n, (want, got)) in expected.iter().zip(output.chunks(OUT)).enumerate() {
        for i in 0..OUT {
            let off = (got[i] - want[i]).abs() / scale(i / 4, i % 4);
            worst = worst.max(off / allowed(n, i / 4));
            assert!(off < allowed(n, i / 4), "point {} from origin {}: band {}, {} {} against the crate's {}", n / 2, n % 2, i / 4, i % 4, got[i], want[i]);
        }
        if n % 2 == 1 {
            let other = &output[(n - 1) * OUT..n * OUT];
            for i in 0..OUT {
                let between = allowed(n, i / 4) + allowed(n - 1, i / 4);
                assert!((got[i] - other[i]).abs() / scale(i / 4, i % 4) < between, "point {}: band {} differs between origins", n / 2, i / 4);
            }
        }
    }
    println!("the waves within {:.0}% of what f32 and filtering allow of the crate's, on {}", worst * 100.0, chrome.gpu()?.device);
    Ok(())
}
