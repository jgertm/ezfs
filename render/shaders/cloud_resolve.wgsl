// The clouds at the picture's full size, kept from frame to frame: for
// each pixel, what the frames before found there, moved to where the
// camera now sees it, with the ray cloud_march.wgsl marched through it
// this frame if it was its turn (Schneider and Vos, "The
// Real-time Volumetric Cloudscapes of Horizon Zero Dawn", SIGGRAPH
// 2015; Hillaire, "Physically Based Sky, Atmosphere and Cloud Rendering
// in Frostbite", SIGGRAPH 2016 course notes, section 5.8). The tone
// curve's pass lays them over the scene (composite.wgsl) pixel for
// pixel, and the next frame's resolve reads them back
// (`Target::CloudHistory`).
//
// - Reprojection: the pixel's ray to the clouds' distance there, which
//   this frame's nearest rays found, is a place; where the camera of the
//   frame before saw the cloud now there, which the wind has carried
//   since, is where its clouds are read.
// - Accumulation: a pixel's own ray, on its turn every CLOUD_TURNS frames, goes
//   through a place in the pixel of its own each turn (`cloud_jitter`)
//   and joins the mean of its rays: of all of them while the camera is
//   still, of the last seven or so while it moves. That smooths an edge
//   to the share of the pixel it covers, as a filter over the pixel
//   would, and evens out what a march that moves with the camera finds
//   differently from one frame to the next.
// - Resampling: the frame before's texels as a Catmull-Rom filter weighs
//   them, which does not blur what it moves, held within the four
//   nearest so that its overshoots do not grow (Karis, "High Quality
//   Temporal Supersampling", SIGGRAPH 2014 course "Advances in Real-Time
//   Rendering").
// - Rejection: a texel of the frame before is taken only where the
//   scene behind it was at the distance the scene is now at this pixel,
//   or both are behind clouds that hid everything: whatever the camera
//   has come to see past the edge of something nearer, or that has
//   moved in front, is not ghosted from what was there.
// - Clamping: how much cloud is taken is held within a margin of what
//   this frame's nine rays around found, and its light with it, so
//   that clouds that have changed, or moved otherwise than the camera
//   thought, do not leave a trail. Not while the camera is still, when
//   it is each pixel's own rays.
// - Where nothing of the frame before can be taken, this frame's rays
//   around are spread over the pixel, each weighted as a bilinear filter
//   would and by how near the distance its ray stopped at is to the
//   pixel's own: an edge against what is nearer stays sharp.

@group(1) @binding(0) var marched: texture_2d<u32>;
@group(1) @binding(1) var history: texture_2d<u32>;
@group(1) @binding(2) var scene_distance: texture_2d<f32>;

// How quickly a ray's weight falls with the difference between the
// distance it stopped at and the pixel's, per doubling.
const RESOLVE_DEPTH_SHARPNESS = 6.0;
// How far a texel of the frame before may be from the pixel's own
// distance, log2 of m, and still be the same thing behind the clouds.
const RESOLVE_SAME = 0.05;
// How many of the nine rays around must have gone as far as the pixel's
// scene for the farther ones not to be asked (`fs`).
const RESOLVE_MATCHED = 1.0;
// The least share of what is kept a pixel's own ray is, on its turn:
// a pixel's rays are averaged, the n-th weighing 1/n, up to the last
// seven or so (`Kept::rays`).
const RESOLVE_LEAST = 0.15;
// How far what is kept may be outside the extent of this frame's rays
// around while the camera moves, in transmittance. What leaves a trail
// is cloud kept where there is none now, which the transmittance
// catches; the light is not held to the rays around: they are a handful
// CLOUD_BLOCK pixels apart, and held to them a pixel's light would be theirs, the
// same for each of a block's pixels, and every cloud would turn to
// blocks and blink as the camera moves.
const RESOLVE_COVER_MARGIN = 0.3;
// How much of what is kept this frame's rays around take the place of,
// for each pixel it moved beyond the first, and at most (`fs`).
const RESOLVE_FAST = 0.05;
const RESOLVE_FASTEST = 0.3;

// A texel of the march or of the clouds kept: the light they add,
// exposed, and their transmittance; log2 of the clouds' distance, and
// of the scene's; and how many of the pixel's own rays it is the mean
// of, none where it is this frame's rays around spread over it.
struct Kept {
    light: vec4f,
    depth: vec2f,
    rays: f32,
}

// A texel of what is kept.
fn kept(w: vec4u) -> Kept {
    return Kept(vec4f(unpack2x16float(w.x), unpack2x16float(w.y)), unpack2x16float(w.z), unpack2x16float(w.w).x);
}

// A texel of the march: one ray (its last word is the samples taken,
// cloud_march.wgsl).
fn marched_ray(w: vec4u) -> Kept {
    return Kept(vec4f(unpack2x16float(w.x), unpack2x16float(w.y)), unpack2x16float(w.z), 1.0);
}

fn pack(k: Kept) -> vec4u {
    return vec4u(pack2x16float(k.light.rg), pack2x16float(k.light.ba), pack2x16float(k.depth), pack2x16float(vec2f(k.rays, 0.0)));
}

// The Catmull-Rom spline's weights for the four texels around a place
// `t` of the way from the second to the third.
fn catmull_rom(t: f32) -> vec4f {
    let t2 = t * t;
    let t3 = t2 * t;
    return vec4f(-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2);
}

// Where the frame before's camera saw what is `log2 distance` m along
// `dir` from this frame's, or the scene's distance `own` if that is
// nearer, the wind's carrying taken off: xy that frame's pixel, its
// texels' middles at whole numbers; z positive if it was in front.
fn reprojected(dir: vec3f, distance: f32, own: f32, size: vec2f) -> vec3f {
    let along = exp2(own) / max(dot(dir, frame.cam_forward.xyz), 1e-3);
    let place = dir * min(exp2(distance), along) + clouds.moved.xyz;
    let f = clouds.previous_forward.xyz;
    let r = clouds.previous_right.xyz;
    let u = clouds.previous_up.xyz;
    let ahead = dot(place, f);
    if ahead <= 0.0 {
        return vec3f(0.0, 0.0, -1.0);
    }
    let ndc = vec2f(dot(place, r) / (dot(r, r) * ahead), dot(place, u) / (dot(u, u) * ahead));
    return vec3f((ndc.x + 1.0) * 0.5 * size.x - 0.5, (1.0 - ndc.y) * 0.5 * size.y - 0.5, 1.0);
}

// Whether a texel `h` of the frame before is of the same clouds as a
// pixel whose scene is `own` (log2 of m) away: the scene then at the
// same distance as now, both at infinity, or both behind clouds that
// hid everything. A march that stopped at a nearer scene, as at a
// propeller, did not see what is beyond it, however little cloud it
// found before it: that is not taken.
fn same_behind(h: Kept, own: f32) -> bool {
    let both_far = h.depth.y >= FARTHEST_LOG2 - 0.5 && own >= FARTHEST_LOG2 - 0.5;
    // Behind cloud that hid everything, then, before either scene, the
    // scene is not seen at all, and the clouds are the same.
    let hidden = h.light.a <= 0.05 && min(h.depth.y, own) > h.depth.x;
    return abs(h.depth.y - own) <= RESOLVE_SAME || both_far || hidden;
}

// The ray through pixel `p` of a picture `size` pixels across.
fn ray(p: vec2f, size: vec2f) -> vec3f {
    let ndc = vec2f(p.x / size.x * 2.0 - 1.0, 1.0 - p.y / size.y * 2.0);
    return normalize(frame.cam_forward.xyz + ndc.x * frame.cam_right.xyz + ndc.y * frame.cam_up.xyz);
}

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4u {
    let full = vec2i(textureDimensions(scene_distance));
    let quarter = vec2i(textureDimensions(marched));
    let pixel = vec2i(at.xy);
    let own = textureLoad(scene_distance, pixel, 0).r;
    if !cloud_any() {
        return pack(Kept(vec4f(0.0, 0.0, 0.0, 1.0), vec2f(FARTHEST_LOG2, own), 0.0));
    }
    // Settled and nothing changed: as they were, where the scene behind
    // is too. A still page lets go of what it does not use once it is
    // complete, and what is behind a pixel can change then.
    if clouds.count.w == 2u {
        let was = textureLoad(history, pixel, 0);
        if abs(kept(was).depth.y - own) <= RESOLVE_SAME {
            return was;
        }
    }
    let block = pixel / CLOUD_BLOCK;
    let turn = cloud_turn(clouds.count.z);
    // Whether this frame's ray went through it.
    let mine = all(pixel == min(block * CLOUD_BLOCK + turn, full - 1));
    // This frame's rays around: their extent, and their spread over the
    // pixel.
    var low = vec4f(1e9);
    var high = vec4f(-1e9);
    var spread = vec4f(0.0);
    var spread_depth = 0.0;
    var total = 0.0;
    var depth_total = 0.0;
    var matched = 0.0;
    var nearest_cloud = FARTHEST_LOG2;
    for (var k = 0; k < 9; k++) {
        let q = clamp(block + vec2i(k % 3 - 1, k / 3 - 1), vec2i(0), quarter - 1);
        let r = marched_ray(textureLoad(marched, q, 0));
        low = min(low, r.light);
        high = max(high, r.light);
        // Where its ray went through, and how near.
        let d = vec2f(pixel - (q * CLOUD_BLOCK + turn)) / f32(CLOUD_BLOCK);
        let w = max(1.0 - abs(d.x), 0.0) * max(1.0 - abs(d.y), 0.0) * exp2(-RESOLVE_DEPTH_SHARPNESS * abs(r.depth.y - own));
        spread += w * r.light;
        matched += select(0.0, 1.0, abs(r.depth.y - own) <= RESOLVE_SAME);
        // The clouds' distance as much as each ray found cloud: one that
        // found none says nothing of where the clouds are.
        let found = w * (1.0 - r.light.a);
        spread_depth += found * r.depth.x;
        depth_total += found;
        total += w;
        if k == 4 {
            nearest_cloud = r.depth.x;
        }
    }
    // Where none of the nine went as far as this pixel's scene, as
    // where something near, a propeller, has just moved off it: the rays
    // of the blocks two further out that did, weighed by how near.
    if matched < RESOLVE_MATCHED {
        for (var k = 0; k < 25; k++) {
            let o = vec2i(k % 5 - 2, k / 5 - 2);
            if max(abs(o.x), abs(o.y)) < 2 {
                continue;
            }
            let q = clamp(block + o, vec2i(0), quarter - 1);
            let r = marched_ray(textureLoad(marched, q, 0));
            let d = vec2f(pixel - (q * CLOUD_BLOCK + turn)) / f32(CLOUD_BLOCK);
            let w = exp2(-RESOLVE_DEPTH_SHARPNESS * abs(r.depth.y - own)) / (1.0 + dot(d, d));
            spread += w * r.light;
            let found = w * (1.0 - r.light.a);
            spread_depth += found * r.depth.x;
            depth_total += found;
            total += w;
        }
    }
    var fresh = Kept(vec4f(0.0, 0.0, 0.0, 1.0), vec2f(nearest_cloud, own), 0.0);
    if total > 1e-6 {
        fresh = Kept(spread / total, vec2f(select(FARTHEST_LOG2, spread_depth / depth_total, depth_total > 1e-4), own), 0.0);
    }
    if mine {
        fresh = marched_ray(textureLoad(marched, block, 0));
    }
    if clouds.count.w == 0u || tuned(TUNED_NO_CLOUD_HISTORY) {
        return pack(fresh);
    }
    // Where the frame before saw what this pixel sees: at the clouds'
    // distance, or the scene's if that is nearer. The distance is what
    // the frame before had here, which a camera moving a pixel or so a
    // frame hardly changes, and then what it had where that puts it:
    // a pixel's own ray found it, where this frame's rays around found
    // it only near.
    let size = vec2f(full);
    let dir = ray(vec2f(pixel) + 0.5, size);
    var distance = fresh.depth.x;
    if !mine {
        for (var k = 0; k < 2; k++) {
            let at_before = reprojected(dir, distance, own, size);
            if at_before.z <= 0.0 {
                break;
            }
            let q = clamp(vec2i(round(at_before.xy)), vec2i(0), full - 1);
            let h = kept(textureLoad(history, q, 0));
            if same_behind(h, own) {
                distance = h.depth.x;
            }
        }
    }
    let at_before = reprojected(dir, distance, own, size);
    let before = at_before.xy;
    if at_before.z <= 0.0 || any(before < vec2f(-0.5)) || any(before > size - 0.5) {
        return pack(fresh);
    }
    // The sixteen texels around, as a Catmull-Rom filter weighs them,
    // each only if it was of the same thing behind. A bilinear filter
    // would blur what is kept a little more each frame the camera moves,
    // and a pixel's own ray every CLOUD_TURNS-th frame would sharpen it again: a
    // blink. The spline keeps what it moves as sharp as it was.
    let corner = vec2i(floor(before));
    let t = before - floor(before);
    let wx = catmull_rom(t.x);
    let wy = catmull_rom(t.y);
    var light = vec4f(0.0);
    var depth = 0.0;
    var weight = 0.0;
    var near_weight = 0.0;
    var rays = 0.0;
    var near_low = vec4f(1e9);
    var near_high = vec4f(-1e9);
    for (var k = 0; k < 16; k++) {
        let o = vec2i(k % 4 - 1, k / 4 - 1);
        let q = clamp(corner + o, vec2i(0), full - 1);
        let h = kept(textureLoad(history, q, 0));
        let spline = wx[k % 4] * wy[k / 4];
        let same = same_behind(h, own);
        let w = select(0.0, spline, same);
        light += w * h.light;
        depth += w * h.depth.x;
        weight += w;
        // How much of the four nearest, as a bilinear filter weighs them,
        // was of the same thing.
        if same && o.x >= 0 && o.x <= 1 && o.y >= 0 && o.y <= 1 {
            let bilinear = select(1.0 - t.x, t.x, o.x == 1) * select(1.0 - t.y, t.y, o.y == 1);
            near_weight += bilinear;
            rays += bilinear * h.rays;
            near_low = min(near_low, h.light);
            near_high = max(near_high, h.light);
        }
    }
    if near_weight < 0.5 || weight < 0.25 {
        return pack(fresh);
    }
    // Within the four nearest: the spline's lobes overshoot an edge, and
    // moved again every frame the overshoots would grow into ripples.
    light = clamp(light / weight, near_low, near_high);
    // The light was kept at the exposure of the frame before.
    light = vec4f(light.rgb * frame.exposure.x / max(clouds.previous_forward.w, 1e-30), light.a);
    // Held within this frame's rays around, where the camera has moved
    // by more than a twentieth of a pixel: still, the frames before are
    // each pixel's own rays, finer than this frame's around, and are
    // kept as they are.
    if length(before + 0.5 - (vec2f(pixel) + 0.5)) > 1e9 {
        let a = clamp(light.a, low.a - RESOLVE_COVER_MARGIN, high.a + RESOLVE_COVER_MARGIN);
        // The light with it: as much less as there is less cloud.
        let kept_cloud = max(1.0 - light.a, 1e-4);
        light = vec4f(light.rgb * min((1.0 - a) / kept_cloud, 1.0), a);
    }
    var kept_now = Kept(light, vec2f(depth / weight, own), rays / near_weight);
    // Moving fast across the picture, what was kept is moved again every
    // frame until the pixel's own ray comes, and the seams between pixels
    // kept for different lengths of time are carried along and smeared:
    // this frame's rays around, spread over the pixel, take a share of
    // it for each pixel moved beyond the first.
    let moving = length(before - vec2f(pixel));
    let fast = clamp((moving - 1.0) * RESOLVE_FAST, 0.0, RESOLVE_FASTEST);
    if !mine && fast > 0.0 && total > 1e-6 {
        kept_now = Kept(mix(kept_now.light, spread / total, fast), kept_now.depth, kept_now.rays * (1.0 - fast));
    }
    // On its turn, this frame's ray through it joins the mean of the
    // pixel's rays, each through a place in the pixel of its own: still,
    // the mean of all of them, the n-th weighing 1/n; moving, of the last
    // few, the newest never less than RESOLVE_LEAST.
    if mine {
        let share = max(1.0 / (kept_now.rays + 1.0), RESOLVE_LEAST);
        // Its distance is its own ray's: the clouds' distance is not
        // averaged, a mean of one cloud's and none's being neither's.
        kept_now = Kept(mix(kept_now.light, fresh.light, share), fresh.depth, min(kept_now.rays + 1.0, 255.0));
    }
    return pack(kept_now);
}
