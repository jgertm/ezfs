// The targets of Air Combat (`render::combat`): balloons and zeppelins,
// an instance each, lit as the aircraft is (`lit`, common.wgsl). A
// balloon shot down folds together; a zeppelin's skin burns away from
// the frame under it.
//
// Lines starting with # choose between variants; see render/src/shader.rs.

struct TargetIn {
    // In the target's own axes, forward, right and down, m.
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    // The part it is of (`PART_`), and where on it: round, 0 to 1, and
    // along, 0 to 1.
    @location(2) look: vec3f,
    // From the camera, m; and how far it has folded or burned, 0 to 1.
    @location(3) offset: vec4f,
    // Its axes to the world's, a quaternion.
    @location(4) turn: vec4f,
    // The damage it has taken, 0 to 1; its number, which picks its
    // colours; what its own light is times; 0.
    @location(5) state: vec4f,
}

// `render::combat::Part`.
const PART_ENVELOPE = 0.0;
const PART_BASKET = 1.0;
const PART_ROPE = 2.0;
const PART_HULL = 3.0;
const PART_FIN = 4.0;
const PART_CAR = 5.0;

struct TargetOut {
    @builtin(position) clip: vec4f,
    // From the camera.
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) look: vec3f,
    // In its own axes.
    @location(3) own: vec3f,
    @location(4) distance: f32,
    @location(5) @interpolate(flat) gone: f32,
    @location(6) @interpolate(flat) state: vec4f,
}

fn turned(q: vec4f, v: vec3f) -> vec3f {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

@vertex
fn vs(in: TargetIn) -> TargetOut {
    var own = in.position;
    let gone = in.offset.w;
    if in.look.x == PART_ENVELOPE && gone > 0.0 {
        // Folded along its height, its air out of the top.
        let angle = in.look.y * 6.2831853;
        let folds = 0.5 + 0.3 * sin(5.0 * angle + 4.0 * in.look.z + in.state.y) + 0.2 * sin(9.0 * angle - 7.0 * in.look.z);
        let in_by = clamp(gone * (0.55 + 0.45 * folds), 0.0, 0.94);
        own = vec3f(own.xy * (1.0 - in_by), own.z + gone * (1.0 - in.look.z) * 2.5 * folds);
    }
    let world = in.offset.xyz + turned(in.turn, own);
    let clip = frame.view_proj * vec4f(world, 1.0);
    return TargetOut(clip, world, turned(in.turn, in.normal), in.look, own, clip.w, gone, in.state);
}

// A line `width` wide where `x` crosses a whole number, by how much of a
// pixel it covers.
fn seam(x: f32, width: f32) -> f32 {
    let w = max(fwidth(x), 1e-5);
    let d = abs(fract(x + 0.5) - 0.5);
    return clamp((0.5 * width - d) / w + 0.5, 0.0, 1.0) * min(1.0, width / w + 0.2);
}

// 1 where `x` is in the first half of its turn, its edge a pixel wide.
fn half_of(x: f32) -> f32 {
    let w = max(fwidth(x), 1e-5);
    let d = abs(fract(x) - 0.5) - 0.25;
    return mix(clamp(d / w + 0.5, 0.0, 1.0), 0.5, clamp(w * 2.0 - 1.0, 0.0, 1.0));
}

fn blotch(p: vec3f, number: f32, octaves: u32) -> f32 {
    let q = p + vec3f(0.0, 0.0, 97.0 * number);
    let cell = floor(q);
    return noise_fractal_value3(NOISE_COMBAT_LOOK, vec3i(cell), q - cell, octaves, 0.5);
}

// A balloon's fabric: two colours, in one of four patterns.
fn fabric(look: vec3f, number: f32) -> vec3f {
    let n = u32(number);
    var first = array<vec3f, 6>(vec3f(0.62, 0.05, 0.03), vec3f(0.03, 0.13, 0.42), vec3f(0.75, 0.30, 0.02), vec3f(0.02, 0.28, 0.20), vec3f(0.38, 0.05, 0.30), vec3f(0.70, 0.52, 0.03));
    var second = array<vec3f, 6>(vec3f(0.78, 0.70, 0.52), vec3f(0.80, 0.62, 0.08), vec3f(0.10, 0.05, 0.20), vec3f(0.78, 0.76, 0.66), vec3f(0.78, 0.38, 0.10), vec3f(0.05, 0.16, 0.34));
    let round = look.y;
    let along = look.z;
    // Each has its own derivatives: worked out before one is picked.
    let gores = half_of(round * 12.0);
    let bands = half_of(along * 4.5);
    let spiral = half_of(round * 6.0 + along * 3.0);
    let zigzag = half_of(along * 4.0 + abs(fract(round * 12.0) - 0.5) * 0.8);
    var patterns = array<f32, 4>(gores, bands, spiral, zigzag);
    let share = patterns[n % 4u];
    return mix(second[n % 6u], first[n % 6u], share) * (1.0 - 0.35 * seam(round * 24.0, 0.03));
}

@fragment
fn fs(in: TargetOut, @builtin(front_facing) front: bool) -> FsOut {
    let part = round(in.look.x);
    let damage = in.state.x;
    let number = in.state.y;
    let to_eye = normalize(-in.position);
    let up = frame.up.xyz;
    var normal = normalize(in.normal);
    normal = select(-normal, normal, front);
    // How the light falls, and what the surface is.
    var color = vec3f(0.5);
    var roughness = 0.7;
    var metallic = 0.0;
    // The share of the light on its far side that comes through it, and
    // its own light, cd/m².
    var through = 0.0;
    var own = vec3f(0.0);

    let cloth = fabric(in.look, number);
    let rings = seam(in.look.z * 24.0, 0.05);
    let lengths = seam(in.look.y * 24.0, 0.06);
    let scorch = blotch(in.own * 0.45, number, 3u);
    let skin = blotch(in.own * vec3f(0.11, 0.16, 0.16), number, 3u);
    let weave = half_of(in.own.z * 6.0) * half_of((in.own.x + in.own.y) * 5.0);
    let panes = half_of(in.look.y * 9.0);
    let char = smoothstep(0.62, 0.40, scorch + 0.55 * (1.0 - damage)) * step(0.001, damage);
    if part == PART_ENVELOPE {
        color = cloth * (1.0 - 0.85 * char);
        roughness = 0.55;
        through = 0.35;
        // The burner's flame lights the fabric from inside.
        own = cloth * vec3f(1.0, 0.55, 0.22) * 260.0 * in.look.z * in.look.z * (1.0 - in.gone);
    } else if part == PART_BASKET {
        color = vec3f(0.30, 0.17, 0.07) * (0.8 + 0.4 * weave);
        roughness = 0.9;
    } else if part == PART_ROPE {
        color = vec3f(0.12, 0.10, 0.08);
    } else {
        // Doped cloth with aluminium in it, over a frame.
        color = vec3f(0.56, 0.57, 0.58) * (0.94 + 0.12 * scorch) * (1.0 - 0.3 * max(rings, lengths) * step(part, PART_HULL));
        roughness = 0.5;
        metallic = 0.25;
        if part == PART_HULL {
            // A band of colour round the bow and the stern.
            let band = max(smoothstep(0.004, 0.0, abs(in.look.z - 0.10) - 0.012), smoothstep(0.004, 0.0, abs(in.look.z - 0.72) - 0.012));
            color = mix(color, vec3f(0.55, 0.05, 0.03), band);
        }
        if part == PART_FIN {
            color = mix(color, vec3f(0.55, 0.05, 0.03), step(0.62, in.look.z));
        }
        if part == PART_CAR {
            // Its windows, lit.
            let window = step(0.65, in.look.z) * step(in.look.z, 0.85) * panes;
            color = mix(color * 0.7, vec3f(0.03), window);
            own = vec3f(1.0, 0.75, 0.42) * 45.0 * window * (1.0 - in.gone);
        }
        color *= 1.0 - 0.9 * char;
        metallic *= 1.0 - char;
        // The skin burns from where it was hit, amidships first, to the
        // frame.
        if in.gone > 0.0 {
            let reach = in.gone * 1.7 - abs(in.look.z - 0.5) * 0.9 - skin;
            let framed = max(rings, lengths);
            if reach > 0.0 && (framed < 0.5 || part != PART_HULL) && part != PART_CAR {
                discard;
            }
            let ember = smoothstep(-0.16, 0.0, reach);
            color *= 1.0 - 0.95 * ember;
            own += vec3f(3.0, 0.75, 0.10) * ember * ember * smoothstep(0.35, 0.0, reach) / frame.exposure.x;
        }
    }
    let surface = Surface(color, metallic, roughness, 0.04);
    let height = camera_radius() - ground_radius() + dot(in.position, up);
    let sunlit = terrain_shadow(in.position, frame.up.w + dot(in.position, up)) * cloud_shadow(in.position, max(height, 0.0));
    let light = lighting(max(height, 0.0), up);
    var luminance = lit(surface, light, normal, to_eye, up, sunlit) + own;
    luminance += color * through / PI * (light.sun * sunlit * max(-dot(normal, frame.sun_dir.xyz), 0.0) + 0.3 * light.sky);
    let distance = length(in.position);
    let haze = haze(in.position / distance, distance);
    return fs_out(luminance * haze.transmittance + haze.added, in.distance);
}
