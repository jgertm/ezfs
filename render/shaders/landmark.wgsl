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

#if BATCH
// Ordinary buildings (`building::mesh`, render/src/bridges.rs): their
// walls and roofs of the albedo their part carries, by kind and look
// (`building::rules::albedo`), with windows in bands on the walls.
const BUILDING_WALL = 200u;
// Windows' spacing along a wall, m: a choice.
const BUILDING_BAY = 3.0;
// The share of a building's windows lit at night: a choice. The light
// a lit window sends out is the part's `window`, worked out with it.
const BUILDING_LIT = 0.35;
// A lit window's white, 3,000 K (Kim et al.'s Planckian locus, as the
// street lights' is), linear sRGB of luminance 1.
const BUILDING_WARM = vec3f(1.7667, 0.8454, 0.2726);
// How much of a storey and of a bay is window, by kind (`building::Kind`:
// house, flats, commercial, industrial, civic, shed, other): choices.
const BUILDING_ACROSS = array<f32, 7>(0.35, 0.45, 0.65, 0.25, 0.5, 0.0, 0.4);
const BUILDING_ALONG = array<f32, 7>(0.45, 0.5, 0.6, 0.25, 0.5, 0.0, 0.45);

// A wall's lit windows seen from too far for their panes: points, as the
// land's light is (roads.wgsl, `land_points`). A window's cell, a storey
// high and a bay wide, holds one lit window or none, the same that are
// lit when the panes are resolved (`noise` of the building's look, the
// storey and the bay), and a lit one is a blur BUILDING_SIGMA pixels
// wide in the picture carrying all its pane's light. Farther, cells of
// 2^k storeys by 2^k bays each hold a point at a place their hash gives,
// of an exponential draw of mean the cell's 4^k windows times the lit
// share: the octave whose cells are about two pixels across, and
// between two octaves both, in proportion. So the mean over a wall is
// the lit share of its glass at a lit window's luminance from any
// distance, and the light a block's buildings send out is what the
// land's grid gave them (`building::rules::WINDOW_LUMINANCE`).
const BUILDING_SIGMA = 0.6;
// The coarsest octave: cells of 16 storeys by 16 bays. Past it the wall
// is its mean; the buildings' light goes back to the ground's points
// (`buildings_near`) before that matters.
const BUILDING_OCTAVES = 4u;

// The light of one octave's points at a fragment, per unit of a lit
// window's luminance. `to_pixels` takes an offset on the wall, m, into
// pixels; `area` is the pixel's on the wall, m².
fn building_octave(texture: vec2f, size: vec2f, octave: u32, look: u32, pane: f32, to_pixels: mat2x2f, area: f32) -> f32 {
    let cell = size * f32(1u << octave);
    let here = vec2i(floor(texture / cell));
    let key = select(noise_octave(NOISE_BUILDING_WINDOWS, octave), NOISE_BUILDING_WINDOWS, octave == 0u);
    let windows = f32(1u << (2u * octave));
    var sum = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let n = here + vec2i(dx, dy);
            // No storey below the ground.
            if n.x < 0 {
                continue;
            }
            let hash = noise_hash3(key, vec3u(look, vec2u(n + vec2i(1 << 20))));
            var weight = 0.0;
            var middle = (vec2f(n) + 0.5) * cell;
            if octave == 0u {
                // The window's pane, in the middle of its cell, lit as it
                // is when resolved.
                weight = select(0.0, 1.0, f32(hash >> 8u) / 16777216.0 < BUILDING_LIT);
            } else {
                let h = (vec3f(vec3u(hash & 255u, (hash >> 8u) & 255u, hash >> 16u)) + 0.5) / vec3f(256.0, 256.0, 65536.0);
                middle = (vec2f(n) + h.xy) * cell;
                weight = windows * BUILDING_LIT * -log(h.z);
            }
            if weight <= 0.0 {
                continue;
            }
            let pixels = to_pixels * (middle - texture);
            sum += weight * exp(-dot(pixels, pixels) / (2.0 * BUILDING_SIGMA * BUILDING_SIGMA));
        }
    }
    return sum * pane / (2.0 * PI * BUILDING_SIGMA * BUILDING_SIGMA * area);
}

// A wall's window light, per unit of a lit window's luminance, as panes
// near and as points far: `resolved` is the panes' (`pane * share`),
// `jacobian` the wall's texture's change from pixel to pixel.
fn building_windows(resolved: f32, texture: vec2f, jacobian: mat2x2f, size: vec2f, look: u32, pane: f32) -> f32 {
    let mean = BUILDING_LIT * pane / (size.x * size.y);
    let det = determinant(jacobian);
    let area = abs(det);
    if area < 1e-8 {
        return mean;
    }
    // Cells along the pixel's longer side, and the octave whose cells
    // are two pixels across.
    let across = max(length(jacobian[0] / size), length(jacobian[1] / size));
    let wanted = log2(2.0 * across);
    if wanted <= -1.0 {
        return resolved;
    }
    let to_pixels = mat2x2f(vec2f(jacobian[1][1], -jacobian[0][1]), vec2f(-jacobian[1][0], jacobian[0][0])) * (1.0 / det);
    let w = max(wanted, 0.0);
    if w >= f32(BUILDING_OCTAVES) + 1.0 {
        return mean;
    }
    let coarse = u32(floor(w));
    let f = w - floor(w);
    var points = 0.0;
    if coarse <= BUILDING_OCTAVES {
        points += (1.0 - f) * building_octave(texture, size, coarse, look, pane, to_pixels, area);
    }
    if f > 0.0 {
        points += f * select(mean, building_octave(texture, size, coarse + 1u, look, pane, to_pixels, area), coarse < BUILDING_OCTAVES);
    }
    // Between the panes and the points, both, for the octave's cells
    // from four pixels across to two.
    return mix(resolved, points, clamp(wanted + 1.0, 0.0, 1.0));
}

struct BuildingLook {
    surface: Surface,
    // What its lit windows send out at night, cd/m², averaged over the
    // pixel.
    glow: vec3f,
}

// `roof`: whether the face is turned up rather than out. `jacobian` is
// how `texture` changes from pixel to pixel, and `night` whether the
// windows' light is wanted at all.
fn building_look(tag: u32, roof_face: bool, texture: vec2f, footprint: vec2f, jacobian: mat2x2f, night: bool, at: NoiseAt3) -> BuildingLook {
    let part = bridge_parts[tag];
    let packed = part.lines.w;
    let kind = min(max(packed & 15u, 1u) - 1u, 6u);
    let walls = f32((packed >> 4u) & 255u) / 255.0;
    let roof = f32((packed >> 12u) & 255u) / 255.0;
    let storey = max(f32(packed >> 20u) / 10.0, 2.5);
    let look = part.fade.z;
    let grain = sqrt(footprint.x * footprint.y);
    // Mottling 2 m across, where a pixel can show it.
    let shown = material_visible(2.0, grain);
    var mottle = 0.0;
    if shown > 0.0 {
        mottle = 0.5 * (material_noise(at, 11u) - 0.5) * shown;
    }
    // Homes warm, stucco and wood; the rest grey; `look` between.
    let warm = vec3f(1.06, 0.99, 0.88);
    let grey = vec3f(0.98, 1.0, 1.03);
    let homes = select(look, 0.15 * look, kind <= 1u);
    let tint = mix(warm, grey, select(homes, 0.85 + 0.15 * look, kind >= 2u && kind <= 4u));
    if roof_face {
        return BuildingLook(Surface(roof * tint * (1.0 + 0.6 * mottle), 0.0, 0.9, 0.04), vec3f(0.0));
    }
    let wall = Surface(walls * tint * (1.0 + 0.3 * mottle), 0.0, 0.85, 0.04);
    // Windows: a box-filtered grid of panes, the storeys' from the foot
    // up and the bays' round the walls.
    let across = BUILDING_ACROSS[kind];
    let along = BUILDING_ALONG[kind];
    let u = material_cover_repeating(texture.y - 0.5 * (1.0 - across) * BUILDING_BAY, across * BUILDING_BAY, BUILDING_BAY, footprint.y);
    let v = material_cover_repeating(texture.x - 0.5 * (1.0 - along) * storey, along * storey, storey, footprint.x);
    let pane = select(u * v, 0.0, texture.x < 0.0);
    let glass = Surface(vec3f(0.02), 0.0, 0.1, 0.04);
    let surface = Surface(mix(wall.color, glass.color, pane), 0.0, mix(wall.roughness, glass.roughness, pane), 0.04);
    // Which panes are lit: by `noise` of the building's look, the storey
    // and the bay; where a pixel spans several, their share.
    if !night {
        return BuildingLook(surface, vec3f(0.0));
    }
    let cell = vec2u(vec2i(floor(vec2f(texture.x / storey, texture.y / BUILDING_BAY))) + vec2i(1 << 20));
    let seed = u32(look * 16777216.0);
    let lit = f32(noise_hash3(NOISE_BUILDING_WINDOWS, vec3u(seed, cell)) >> 8u) / 16777216.0 < BUILDING_LIT;
    let resolved = pane * select(0.0, 1.0, lit);
    let panes = across * BUILDING_BAY * along * storey;
    let windows = building_windows(resolved, texture, jacobian, vec2f(storey, BUILDING_BAY), seed, panes);
    return BuildingLook(surface, BUILDING_WARM * part.fade.w * windows);
}
#endif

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
#if BATCH
    let jacobian = mat2x2f(dpdx(in.texture), dpdy(in.texture));
#endif
    let up = landmark_up(in.position);
    var normal = normalize(in.normal);
#if BATCH
    // A building's faces share their corners: each face's normal is
    // worked out from how its position changes across the picture,
    // turned towards the camera, the side drawn.
    let faced = normalize(cross(dpdx(in.position), dpdy(in.position)) + vec3f(1e-12, 0.0, 0.0));
    if (in.material & 255u) == BUILDING_WALL {
        normal = select(faced, -faced, dot(faced, in.position) > 0.0);
    }
#endif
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
#if BATCH
    // A building's surface is its own (`building_look`), and is not
    // worked out as a material's first.
    var surface: Surface;
    if material != BUILDING_WALL {
        surface = material_surface(material, in.texture, footprint, at, foot, 1.0 - abs(dot(normal, up)), paint);
    }
#else
    var surface = material_surface(material, in.texture, footprint, at, foot, 1.0 - abs(dot(normal, up)), paint);
#endif
#if BATCH
    var glow = vec3f(0.0);
    // Below the photocells' switch, the windows are lit.
    let dark = 1.0 - smoothstep(0.5 * LANDMARK_SWITCH, 2.0 * LANDMARK_SWITCH, 0.5 * dot(in.sky, vec3f(0.2126, 0.7152, 0.0722)));
    if material == BUILDING_WALL {
        let night = dark > 0.0 && buildings_near(length(in.position)) > 0.0;
        let b = building_look(in.material >> 8u, dot(normal, up) > 0.7, in.texture, footprint, jacobian, night, at);
        surface = b.surface;
        glow = b.glow;
    }
#endif

    // In the shadow of the hills, of the aircraft, and of the landmarks,
    // itself among them.
    let sunlit = terrain_shadow(in.position, frame.up.w + dot(in.position, frame.up.xyz)) * aircraft_shadow(in.position + normal * 0.02)
        * landmark_shadow(in.position, normal, in.own, 1.0) * cloud_shadow(in.position, height);
    // The sky's light as far as the surface sees the sky: under a deck,
    // little (`landmark::girder`).
    let light = lighting_of(in.sun, in.moon, in.sky * in.cover_light.y, up);
    var luminance = lit(surface, light, normal, normalize(-in.position), up, sunlit) + spot_light(surface, normal, normalize(-in.position), in.position);
#if BATCH
    // The map's bridges, all in one draw, have no lights of their own;
    // buildings their lit windows, on below their photocells' switch as
    // a landmark's lights are.
    luminance += glow * dark * buildings_near(length(in.position));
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
    // Translucent openings between aluminium louvers. The lighting designer
    // describes a soft white internal glow. Its luminance is representative.
    if material == 18u { luminance += vec3f(10.0); }
#if PLACED
    // Representative indirect sodium footlighting of the Palace's buff masonry.
    // Upward-facing roofs receive little of it. See README, Palace of Fine Arts.
    if material == 19u || material == 20u {
        let night = 1.0 - smoothstep(0.5 * LANDMARK_SWITCH, 2.0 * LANDMARK_SWITCH, 0.5 * dot(in.sky, vec3f(0.2126, 0.7152, 0.0722)));
        // White architectural floodlighting uses a representative reflected luminance.
        let flood = select(vec3f(3.0, 1.6, 0.55), vec3f(3.0), material == 20u);
        luminance += flood * night * in.cover_light.y * (1.0 - max(dot(normal, up), 0.0));
    }
#endif
    let seen = luminance * in.through + in.added;
#if COUNT
    return FsOut(counted(), distance_out(dot(in.position, frame.cam_forward.xyz), vec3f(0.0), vec3f(0.0)));
#else
    // Laid over what is behind by how much of the pixel it covers, in
    // the form the target stores: `compressed`, common.wgsl. The
    // buildings, drawn before what is behind them, cover as much of the
    // pixel's samples instead (`Draw::Buildings`, alpha to coverage).
    let cover = clamp(in.cover_light.x, 0.0, 1.0);
#if COVERAGE
    return FsOut(vec4f(compressed(seen), cover), distance_out(dot(in.position, frame.cam_forward.xyz), seen, vec3f(0.0)));
#else
    return FsOut(vec4f(compressed(seen) * cover, cover), distance_out(dot(in.position, frame.cam_forward.xyz), seen, vec3f(0.0)));
#endif
#endif
}
