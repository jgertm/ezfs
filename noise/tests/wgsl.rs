//! `render/shaders/noise.wgsl` against the crate, on the GPU: a compute
//! pass in the pinned headless Chrome runs every function of the shader
//! over a few thousand places, and each result is held to the crate's.
//! Whole numbers, the hashes and the cells, bit for bit; interpolated
//! values to `TOLERANCE`, since the shader's are f32 and rounded as its
//! GPU rounds.

use std::io;
use std::path::Path;

use browser::Chrome;
use noise::{Key, Point, fractal, gradient, value, xxh32};

/// How far a shader's field may be from the crate's f64, of fields with
/// a range of 1 or 2.
const TOLERANCE: f64 = 1e-5;

/// 32-bit words in and out for each place: see `MAIN`.
const IN: usize = 16;
const OUT: usize = 28;
const PLACES: usize = 4096;

/// The compute pass, added to noise.wgsl.
const MAIN: &str = "
@group(0) @binding(0) var<storage, read> noise_in: array<u32>;
@group(0) @binding(1) var<storage, read_write> noise_out: array<u32>;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x * 16u;
    let o = id.x * 28u;
    if i >= arrayLength(&noise_in) {
        return;
    }
    let key = noise_in[i];
    let octaves = noise_in[i + 1u];
    let gain = bitcast<f32>(noise_in[i + 2u]);
    let cell = bitcast<vec4i>(vec4u(noise_in[i + 4u], noise_in[i + 5u], noise_in[i + 6u], noise_in[i + 7u]));
    let frac = bitcast<vec4f>(vec4u(noise_in[i + 8u], noise_in[i + 9u], noise_in[i + 10u], noise_in[i + 11u]));
    let offset = bitcast<vec3f>(vec3u(noise_in[i + 12u], noise_in[i + 13u], noise_in[i + 14u]));
    let words = bitcast<vec4u>(cell);
    noise_out[o] = noise_hash1(key, words.x);
    noise_out[o + 1u] = noise_hash2(key, words.xy);
    noise_out[o + 2u] = noise_hash3(key, words.xyz);
    noise_out[o + 3u] = noise_hash4(key, words);
    noise_out[o + 4u] = bitcast<u32>(noise_value2(key, cell.xy, frac.xy));
    noise_out[o + 5u] = bitcast<u32>(noise_value3(key, cell.xyz, frac.xyz));
    noise_out[o + 6u] = bitcast<u32>(noise_value4(key, cell, frac));
    noise_out[o + 7u] = bitcast<u32>(noise_gradient2(key, cell.xy, frac.xy));
    noise_out[o + 8u] = bitcast<u32>(noise_gradient3(key, cell.xyz, frac.xyz));
    noise_out[o + 9u] = bitcast<u32>(noise_gradient4(key, cell, frac));
    noise_out[o + 10u] = bitcast<u32>(noise_fractal_value2(key, cell.xy, frac.xy, octaves, gain));
    noise_out[o + 11u] = bitcast<u32>(noise_fractal_value3(key, cell.xyz, frac.xyz, octaves, gain));
    noise_out[o + 12u] = bitcast<u32>(noise_fractal_value4(key, cell, frac, octaves, gain));
    noise_out[o + 13u] = bitcast<u32>(noise_fractal_gradient2(key, cell.xy, frac.xy, octaves, gain));
    noise_out[o + 14u] = bitcast<u32>(noise_fractal_gradient3(key, cell.xyz, frac.xyz, octaves, gain));
    noise_out[o + 15u] = bitcast<u32>(noise_fractal_gradient4(key, cell, frac, octaves, gain));
    let at3 = noise_at3(cell.xyz, frac.xyz, offset);
    noise_out[o + 16u] = bitcast<u32>(at3.cell.x);
    noise_out[o + 17u] = bitcast<u32>(at3.cell.y);
    noise_out[o + 18u] = bitcast<u32>(at3.cell.z);
    noise_out[o + 19u] = bitcast<u32>(at3.frac.x);
    noise_out[o + 20u] = bitcast<u32>(at3.frac.y);
    noise_out[o + 21u] = bitcast<u32>(at3.frac.z);
    let at1 = noise_at1(cell.w, frac.w, offset.x);
    noise_out[o + 22u] = bitcast<u32>(at1.cell);
    noise_out[o + 23u] = bitcast<u32>(at1.frac);
    let at2 = noise_at2(cell.zw, frac.zw, offset.yz);
    noise_out[o + 24u] = bitcast<u32>(at2.cell.x);
    noise_out[o + 25u] = bitcast<u32>(at2.cell.y);
    noise_out[o + 26u] = bitcast<u32>(at2.frac.x);
    noise_out[o + 27u] = bitcast<u32>(at2.frac.y);
}
";

/// Runs the shader `CODE` over the words `INPUT` on the page's WebGPU
/// device and gives the words it wrote.
const RUN: &str = "
(async () => {
    const adapter = await navigator.gpu.requestAdapter();
    const device = await adapter.requestDevice();
    device.pushErrorScope('validation');
    const module = device.createShaderModule({code: CODE});
    const messages = (await module.getCompilationInfo()).messages.filter(m => m.type === 'error');
    if (messages.length) throw new Error(messages.map(m => `${m.lineNum}: ${m.message}`).join('; '));
    const pipeline = await device.createComputePipelineAsync({layout: 'auto', compute: {module, entryPoint: 'main'}});
    const input = new Uint32Array(INPUT);
    const size = input.length / IN_WORDS * OUT_WORDS * 4;
    const inBuffer = device.createBuffer({size: input.byteLength, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST});
    device.queue.writeBuffer(inBuffer, 0, input);
    const outBuffer = device.createBuffer({size, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC});
    const read = device.createBuffer({size, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST});
    const group = device.createBindGroup({layout: pipeline.getBindGroupLayout(0), entries: [
        {binding: 0, resource: {buffer: inBuffer}},
        {binding: 1, resource: {buffer: outBuffer}},
    ]});
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginComputePass();
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, group);
    pass.dispatchWorkgroups(Math.ceil(input.length / IN_WORDS / 64));
    pass.end();
    encoder.copyBufferToBuffer(outBuffer, 0, read, 0, size);
    device.queue.submit([encoder.finish()]);
    await read.mapAsync(GPUMapMode.READ);
    const error = await device.popErrorScope();
    if (error) throw new Error(error.message);
    return Array.from(new Uint32Array(read.getMappedRange()));
})()
";

/// A place's 16 words in: a key, a number of octaves and a gain, a cell
/// and a fraction on four axes, and an offset on three. All from the
/// hash of the place's number: no generator here either.
fn input(place: u32) -> [u32; IN] {
    let word = |n: u32| xxh32(0x7e57, &[place, n]);
    let unit = |n: u32| (word(n) >> 8) as f32 / 16_777_216.0;
    // Cells anywhere in 32 bits; a quarter of them small, around zero,
    // and some at the very ends.
    let cell = |n: u32| match (place % 4, place % 64) {
        (_, 1) => i32::MAX as u32,
        (_, 2) => i32::MIN as u32,
        (0, _) => (word(n) % 7).wrapping_sub(3),
        _ => word(n),
    };
    // Fractions anywhere from 0 to 1, and at both ends.
    let frac = |n: u32| match place % 16 {
        3 => 0.0,
        5 => 1.0 - f32::EPSILON / 2.0,
        _ => unit(n),
    };
    // Offsets of up to 500 cells either way.
    let offset = |n: u32| ((unit(n) - 0.5) * 1000.0).to_bits();
    [
        word(0),
        1 + word(1) % 6,
        (0.3 + 0.5 * unit(2)).to_bits(),
        0,
        cell(4),
        cell(5),
        cell(6),
        cell(7),
        frac(8).to_bits(),
        frac(9).to_bits(),
        frac(10).to_bits(),
        frac(11).to_bits(),
        offset(12),
        offset(13),
        offset(14),
        0,
    ]
}

/// What the crate makes of a place's words: the whole numbers the
/// shader must give exactly, and the fields it must give closely.
fn expected(words: &[u32; IN]) -> ([u32; 4], [f64; 12], [u32; 12]) {
    let key = Key(words[0]);
    let (octaves, gain) = (words[1], f32::from_bits(words[2]) as f64);
    let cell: [u32; 4] = std::array::from_fn(|axis| words[4 + axis]);
    let frac: [f32; 4] = std::array::from_fn(|axis| f32::from_bits(words[8 + axis]));
    fn point<const N: usize>(cell: &[u32; 4], frac: &[f32; 4]) -> Point<N> {
        Point { cell: std::array::from_fn(|axis| cell[axis] as i32), frac: std::array::from_fn(|axis| frac[axis] as f64) }
    }
    let (p2, p3, p4) = (point::<2>(&cell, &frac), point::<3>(&cell, &frac), point::<4>(&cell, &frac));
    let hashes = [xxh32(key.0, &cell[..1]), xxh32(key.0, &cell[..2]), xxh32(key.0, &cell[..3]), xxh32(key.0, &cell)];
    let fields = [
        value(key, p2),
        value(key, p3),
        value(key, p4),
        gradient(key, p2),
        gradient(key, p3),
        gradient(key, p4),
        fractal(value, key, p2, octaves, gain),
        fractal(value, key, p3, octaves, gain),
        fractal(value, key, p4, octaves, gain),
        fractal(gradient, key, p2, octaves, gain),
        fractal(gradient, key, p3, octaves, gain),
        fractal(gradient, key, p4, octaves, gain),
    ];
    // A place from an origin's, in the shader's f32: addition and floor
    // are exact or correctly rounded in WGSL, so this is bit for bit.
    let at = |axis: usize, offset: usize| {
        let along = frac[axis] + f32::from_bits(words[12 + offset]);
        (cell[axis].wrapping_add(along.floor() as i32 as u32), along - along.floor())
    };
    // noise_at3's cell and fraction, noise_at1's, noise_at2's: as `MAIN`
    // writes them.
    let (x, y, z, t, u, v) = (at(0, 0), at(1, 1), at(2, 2), at(3, 0), at(2, 1), at(3, 2));
    let places = [x.0, y.0, z.0, x.1.to_bits(), y.1.to_bits(), z.1.to_bits(), t.0, t.1.to_bits(), u.0, v.0, u.1.to_bits(), v.1.to_bits()];
    (hashes, fields, places)
}

#[test]
fn the_shader_is_the_crate() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(320, 240, browser::Renderer::of_test()?)?;
    // Any page of the server will do: WebGPU wants a secure context,
    // which localhost is. The shader file itself is one.
    chrome.open(&format!("http://localhost:{}/render/wgsl/noise.wgsl", server.port))?;
    chrome.wait_for("document.readyState === 'complete' && !!navigator.gpu", std::time::Duration::from_secs(300))?;
    // The shader as the page would be served it.
    let served = chrome.evaluate("fetch(location.href).then(r => r.text())")?;
    assert_eq!(served.as_str(), Some(include_str!(concat!(env!("SHADERS"), "/noise.wgsl"))));

    let inputs: Vec<[u32; IN]> = (0..PLACES as u32).map(input).collect();
    let script = RUN
        .replace("IN_WORDS", &IN.to_string())
        .replace("OUT_WORDS", &OUT.to_string())
        .replace("INPUT", &serde_json::to_string(&inputs.concat()).unwrap())
        .replace("CODE", &serde_json::to_string(&format!("{}{MAIN}", include_str!(concat!(env!("SHADERS"), "/noise.wgsl")))).unwrap());
    let output = chrome.evaluate(&script)?;
    let output: Vec<u32> = output.as_array().expect("an array of words").iter().map(|w| w.as_u64().expect("a word") as u32).collect();
    assert_eq!(output.len(), PLACES * OUT);

    const FIELDS: [&str; 12] = [
        "value2", "value3", "value4", "gradient2", "gradient3", "gradient4", "fractal_value2", "fractal_value3",
        "fractal_value4", "fractal_gradient2", "fractal_gradient3", "fractal_gradient4",
    ];
    let mut worst = [0.0f64; 12];
    for (words, out) in inputs.iter().zip(output.chunks(OUT)) {
        let (hashes, fields, places) = expected(words);
        assert_eq!(out[..4], hashes, "the hashes of {words:x?}");
        for (i, field) in fields.iter().enumerate() {
            let drawn = f32::from_bits(out[4 + i]) as f64;
            worst[i] = worst[i].max((drawn - field).abs());
            assert!((drawn - field).abs() <= TOLERANCE, "noise_{} of {words:x?}: {drawn}, the crate {field}", FIELDS[i]);
        }
        assert_eq!(out[16..], places, "noise_at3, noise_at1 and noise_at2 of {words:x?}");
    }
    // What the GPU was off by, for the record.
    for (name, worst) in FIELDS.iter().zip(worst) {
        println!("noise_{name}: within {worst:.2e} of the crate on {}", chrome.gpu()?.device);
    }
    Ok(())
}
