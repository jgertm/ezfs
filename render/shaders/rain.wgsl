// The rain about the camera (`render::rain`): a quad for each drop on the
// canopy and each streak near the camera, over the finished picture. Comes
// after composite.wgsl and tonemap.wgsl, whose scene and tone curve it uses.
//
// A drop is a lens that shows nearly all that is before it upside down
// (Garg and Nayar, "Vision and Rain", Int. J. Computer Vision 75, 3, 2007):
// a pixel of it shows the scene on the other side of its middle.

struct DropIn {
    // Its two ends, -1 to 1 each way in the picture.
    @location(0) ends: vec4f,
    // Its radius across and up; its cover; and how far, m, what it hides is.
    @location(1) look: vec4f,
}

struct DropOut {
    @builtin(position) clip: vec4f,
    // Across it, -1 to 1 each way, and its middle in the picture.
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) middle: vec2f,
    @location(2) @interpolate(flat) look: vec2f,
}

// How far from its middle a drop's edge shows the scene, of the picture's
// half height.
const DROP_WIDE = 0.7;

// The scene's distance, log2 of m.
@group(1) @binding(4) var scene_distance: texture_2d<f32>;

@vertex
fn vs_rain(@builtin(vertex_index) index: u32, in: DropIn) -> DropOut {
    let corners = array(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0), vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0));
    let corner = corners[index];
    // Along it in the picture, whose pixels are square in units of its radius.
    let line = (in.ends.zw - in.ends.xy) / in.look.xy;
    let along = select(vec2f(0.0, 1.0), normalize(line), length(line) > 1e-3);
    let across = vec2f(-along.y, along.x);
    let end = select(in.ends.xy, in.ends.zw, corner.y > 0.0);
    let place = end + (across * corner.x + along * corner.y) * in.look.xy;
    return DropOut(vec4f(place, 0.0, 1.0), corner, 0.5 * (in.ends.xy + in.ends.zw), in.look.zw);
}

@fragment
fn fs_rain(in: DropOut) -> @location(0) vec4f {
    let size = vec2i(textureDimensions(scene));
    let pixel = clamp(vec2i(in.clip.xy * tone.picture.xy), vec2i(0), size - 1);
    let r = length(in.at);
    if r >= 1.0 || exp2(textureLoad(scene_distance, pixel, 0).r) < in.look.y {
        return vec4f(0.0);
    }
    // What is on the other side of its middle, in the picture's height.
    let here = vec2f(in.clip.x * tone.picture.x, in.clip.y * tone.picture.y) / vec2f(size) * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    let half_height = vec2f(f32(size.y) / f32(size.x), 1.0);
    let side = (here - in.middle) / half_height;
    let turned = in.middle - normalize(side + vec2f(0.0, -1e-4)) * r * DROP_WIDE * half_height;
    let there = clamp(turned, vec2f(-0.98), vec2f(0.98)) * vec2f(0.5, -0.5) + 0.5;
    // Its rim turns light away.
    let light = composited(vec2i(there * vec2f(size))) * mix(1.05, 0.6, smoothstep(0.55, 1.0, r));
    let cover = in.look.x * smoothstep(1.0, 0.65, r);
    return displayed(light) * cover;
}
