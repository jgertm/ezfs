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
// - Refresh: by a moving foreground edge, history must agree with the
//   opacity of current depth-compatible rays. With large motion relative
//   to cloud distance, prefer those rays to a reprojected point.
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
// Reject a ray that marched to a substantially different surface before
// normalizing the spatial weights. Even a tiny weight can otherwise become
// the whole result when the other candidates are also on the wrong surface.
const RESOLVE_DEPTH_LIMIT = 1.0;
const RESOLVE_MIN_SUPPORT = 1e-6;
// Foreground within 64 m (log2), such as the aircraft in chase view.
const RESOLVE_FOREGROUND = 6.0;
// The least share of what is kept a pixel's own ray is, on its turn:
// a pixel's rays are averaged, the n-th weighing 1/n, up to the last
// seven or so (`Kept::rays`).
const RESOLVE_LEAST = 0.15;
const RESOLVE_COVER_MARGIN = 0.12;
// How much of what is kept this frame's rays around take the place of,
// for each pixel it moved beyond the first, and at most (`fs`).
const RESOLVE_FAST = 0.05;
const RESOLVE_FASTEST = 0.3;

// A texel of the march or of the clouds kept: the light they add,
// exposed, and their transmittance; log2 of the clouds' distance, and
// of the scene's; and how many of the pixel's own rays it is the mean
// of, zero where it is this frame's rays around spread over it, and
// negative where no current ray matched its surface.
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
    let light = min(k.light, vec4f(HELD_MOST));
    return vec4u(pack2x16float(light.rg), pack2x16float(light.ba), pack2x16float(k.depth), pack2x16float(vec2f(k.rays, 0.0)));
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
    // The cloud depth is the mean scattering distance, not the end of
    // the march. Keep this shortcut away from nearby, clipped rays.
    let hidden = h.light.a <= 0.05 && min(h.depth.y, own) > max(RESOLVE_FOREGROUND, h.depth.x + 1.0);
    return h.rays >= 0.0 && (abs(h.depth.y - own) <= RESOLVE_SAME || both_far || hidden);
}

fn depth_weight(gap: f32) -> f32 {
    return select(0.0, exp2(-RESOLVE_DEPTH_SHARPNESS * gap), gap <= RESOLVE_DEPTH_LIMIT);
}

// A reprojected point approximates the integral along the ray. Inside
// cloud the eye traverses an appreciable share of that integral each frame.
fn volume_refresh(motion: f32, depth: f32) -> f32 {
    return smoothstep(0.01, 0.06, motion * exp2(-depth));
}

fn blended_depth(old: Kept, fresh: Kept, share: f32) -> f32 {
    // Clear air has no reprojectable position. Keep the distance of the
    // sample that contributed more cloud to the blend.
    let take_new = share >= 1.0 || share * (1.0 - fresh.light.a) > (1.0 - share) * (1.0 - old.light.a);
    return select(old.depth.x, fresh.depth.x, take_new);
}

// The mean `old` of a pixel's rays with one more: still, the mean of all
// of them, the n-th weighing 1/n; moving, of the last few, the newest
// never less than RESOLVE_LEAST, nor than `least`.
fn joined(old: Kept, fresh: Kept, own: f32, least: f32) -> Kept {
    let share = max(max(1.0 / (old.rays + 1.0), RESOLVE_LEAST), least);
    return Kept(mix(old.light, fresh.light, share), vec2f(blended_depth(old, fresh, share), own), min(old.rays + 1.0, 255.0));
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
    let block = pixel / CLOUD_BLOCK;
    let turn = cloud_turn(clouds.count.z);
    // Whether this frame's ray went through it.
    let mine = all(pixel == min(block * CLOUD_BLOCK + turn, full - 1));
    // From the same place as the frame before, the pixel's own texel, not
    // a filter over those around: a still's hundreds of turns would add
    // up its errors. Only where the scene behind is the same too: a still
    // page lets go of what it does not use once it is complete, and what
    // is behind a pixel can change then.
    if clouds.count.w >= 2u && !tuned(TUNED_NO_CLOUD_HISTORY) {
        let was = textureLoad(history, pixel, 0);
        var h = kept(was);
        if h.rays >= 0.0 && abs(h.depth.y - own) <= RESOLVE_SAME {
            let before = clouds.previous_forward.w;
            let joins = mine && clouds.count.w == 3u;
            if !joins && before == frame.exposure.x {
                return was;
            }
            // At another exposure, the same light.
            h.light = vec4f(h.light.rgb * frame.exposure.x / max(before, 1e-30), h.light.a);
            if joins {
                h = joined(h, marched_ray(textureLoad(marched, block, 0)), own, 0.0);
            }
            return pack(h);
        }
    }
    // This frame's rays around: their extent, and their spread over the
    // pixel.
    var low = 1.0;
    var high = 0.0;
    var spread = vec4f(0.0);
    var spread_depth = 0.0;
    var total = 0.0;
    var depth_total = 0.0;
    var foreground_edge = false;
#if RAIN
    // Whether any of them looked for a cloud, and the rain's share of what
    // hides the pixel.
    var clouded = false;
    var rain_share = 0.0;
#endif
    for (var k = 0; k < 9; k++) {
        let q = clamp(block + vec2i(k % 3 - 1, k / 3 - 1), vec2i(0), quarter - 1);
        let texel = textureLoad(marched, q, 0);
        let r = marched_ray(texel);
        let gap = abs(r.depth.y - own);
#if RAIN
        clouded = clouded || (texel.w & 0xfffu) > 0u;
#endif
        foreground_edge = foreground_edge || (min(r.depth.y, own) < RESOLVE_FOREGROUND && gap > RESOLVE_DEPTH_LIMIT);
        // Where its ray went through, and how near.
        let d = vec2f(pixel - min(q * CLOUD_BLOCK + turn, full - 1)) / f32(CLOUD_BLOCK);
        let w = max(1.0 - abs(d.x), 0.0) * max(1.0 - abs(d.y), 0.0) * depth_weight(gap);
        spread += w * r.light;
#if RAIN
        rain_share += w * unpack4x8unorm(texel.w).w;
#endif
        if w > 0.0 {
            low = min(low, r.light.a);
            high = max(high, r.light.a);
        }
        // The clouds' distance as much as each ray found cloud: one that
        // found none says nothing of where the clouds are.
        let found = w * (1.0 - r.light.a);
        spread_depth += found * r.depth.x;
        depth_total += found;
        total += w;
    }
#if RAIN
    rain_share = select(1.0, rain_share / total, total > RESOLVE_MIN_SUPPORT);
#endif
    // The bilinear footprint can be entirely clipped by a foreground
    // object even when some of the nine rays reached the background.
    // Search both rings with a kernel that reaches those samples.
    if total <= RESOLVE_MIN_SUPPORT {
        for (var k = 0; k < 25; k++) {
            let o = vec2i(k % 5 - 2, k / 5 - 2);
            let q = clamp(block + o, vec2i(0), quarter - 1);
            let r = marched_ray(textureLoad(marched, q, 0));
            let d = vec2f(pixel - min(q * CLOUD_BLOCK + turn, full - 1)) / f32(CLOUD_BLOCK);
            let w = depth_weight(abs(r.depth.y - own)) / (1.0 + dot(d, d));
            if w > 0.0 {
                low = min(low, r.light.a);
                high = max(high, r.light.a);
            }
            spread += w * r.light;
            let found = w * (1.0 - r.light.a);
            spread_depth += found * r.depth.x;
            depth_total += found;
            total += w;
        }
    }
    var fresh = Kept(vec4f(0.0, 0.0, 0.0, 1.0), vec2f(FARTHEST_LOG2, own), -1.0);
    if total > RESOLVE_MIN_SUPPORT {
        fresh = Kept(spread / total, vec2f(select(FARTHEST_LOG2, spread_depth / depth_total, depth_total > 1e-4), own), 0.0);
    }
#if RAIN
    // No ray stopped where this pixel does, as at a tree on a ridge: no
    // cloud is before it, but rain can be.
    if total <= RESOLVE_MIN_SUPPORT {
        let along = ray(vec2f(pixel) + 0.5, vec2f(full));
        let limit = min(exp2(own) / max(dot(along, frame.cam_forward.xyz), 1e-3), frame.aerial.x);
        let rain = rain_along(along, dot(along, frame.up.xyz), limit);
        let hidden = 1.0 - rain.through;
        if hidden > 0.0 {
            let h = haze(along, rain.middle);
            fresh = Kept(vec4f((rain.light * h.transmittance + h.added * hidden) * frame.exposure.x, rain.through), vec2f(log2(max(rain.middle, 1.0)), own), 0.0);
        }
    }
#endif
    if mine {
        fresh = marched_ray(textureLoad(marched, block, 0));
    }
#if RAIN
    // Rain alone has no noise to take the mean of. It is about the eye and
    // has no one distance: moved as a cloud is, it would pile up in an edge.
    if !clouded {
        return pack(fresh);
    }
#endif
    if clouds.count.w == 0u || tuned(TUNED_NO_CLOUD_HISTORY) {
        return pack(fresh);
    }
    let travel = length(clouds.moved.xyz);
    let fresh_volume = volume_refresh(travel, fresh.depth.x);
    if fresh_volume >= 1.0 {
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
    if !mine && fresh_volume == 0.0 {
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
    var history_support = 0.0;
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
        weight += w;
        // How much of the four nearest, as a bilinear filter weighs them,
        // was of the same thing.
        if same && o.x >= 0 && o.x <= 1 && o.y >= 0 && o.y <= 1 {
            let bilinear = select(1.0 - t.x, t.x, o.x == 1) * select(1.0 - t.y, t.y, o.y == 1);
            near_weight += bilinear;
            rays += bilinear * h.rays;
            let found = bilinear * (1.0 - h.light.a);
            depth += found * h.depth.x;
            history_support += found;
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
    let moving = length(before - vec2f(pixel));
    let valid = fresh.rays >= 0.0;
    if valid && foreground_edge && moving > 0.05 && (light.a < low - RESOLVE_COVER_MARGIN || light.a > high + RESOLVE_COVER_MARGIN) {
        return pack(fresh);
    }
    let history_depth = select(FARTHEST_LOG2, depth / history_support, history_support > 1e-4);
    var kept_now = Kept(light, vec2f(history_depth, own), rays / near_weight);
    // Moving fast across the picture, what was kept is moved again every
    // frame until the pixel's own ray comes, and the seams between pixels
    // kept for different lengths of time are carried along and smeared:
    // this frame's rays around, spread over the pixel, take a share of
    // it for each pixel moved beyond the first.
    let fast = clamp((moving - 1.0) * RESOLVE_FAST, 0.0, RESOLVE_FASTEST);
    var volume = max(fresh_volume, volume_refresh(travel, history_depth));
#if RAIN
    // The rain changes as the eye comes nearer, in all the pixels at once,
    // and has no noise: what is kept gives way as far as it is rain. Else
    // the pixels with a cloud behind the rain, whose own rays come seldom,
    // show it as it was some seconds ago, and those without as it is: a line
    // at the horizon.
    volume = max(volume, RESOLVE_FASTEST * rain_share);
#endif
    // On its turn, this frame's ray through it joins the mean of the
    // pixel's rays, each through a place in the pixel of its own.
    if mine {
        kept_now = joined(kept_now, fresh, own, volume);
    } else if valid {
        let share = max(fast, volume);
        kept_now = Kept(mix(light, fresh.light, share), vec2f(blended_depth(kept_now, fresh, share), own), kept_now.rays * (1.0 - share));
    }
    return pack(kept_now);
}
