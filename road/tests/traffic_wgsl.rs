//! `render/shaders/traffic.wgsl` against `road::traffic`, on the GPU: a
//! compute pass in the pinned headless Chrome finds the vehicle of a few
//! thousand super-slots and the place of as many points, and each is
//! held to Rust's. Whether a slot holds a vehicle, its kind, its paint,
//! a lane's class and a place: bit for bit. Its middle and its weight,
//! which are f32 sums and quotients: to `TOLERANCE`.

use std::io;
use std::path::Path;

use browser::Chrome;
use road::traffic;

const TOLERANCE: f32 = 1e-4;

/// Words in and out for each case: see `MAIN`.
const IN: usize = 8;
const OUT: usize = 8;
const CASES: usize = 8192;

const MAIN: &str = "
@group(0) @binding(0) var<storage, read> cases: array<u32>;
@group(0) @binding(1) var<storage, read_write> found: array<u32>;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x * 8u;
    let o = id.x * 8u;
    if i >= arrayLength(&cases) {
        return;
    }
    let octave = cases[i + 1u] >> 8u;
    let p = clamp(bitcast<f32>(cases[i + 3u]), 0.0, 1.0);
    let v = traffic_vehicle(traffic_row(cases[i], cases[i + 1u]), octave, cases[i + 2u], p, traffic_chance(p, octave), cases[i + 4u] == 1u);
    found[o] = select(0u, 1u, v.occupied);
    found[o + 1u] = v.kind;
    found[o + 2u] = v.paint;
    found[o + 3u] = bitcast<u32>(v.middle);
    found[o + 4u] = bitcast<u32>(v.weight);
    found[o + 5u] = traffic_place(cases[i + 5u], cases[i + 6u], bitcast<i32>(cases[i + 7u]));
    found[o + 6u] = traffic_lane_class(cases[i + 1u] & 31u, cases[i + 2u] & 7u);
    found[o + 7u] = traffic_lane_word(cases[i + 2u] & 15u, bitcast<i32>(cases[i + 7u]), cases[i + 1u] >> 8u);
}
";

/// Runs `CODE` over the words `INPUT` on the page's WebGPU device and
/// gives the words it wrote: as `//noise:wgsl_test` does.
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

/// A case's words: a route, a lane's word, a super-slot, a chance, outer
/// or not; a place, an odometer and a travel. From the hash of the
/// case's number: no generator.
fn case(n: u32) -> [u32; IN] {
    let word = |m: u32| noise::xxh32(0x7a5c, &[n, m]);
    let octave = word(1) % (traffic::MOST_OCTAVE + 1);
    let travel: i32 = if word(2) & 1 == 0 { 1 } else { -1 };
    let lane_word = traffic::lane_word(word(3) % 6, travel, octave);
    // Chances from none to 0.9, and some at the ends.
    let p = match n % 32 {
        0 => 0.0,
        1 => 0.9,
        _ => 0.9 * (word(4) >> 8) as f32 / 16_777_216.0,
    };
    // Super-slots anywhere, a quarter of them small.
    let k = if n % 4 == 0 { word(5) % 16 } else { word(5) };
    [word(0), lane_word, k, p.to_bits(), word(6) & 1, word(7), word(8), travel as u32]
}

#[test]
fn the_shader_is_the_crate() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(320, 240)?;
    chrome.open(&format!("http://localhost:{}/render/wgsl/traffic.wgsl", server.port))?;
    chrome.wait_for("document.readyState === 'complete' && !!navigator.gpu", std::time::Duration::from_secs(300))?;
    let noise = include_str!(concat!(env!("SHADERS"), "/noise.wgsl"));
    let traffic_wgsl = include_str!(concat!(env!("SHADERS"), "/traffic.wgsl"));
    // The shader as the page would be served it.
    let served = chrome.evaluate("fetch(location.href).then(r => r.text())")?;
    assert_eq!(served.as_str(), Some(traffic_wgsl));

    let cases: Vec<[u32; IN]> = (0..CASES as u32).map(case).collect();
    let script = RUN
        .replace("IN_WORDS", &IN.to_string())
        .replace("OUT_WORDS", &OUT.to_string())
        .replace("INPUT", &serde_json::to_string(&cases.concat()).unwrap())
        .replace("CODE", &serde_json::to_string(&format!("{noise}{traffic_wgsl}{MAIN}")).unwrap());
    let output = chrome.evaluate(&script)?;
    let output: Vec<u32> = output.as_array().expect("an array of words").iter().map(|w| w.as_u64().expect("a word") as u32).collect();
    assert_eq!(output.len(), CASES * OUT);

    let mut occupied = 0;
    let mut worst = 0.0f32;
    for (words, out) in cases.iter().zip(output.chunks(OUT)) {
        let p = f32::from_bits(words[3]);
        let travel = words[7] as i32;
        let expected = traffic::vehicle(words[0], words[1], words[2], p, words[4] == 1);
        assert_eq!(out[0] == 1, expected.is_some(), "whether {words:x?} holds a vehicle");
        if let Some(v) = expected {
            occupied += 1;
            assert_eq!([out[1], out[2]], [v.kind as u32, v.paint], "the kind and paint of {words:x?}");
            let (middle, weight) = (f32::from_bits(out[3]), f32::from_bits(out[4]));
            worst = worst.max((middle - v.middle).abs()).max((weight - v.weight).abs() / v.weight.max(1.0));
            assert!((middle - v.middle).abs() <= TOLERANCE * 512.0, "the middle of {words:x?}: {middle}, Rust {}", v.middle);
            assert!((weight - v.weight).abs() <= TOLERANCE * v.weight.max(1.0), "the weight of {words:x?}: {weight}, Rust {}", v.weight);
        }
        assert_eq!(out[5], traffic::place(words[5], words[6], travel), "the place of {words:x?}");
        assert_eq!(out[6], traffic::lane_class(words[1] & 31, words[2] & 7), "the lane class of {words:x?}");
        assert_eq!(out[7], traffic::lane_word(words[2] & 15, travel, words[1] >> 8), "the lane word of {words:x?}");
    }
    // Enough of both kinds of answer to mean something.
    assert!(occupied > CASES / 10 && occupied < CASES * 9 / 10, "{occupied} of {CASES} held a vehicle");
    println!("{occupied} of {CASES} held a vehicle; middles and weights within {worst:.2e} on {}", chrome.gpu()?.device);
    Ok(())
}
