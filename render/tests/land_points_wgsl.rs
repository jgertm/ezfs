//! The land's lights seen as points (`land_octave` in
//! render/shaders/roads.wgsl), on the GPU: a compute pass in the pinned
//! headless Chrome draws them, choosing and blending octaves as
//! `land_points` does, at thousands of places about each of sites all
//! over the earth (the poles, the antimeridian, where the vertical lies
//! along an axis of the noise's lattice and where it lies between three),
//! seen faced, low, and far off and low, each from two floating origins.
//!
//! Their mean over the ground must be the land's exitance (but where the
//! lattice loses some, README, World, "What is still simplified"), their
//! spread about it much the same everywhere, and a place must look the
//! same from either origin.

use std::io;
use std::path::Path;

use browser::Chrome;
use glam::DVec3;
use noise::Point;

/// Words in a site seen one way from one origin.
const IN: usize = 24;

/// Places about each site, over a square this many of the pixel's longer
/// sides across: thousands of cells of the octave it is drawn at, so that
/// the mean is the lattice's, not a few lights'. Where a pixel is 2 m, a
/// cell is 16 pixels across and about one place in a hundred falls on a
/// light: this many places hold the spread's own error well within the
/// limit below.
const PLACES: usize = 65536;
const SPREAD: f64 = 3000.0;

const MAIN: &str = "
// The lamps' colours, of luminance 1 as the page's are, so that the
// lights' luminance does not follow from which lamp each is.
struct RoadStyles { light_colours: array<vec4f, 6> }
var<private> road_styles: RoadStyles = RoadStyles(array(
    vec4f(1.0, 1.0, 1.0, 0.0),
    vec4f(3.0, 0.5067, 0.0, 0.1), vec4f(1.7667, 0.8454, 0.2726, 0.4), vec4f(1.0, 1.0, 1.0, 0.7), vec4f(0.8, 1.0, 1.589, 1.0),
    vec4f(1.0, 1.0, 1.0, 0.0),
));

@group(0) @binding(0) var<storage, read> land_in: array<u32>;
@group(0) @binding(1) var<storage, read_write> land_out: array<f32>;

// What `land_points` works out from a pixel's footprint: the octave
// that `land_wanted` gives, and the next, in proportion.
fn footprint(at: NoiseAt3, up: vec3f, dpdx: vec3f, dpdy: vec3f) -> f32 {
    let x = dpdx - up * dot(dpdx, up);
    let y = dpdy - up * dot(dpdy, up);
    let e1 = normalize(x);
    let e2 = cross(up, e1);
    let foot = mat2x2f(vec2f(dot(x, e1), dot(x, e2)), vec2f(dot(y, e1), dot(y, e2)));
    let det = determinant(foot);
    let to_pixels = mat2x2f(vec2f(foot[1][1], -foot[0][1]), vec2f(-foot[1][0], foot[0][0])) * (1.0 / det);
    let wanted = land_wanted(max(length(x), length(y)));
    let coarse = u32(floor(wanted));
    let f = wanted - floor(wanted);
    var sum = (1.0 - f) * land_octave(at, coarse, up, e1, e2, to_pixels, abs(det), 0.8);
    if f > 0.0 && coarse < LAND_FINEST {
        sum += f * land_octave(at, coarse + 1u, up, e1, e2, to_pixels, abs(det), 0.8);
    }
    return dot(sum, vec3f(0.2126, 0.7152, 0.0722));
}

fn word3(i: u32) -> vec3f {
    return bitcast<vec3f>(vec3u(land_in[i], land_in[i + 1u], land_in[i + 2u]));
}

// The kth place about a site: the plastic number's sequence (Roberts,
// 2018), spread evenly the same every run: k / g and k / g² for the plastic
// number g, in whole 2^-32ths, whose sums wrap as `fract` does and do not
// lose places to an f32's rounding as k grows.
fn spread(k: u32) -> vec2f {
    let turns = vec2u(k) * vec2u(3242174889u, 2447445414u);
    return vec2f(turns >> vec2u(8u)) / 16777216.0 - 0.5;
}

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let job = id.x / PLACESu;
    let i = job * IN_WORDSu;
    if i >= arrayLength(&land_in) {
        return;
    }
    let cell = bitcast<vec3i>(vec3u(land_in[i], land_in[i + 1u], land_in[i + 2u]));
    let uv = spread(id.x % PLACESu);
    let offset = word3(i + 6u) + word3(i + 9u) * uv.x + word3(i + 12u) * uv.y;
    let at = noise_at3(cell, word3(i + 3u), offset);
    land_out[id.x] = footprint(at, word3(i + 15u), word3(i + 18u), word3(i + 21u));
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
    const input = new Uint32Array(INPUT);
    const size = input.length / IN_WORDS * PLACES * 4;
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
    pass.dispatchWorkgroups(Math.ceil(input.length / IN_WORDS * PLACES / 256));
    pass.end();
    encoder.copyBufferToBuffer(outBuffer, 0, read, 0, size);
    device.queue.submit([encoder.finish()]);
    await read.mapAsync(GPUMapMode.READ);
    const error = await device.popErrorScope();
    if (error) throw new Error(error.message);
    // For each job its places' sum and their squares' sum (the whole
    // output is more than a message to the page may carry); and for each
    // pair of origins the most a place differs, relative.
    const out = new Float32Array(read.getMappedRange());
    const jobs = input.length / IN_WORDS;
    const result = [];
    for (let j = 0; j < jobs; j++) {
        let [s, ss, worst] = [0, 0, 0];
        for (let k = 0; k < PLACES; k++) {
            const a = out[j * PLACES + k];
            s += a; ss += a * a;
            if (j % 2 == 0) {
                const far = out[(j + 1) * PLACES + k];
                worst = Math.max(worst, Math.abs(a - far) / (1 + Math.abs(a)));
            }
        }
        result.push(s, ss, worst);
    }
    return result;
})()
";

/// The ellipsoid's up, east and north at a place.
fn axes(lat: f64, lon: f64) -> (DVec3, DVec3, DVec3) {
    let (lat, lon) = (lat.to_radians(), lon.to_radians());
    let up = DVec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin());
    let east = DVec3::new(-lon.sin(), lon.cos(), 0.0);
    (up, east, up.cross(east))
}

#[test]
fn the_lands_points_keep_its_light_everywhere() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(320, 240)?;
    chrome.open(&format!("http://localhost:{}/render/wgsl/waves.wgsl", server.port))?;
    chrome.wait_for("document.readyState === 'complete' && !!navigator.gpu", std::time::Duration::from_secs(300))?;

    // Palo Alto; Sydney; either side of the antimeridian; near either
    // pole, the vertical along an axis; at 45 N on the prime meridian,
    // between two, and at 35.26 N, 45 E, between three; and 45.1 N.
    let sites = [(37.45, -122.15), (-33.9, 151.2), (0.3, 179.99), (0.3, -179.99), (89.99, 30.0), (-89.99, 100.0), (45.0, 0.0), (35.264, 45.0), (45.1, 0.0)];
    // A pixel's footprint, m across and along: seen faced, near and
    // farther; seen low, near and farther; and far off and low.
    let views = [(2.0, 2.0), (8.0, 8.0), (2.0, 12.0), (8.0, 30.0), (20.0, 400.0)];
    let mut inputs: Vec<u32> = Vec::new();
    for &(lat, lon) in &sites {
        let (up, east, north) = axes(lat, lon);
        let centre = geodesy::to_ecef(geodesy::Geodetic { lat: lat.to_radians(), lon: lon.to_radians(), height: 10.0 });
        for &(across, along) in &views {
            // The places about the site from an origin beside it and from
            // one 20 km off.
            for origin in [centre + DVec3::new(2.0, -3.0, 1.5), centre + east * 20_000.0] {
                let base = Point::new(noise::volume(origin, 4096.0));
                let words = |v: DVec3| v.as_vec3().to_array().map(f32::to_bits);
                inputs.extend(base.cell.map(|c| c as u32));
                inputs.extend(base.frac.map(|f| (f as f32).to_bits()));
                inputs.extend(words((centre - origin) / 4096.0));
                let spread = SPREAD * along;
                inputs.extend(words(east * spread / 4096.0));
                inputs.extend(words(north * spread / 4096.0));
                inputs.extend(words(up));
                inputs.extend(words(east * across));
                inputs.extend(words(north * along));
            }
        }
    }
    let roads = include_str!(concat!(env!("SHADERS"), "/roads.wgsl"));
    let start = roads.find("const LAND_CELL").expect("the land's points in roads.wgsl");
    let end = roads.find("fn land_mean(").expect("land_mean in roads.wgsl");
    let code = format!(
        "const PI = 3.14159265;\n{}{}{}",
        include_str!(concat!(env!("SHADERS"), "/noise.wgsl")),
        &roads[start..end],
        MAIN.replace("IN_WORDS", &IN.to_string()).replace("PLACES", &PLACES.to_string())
    );
    let script = RUN
        .replace("IN_WORDS", &IN.to_string())
        .replace("PLACES", &PLACES.to_string())
        .replace("INPUT", &serde_json::to_string(&inputs).unwrap())
        .replace("CODE", &serde_json::to_string(&code).unwrap());
    let output = chrome.evaluate(&script)?;
    let output: Vec<f64> = output.as_array().expect("an array").iter().map(|x| x.as_f64().expect("a number")).collect();
    assert_eq!(output.len(), inputs.len() / IN * 3);

    let n = PLACES as f64;
    let mut worst_origin: f64 = 0.0;
    let mut failures = Vec::new();
    // Each view's spread at every place.
    let mut spreads = vec![Vec::new(); views.len()];
    let mut job = 0;
    for &(lat, lon) in &sites {
        for (v, &(across, along)) in views.iter().enumerate() {
            let r = &output[job * 3..job * 3 + 3];
            worst_origin = worst_origin.max(r[2]);
            job += 2;
            let mean = r[0] / n;
            let sd = (r[1] / n - mean * mean).max(0.0).sqrt();
            println!("{lat:7.3} {lon:8.3}, a pixel {across} by {along} m: mean {mean:.3} spread {sd:.3}");
            // The mean of the places over thousands of cells: the
            // exitance within four of its standard errors; and, where the
            // vertical lies between two of the lattice's axes, a tenth
            // more below it (README, World, "What is still simplified":
            // 0.91 at 45 N, 0 E with a pixel 8 m across).
            // Between all three axes the lattice's planes are closer together,
            // 1/√3 of a cell against 1/√2, and the sum of `land_octave`'s
            // windows over them falls to 0.976 at the least.
            let short = match (lat, lon) {
                (45.0 | 45.1, 0.0) => 0.1,
                (35.264, 45.0) => 0.025,
                _ => 0.0,
            };
            if mean - 1.0 > 4.0 * sd / n.sqrt() || 1.0 - mean > 4.0 * sd / n.sqrt() + short {
                failures.push(format!("{lat}, {lon}, a pixel {across} by {along} m: the lights average {mean}, not 1"));
            }
            spreads[v].push(sd);
        }
    }
    // Allow each site to differ from the mean spread by 20 percent.
    // The local horizontal plane intersects the Earth-fixed noise lattice at different angles.
    for (v, sds) in spreads.iter().enumerate() {
        let m = sds.iter().sum::<f64>() / sds.len() as f64;
        let (low, high) = (sds.iter().cloned().fold(f64::MAX, f64::min), sds.iter().cloned().fold(0.0, f64::max));
        println!("a pixel {} by {} m: spread {m:.3} on average, from {low:.3} to {high:.3}", views[v].0, views[v].1);
        for (s, sd) in sds.iter().enumerate() {
            if (sd / m - 1.0).abs() > 0.2 {
                failures.push(format!("{:?}, a pixel {:?}: spread {sd} against {m} on average", sites[s], views[v]));
            }
        }
    }
    // A light's place is a fraction of a cell held to f32 from either
    // origin, 20 km apart, and the far view's places are up to 600 km
    // from them: a few centimetres, a thousandth of the pixel, which
    // moves what it draws at its blur's edge by up to a fiftieth.
    if worst_origin >= 2e-2 {
        failures.push(format!("a place differs by {worst_origin} between origins"));
    }
    println!("the two origins within {worst_origin:.1e}, on {}", chrome.gpu()?.device);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}
