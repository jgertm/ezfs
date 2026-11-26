// Landmarks: structures that stand out of the terrain, as meshes a
// generator made (render/src/landmark.rs has the vertex and what it is
// for), of the shared materials (materials.wgsl), lit as `lit` in
// common.wgsl lights everything, by the sun and sky the terrain has, in
// the shadow of the hills and of the aircraft, and seen through the
// same haze.
//
// A part thinner than a pixel is drawn a pixel thick and as much
// fainter; see `vs`.

struct Landmark {
    // The mesh's origin relative to the camera; w: how many lines.
    offset: vec4f,
    lines: array<PaintedLine, MAX_LINES>,
}

@group(1) @binding(0) var<uniform> landmark: Landmark;

// A part whose thickness comes to less than this share of a pixel is
// not drawn, and fades out from twice that. `landmark::index::GONE`:
// the generator leaves a part out of a level of detail on the strength
// of it.
const GONE = 0.0625;

// The least sine of the angle between a line of sight and the level
// that a widened part is brought forward for: 1.1 degrees.
const GRAZING = 0.02;

struct VsIn {
    // Relative to the mesh's origin.
    @location(0) position: vec3f,
    // How far the cross-section the vertex is part of reaches from its
    // middle, along its two axes.
    @location(1) reach_right: vec3f,
    @location(2) reach_up: vec3f,
    // xy: where the vertex is in the cross-section, -1 to 1 of each
    // reach. z: half the part's length along its axis, m.
    @location(3) place: vec3f,
    // xyz: the surface normal. w: how much of the sky the vertex sees.
    @location(4) normal_light: vec4f,
    // Along and across, m.
    @location(5) texture: vec2f,
    @location(6) material: u32,
}

struct VsOut {
    @builtin(position) clip: vec4f,
    // Relative to the camera.
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) texture: vec2f,
    @location(3) @interpolate(flat) material: u32,
    // How much of the pixel the part covers where it was widened, and
    // how much of the sky it sees.
    @location(4) cover_light: vec2f,
    // The light here and the haze between here and the camera, worked
    // out at the vertices as the terrain's are.
    @location(5) sun: vec3f,
    @location(6) moon: vec3f,
    @location(7) sky: vec3f,
    @location(8) added: vec3f,
    @location(9) through: vec3f,
}

// Up, at a point relative to the camera: away from the centre of the
// earth, which is straight down from the camera.
fn landmark_up(position: vec3f) -> vec3f {
    return normalize(position + frame.up.xyz * frame.sphere.x);
}

@vertex
fn vs(in: VsIn) -> VsOut {
    var position = in.position + landmark.offset.xyz;
    // The vertex's place in its cross-section, from the middle of it.
    let from_middle = in.place.x * in.reach_right + in.place.y * in.reach_up;
    let middle = position - from_middle;
    let distance = max(length(middle), 1e-3);
    let sight = middle / distance;
    // A pixel's size at that distance, m.
    let pixel = distance * sqrt(frame.viewport.z);

    // Two directions across the line of sight: `thin`, square to the
    // part's axis too, in which the part is as thick as its
    // cross-section, and `long`, in which it is as long as it is seen.
    let axis = normalize(cross(in.reach_up, in.reach_right) + vec3f(1e-12, 0.0, 0.0));
    var thin = cross(axis, sight);
    if dot(thin, thin) < 1e-8 {
        // Seen end on: any direction across the sight will do.
        thin = cross(sight, frame.cam_up.xyz);
    }
    thin = normalize(thin);
    let long = cross(sight, thin);
    let half_thin = abs(dot(in.reach_right, thin)) + abs(dot(in.reach_up, thin));
    let half_long_section = abs(dot(in.reach_right, long)) + abs(dot(in.reach_up, long));
    let half_long_axis = in.place.z * abs(dot(axis, long));

    // Widened to half a pixel either side of its middle where it is
    // less; the length is widened only where the whole part is shorter
    // than a pixel, as a pole seen from above is.
    var widen = 1.0;
    var lengthen = 1.0;
    var cover = 1.0;
    if half_thin > 0.0 {
        widen = max(1.0, 0.5 * pixel / half_thin);
        cover = 1.0 / widen;
        // Fading out as it comes to nothing.
        cover *= smoothstep(GONE, 2.0 * GONE, 2.0 * half_thin / pixel);
    }
    if half_long_section > 0.0 {
        lengthen = max(1.0, (0.5 * pixel - half_long_axis) / half_long_section);
        cover *= (half_long_axis + half_long_section) / (half_long_axis + lengthen * half_long_section);
    }
    let moved = (widen - 1.0) * dot(from_middle, thin) * thin + (lengthen - 1.0) * dot(from_middle, long) * long;
    position += moved;

    var clip = frame.view_proj * vec4f(position, 1.0);
    // A widened part reaches below itself by what it was widened by,
    // which near the ground is into the ground, and the ground would
    // hide that half of it. It is brought towards the camera, in depth
    // only, by as far as a line of sight this steep runs under ground
    // that deep.
    let up = landmark_up(position);
    let pull = min(length(moved) / max(abs(dot(sight, up)), GRAZING), 0.9 * clip.w);
    if pull > 0.0 && clip.w > 0.0 {
        clip.z *= clip.w / (clip.w - pull);
    }

    let height = camera_radius() - ground_radius() + dot(position, frame.up.xyz);
    let light = lighting(height, up);
    let ndc = clip.xy / max(abs(clip.w), 1e-6);
    let at = (vec2f(ndc.x, -ndc.y) * 0.5 + 0.5) * frame.viewport.xy;
    let haze = haze(at, normalize(position), length(position));
    return VsOut(
        clip,
        position,
        in.normal_light.xyz,
        in.texture,
        in.material,
        vec2f(cover, in.normal_light.w),
        light.sun,
        light.moon,
        light.sky,
        haze.added,
        haze.transmittance,
    );
}

@fragment
fn fs(in: VsOut) -> FsOut {
    let footprint = fwidth(in.texture);
    let up = landmark_up(in.position);
    let normal = normalize(in.normal);
    let at = noise_at3(frame.noise_cell.xyz, frame.noise_frac.xyz, in.position / 4096.0);
    // The point of sea level under the fragment, for what runs down.
    let height = camera_radius() - ground_radius() + dot(in.position, frame.up.xyz);
    let foot = noise_at3(frame.noise_cell.xyz, frame.noise_frac.xyz, (in.position - up * height) / 4096.0);
    var lines = landmark.lines;
    var paint = vec4f(0.0);
    if in.material == MATERIAL_ROAD {
        paint = material_lines(&lines, u32(landmark.offset.w), in.texture, footprint);
    }
    let surface = material_surface(in.material, in.texture, footprint, at, foot, 1.0 - abs(dot(normal, up)), paint);

    // In the shadow of the hills and of the aircraft. Nothing here
    // casts a landmark's own shadow: the renderer has no shadows but
    // the terrain's heightfield and the aircraft's map.
    let sunlit = terrain_shadow(in.position, frame.up.w + dot(in.position, frame.up.xyz)) * aircraft_shadow(in.position + normal * 0.02);
    // The sky's light as far as the surface sees the sky: under a deck,
    // little (`landmark::girder`).
    let light = lighting_of(in.sun, in.moon, in.sky * in.cover_light.y, up);
    let luminance = lit(surface, light, normal, normalize(-in.position), up, sunlit);
    let seen = luminance * in.through + in.added;
#if COUNT
    return FsOut(vec4f(1.0));
#else
    // Laid over what is behind by how much of the pixel it covers, in
    // the form the target stores: `compressed`, common.wgsl.
    let cover = clamp(in.cover_light.x, 0.0, 1.0);
    return FsOut(vec4f(compressed(seen) * cover, cover));
#endif
}
