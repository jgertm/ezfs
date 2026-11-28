// Landmarks: structures that stand out of the terrain, as meshes a
// generator made (render/src/landmark.rs has the vertex and what it is
// for), of the shared materials (materials.wgsl), lit as `lit` in
// common.wgsl lights everything, by the sun and sky the terrain has, in
// the shadow of the hills, of the aircraft and of the landmarks, and
// seen through the same haze.
//
// A part thinner than a pixel is drawn a pixel thick and as much
// fainter; see `vs`.

// The illuminance on a surface facing the northern sky below which a
// landmark's roadway lights are on, lx: `lights::fixture::ROADWAY_SWITCH`.
const LANDMARK_SWITCH = 16.1459;

// A full cutoff head's shape and the lumens it sends per cd of peak:
// `lights::fixture::roadway`, as roads.wgsl has them.
const LANDMARK_FLUX = 4.66751;

fn landmark_shape(gamma: f32) -> f32 {
    let knee = 1.0471976;
    if gamma <= knee {
        return 1.0;
    }
    let t = clamp((gamma - knee) / (1.5707964 - knee), 0.0, 1.0);
    let c = cos(t * 1.5707964);
    return c * c;
}

// The least sine of the angle between a line of sight and the level
// that a widened part is brought forward for: 1.1 degrees.
const GRAZING = 0.02;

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
    // How far the part reaches either way across the sunlight: what it
    // casts into the shadow maps of itself (`landmark_shadow`).
    @location(10) own: f32,
}

// Up, at a point relative to the camera: away from the centre of the
// earth, which is straight down from the camera.
fn landmark_up(position: vec3f) -> vec3f {
    return normalize(position + frame.up.xyz * frame.sphere.x);
}

@vertex
#if PLACED
fn vs(raw: VsIn, p: Placement) -> VsOut {
    let in = placed_vertex(raw, p);
#else
fn vs(in: VsIn) -> VsOut {
#endif
    let tag = in.material >> 8u;
    var position = in.position + landmark_offset(tag);
    let middle = position - from_middle(in);
    let distance = max(length(middle), 1e-3);
    let sight = middle / distance;
    // A pixel's size at that distance, m: the part is widened to it
    // (parts.wgsl).
    let pixel = distance * sqrt(frame.viewport.z);
    let w = widened(in, sight, pixel, normalize(cross(sight, frame.cam_up.xyz)));
    let moved = w.moved;
    // Gone with its road, by the size of a pixel on the ground as the
    // roads measure it: the square root of its footprint's area.
    let level = abs(dot(sight, landmark_up(middle)));
    let cover = w.cover * landmark_fade(tag, pixel / sqrt(max(level, 0.01)));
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
    let light = lighting_at(position, height, up);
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
        half_thickness(in, -frame.sun_dir.xyz, normalize(cross(frame.sun_dir.xyz, frame.cam_up.xyz + vec3f(1e-6, 2e-6, 0.0)))),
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
    let material = in.material & 255u;
    var paint = vec4f(0.0);
    if material == MATERIAL_ROAD || material == MATERIAL_BALLAST {
        var lines: array<PaintedLine, MAX_LINES>;
        let count = landmark_lines(in.material >> 8u, &lines);
        paint = material_lines(&lines, count, in.texture, footprint);
    }
    let surface = material_surface(material, in.texture, footprint, at, foot, 1.0 - abs(dot(normal, up)), paint);

    // In the shadow of the hills, of the aircraft, and of the landmarks,
    // itself among them.
    let sunlit = terrain_shadow(in.position, frame.up.w + dot(in.position, frame.up.xyz)) * aircraft_shadow(in.position + normal * 0.02)
        * landmark_shadow(in.position, normal, in.own, 1.0) * cloud_shadow(in.position, height);
    // The sky's light as far as the surface sees the sky: under a deck,
    // little (`landmark::girder`).
    let light = lighting_of(in.sun, in.moon, in.sky * in.cover_light.y, up);
    var luminance = lit(surface, light, normal, normalize(-in.position), up, sunlit) + spot_light(surface, normal, normalize(-in.position), in.position);
#if BATCH
    // The map's bridges, all in one draw, have no lights of their own.
#else
    // Its own roadway lights, on below their photocells' switch: each a
    // full cutoff head (`lights::fixture::roadway`, roads.wgsl's
    // `roadway_shape`), lighting what is below it. What a head's light
    // falls on beyond 80 m is left out.
    let count = u32(landmark.lamp_info.x);
    if count > 0u && 0.5 * dot(in.sky, vec3f(0.2126, 0.7152, 0.0722)) < LANDMARK_SWITCH {
        var e = 0.0;
        for (var n = 0u; n < min(count, MAX_LAMPS); n++) {
            let head = landmark.offset.xyz + landmark.lamps[n].xyz;
            let v = in.position - head;
            let d2 = dot(v, v);
            let drop = -dot(v, up);
            if d2 > 6400.0 || drop <= 0.0 {
                continue;
            }
            let d = sqrt(d2);
            let gamma = acos(clamp(drop / d, -1.0, 1.0));
            e += landmark.lamps[n].w / LANDMARK_FLUX * landmark_shape(gamma) * max(dot(normal, -v / d), 0.0) / d2;
        }
        // Nothing stops a head's light on its way here but the facing
        // of the surface: under the deck, which hides the heads, it is
        // taken to see as much of them as it sees of the sky
        // (`landmark::girder`), which there is little.
        luminance += surface.color * (1.0 - surface.metallic) / PI * e * in.cover_light.y * landmark.lamp_info.yzw;
    }
#endif
    // Diffuse interior light visible through a glazed office facade.
    if material == 12u {
        luminance += vec3f(12.0, 9.5, 7.0);
    }
    let seen = luminance * in.through + in.added;
#if COUNT
    return FsOut(counted(), distance_out(dot(in.position, frame.cam_forward.xyz), vec3f(0.0), vec3f(0.0)));
#else
    // Laid over what is behind by how much of the pixel it covers, in
    // the form the target stores: `compressed`, common.wgsl.
    let cover = clamp(in.cover_light.x, 0.0, 1.0);
    return FsOut(vec4f(compressed(seen) * cover, cover), distance_out(dot(in.position, frame.cam_forward.xyz), seen, vec3f(0.0)));
#endif
}
