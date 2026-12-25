// An airport's pavement and the paint on it: meshes laid on the ground
// the terrain is drawn from (`landmark::paving` has how, and what each
// vertex carries), drawn after the terrain, lit as it is.
//
// The pavement lies on the finest ground; the terrain drawn may be a
// coarser level of it, within a pixel of height (`app/src/terrain_view.rs`).
// So it is tested against the terrain's depth through a window: each
// vertex's depth is that of a point brought towards the camera, along
// the line of sight, by as far as a pixel of height comes to along it,
// and a fragment passes wherever the terrain is no nearer than that. Its
// position on the screen does not change. It writes no depth, so that
// everything drawn after it, the aircraft, the landmarks, the lights, is
// tested against the terrain as it was before there was pavement.
//
// The window is in the vertex's clip depth, and a fragment with none of
// the pixel covered adds nothing through the blend: no depth written from
// a fragment and no `discard`, either of which turns off a tiled GPU's
// hidden surface removal for the draw. On an M1 Pro from Palo Alto's
// runway at 3024 by 1724 they cost 121 ms a frame of the pavement's 138.
//
// Before the terrain the same triangles are drawn for their depth alone
// where they cover whole pixels (`DEPTH_ONLY`, `render::Draw::
// PavementDepth`), at their own surface, not brought nearer: the terrain
// at or below the pavement is then not shaded at all, where it was shaded
// and covered; a coarser level of it standing above the pavement is, and
// the pavement is drawn over it through its window as before.
//
// An edge covers the share of the pixel a box filter says, from four
// distances each vertex carries to the lines that bound it; vertices on
// an edge are pushed out by a pixel's footprint so that the blur is
// drawn (`landmark::paving`, "Edges and paint").
//
// Where a pixel's footprint along the view is long against the
// outline's sides, several sides fall within one pixel and the cover
// worked out from each alone is wrong: strips far off a low eye drew as
// blocks. There an airport's far mesh draws its far field instead
// (`landmark_paving::far_field`): how much of each texel of a grid over
// the airport's plan is paved, light, white and yellow, read with the
// pixel's footprint, anisotropically, so that its cover is the mean
// under the pixel. The far mesh lies under all of it, the grass between
// strips filled; its own outline is a texel or two past the pavement's.
// `far_share` says how much the far mesh draws; a chunk of a level is
// not drawn wherever the far mesh draws all of it.

struct Chunk {
    // xyz: the chunk's origin relative to the camera. w: how far its
    // level may lie below the finest ground, m.
    offset: vec4f,
    // Where a point of the chunk's tile is in the tile of roads bound
    // with it, as `Tile` in terrain.wgsl.
    road_place: vec4f,
    road_metres: vec4f,
    // The land's place, as `Tile` in terrain.wgsl: unused here.
    land: vec4f,
    // How `grid` changes with a metre of ECEF, east and north of the
    // tile: a vertex pushed out takes its place in the tile with it, so
    // that what is worked out from how the place changes from pixel to
    // pixel (the texture's footprint) is right in
    // the blur too.
    grid_east: vec4f,
    grid_north: vec4f,
    // The airport's far field: its plan's origin relative to the camera
    // and the texel, m; east and the grid's west; north and its south;
    // its width and height in texels. z: 1 on a far mesh, and on a
    // chunk of a level whose airport's far mesh is drawn too. w: 1 where
    // there is a field.
    field_origin: vec4f,
    field_east: vec4f,
    field_north: vec4f,
    field_size: vec4f,
}

@group(1) @binding(0) var<uniform> chunk: Chunk;
// The far field, where a terrain tile's surface is bound (render::gpu,
// `PavedField`), and the tiles' surfaces' sampler: filtered between
// levels, and anisotropic.
@group(1) @binding(5) var far_field: texture_2d<f32>;
@group(1) @binding(6) var far_sampler: sampler;

// The kind of a far mesh's vertices: `landmark_paving::far_field::FAR_KIND`.
const FAR_KIND = 5u;

// How light asphalt and concrete are, and what a far field's full `light`
// is: `landmark::pavement::albedo` and `Tone::MOST`.
const ASPHALT_TONE = 0.12;
const CONCRETE_TONE = 0.30;
const TONE_MOST = 0.5;

// The shortest sides of an outline the hand-over is made for, m: those
// the fit leaves are 10 m and longer (`landmark_paving::LONG_RUN`), a
// few shorter between them. Per side cover holds while a pixel's
// footprint along the view is within four of them, and is all gone by
// eight.
const FAR_SIDE = 5.0;

// Minimum width of a painted stripe that the mesh can resolve across the view, in metres.
// Threshold stripes and gaps are 5.75 ft wide (AC 150/5340-1M, paragraph 2.5.5). See `landmark::aerodrome::threshold_stripes`.
const FAR_ACROSS = 1.7526;

// The illuminance at which street lights are on: terrain.wgsl's.
const ROADWAY_SWITCH = 16.1459;

// The pixels of height the terrain drawn may stand above the finest
// ground: `scene::FLAT_ENOUGH`, which its quarters' strides are chosen
// by, and a pixel more for the levels above the finest, whose samples
// are four pixels apart where they are drawn and which, on an
// airport's graded ground, are within a fraction of a pixel of it
// (`assets/airports:kpao_paving_test`, "within the window").
const WINDOW_PIXELS = 2.0;

// How far above itself the pavement is drawn for its depth, in pixels of
// height and in metres.
const OVER_PIXELS = 0.1;
const OVER_METRES = 0.005;

// The most the window brings a point towards the camera, as a share of
// its distance: where the line of sight grazes the ground, a pixel of
// height is a long way along it.
const WINDOW_MOST = 0.25;

// What the paint writes where it covers a whole pixel, as the scene's
// target stores light, with `PAINT_COVER`: small, so that what the
// target holds is all but in proportion to the cover; with `PAINT_BLACK`
// too, nothing, for the same picture without the paint to take away.
#if PAINT_BLACK
const PAINT_COVER_STORED = 0.0;
#else
const PAINT_COVER_STORED = 0.015625;
#endif

// How many pixels an edge's vertices are pushed out by, across the edge
// on the screen: the blur reaches half a pixel beyond the edge along the
// pixel's sides, and up to half again along its diagonal, and a pixel
// whose middle is in the blur must have all its samples covered, or the
// edge is faded twice, by its cover and by the samples.
const PUSH_PIXELS = 1.0;

// How far down a skirt reaches, in pixels of height
// (`render::pavement::Chunk::indices`): as far as two levels side by side
// may differ. The coarser is drawn where its tolerance is a pixel at most
// (`landmark::index::Entry::level`); its height is wrong by half of that,
// and the finer's by a quarter as much. No farther, or it would cover the
// grass beyond a narrow strip of pavement.
const SKIRT_PIXELS = 0.625;

// The most a push may be, in pixels' footprints on the ground straight
// ahead: a side seen nearly end on needs a long one to move a pixel
// across it.
const PUSH_MOST = 64.0;

struct VsIn {
    @location(0) position: vec3f,
    @location(1) grid: vec2f,
    @location(2) normal: vec4f,
    @location(3) push: vec4f,
    @location(4) slopes: vec4f,
    @location(5) edges: vec4f,
    // x: what it is (`landmark::pavement::kind`), y: the footprint at
    // which it is gone, 0 for never, z: how far it may be pushed, m,
    // w: 1 where the pavement is inside either pair of lines.
    @location(6) extra: vec4f,
}

struct VsOut {
    @builtin(position) clip: vec4f,
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) distance: f32,
    @location(3) sun: vec3f,
    @location(4) moon: vec3f,
    @location(5) sky: vec3f,
    @location(6) added: vec3f,
    @location(7) through: vec3f,
    @location(8) grid: vec2f,
    @location(9) edges: vec4f,
    @location(10) @interpolate(flat) kind: u32,
    @location(11) fade: f32,
    @location(12) @interpolate(flat) either: f32,
    // Where it is in the far field, 0 to 1 east and north.
    @location(13) field: vec2f,
}

fn up_at(position: vec3f) -> vec3f {
    return normalize(position + frame.up.xyz * frame.sphere.x);
}

// A pixel's angle, rad: the square root of its solid angle.
fn pixel_angle() -> f32 {
    return sqrt(frame.viewport.z);
}

@vertex
fn vs(in: VsIn) -> VsOut {
    var position = in.position + chunk.offset.xyz;
    let distance = max(length(position), 1e-3);
    let ray = position / distance;
    // The foot of a skirt.
    if in.extra.z < 0.0 {
        position -= up_at(position) * SKIRT_PIXELS * pixel_angle() * distance;
    }
    // Pushed out by a pixel's footprint on the ground along the push.
    let push = in.push.xyz * 2.0;
    var edges = in.edges;
    var grid = in.grid;
    let reach = length(push);
    if reach > 0.0 {
        // How many pixels a metre of push moves the vertex across the
        // side it is pushed from, on the screen: the push and the side's
        // direction on the ground, each projected, a step of a hundredth
        // of the distance along each.
        let step = 0.01 * distance;
        let tangent = normalize(cross(up_at(position), push / reach));
        let here = frame.view_proj * vec4f(position, 1.0);
        let pushed = frame.view_proj * vec4f(position + push * step, 1.0);
        let along = frame.view_proj * vec4f(position + tangent * step, 1.0);
        let half_viewport = 0.5 * frame.viewport.xy;
        let s0 = here.xy / here.w;
        let dp = (pushed.xy / pushed.w - s0) * half_viewport / step;
        let dt = (along.xy / along.w - s0) * half_viewport / step;
        let across = abs(dp.x * dt.y - dp.y * dt.x) / max(length(dt), 1e-9);
        let most = PUSH_MOST * pixel_angle() * distance;
        var by = min(PUSH_PIXELS / max(across, 1e-9), most);
        // Behind the camera, or at it, the projection says nothing: a
        // pixel's footprint on the ground along the push instead.
        if min(here.w, min(pushed.w, along.w)) <= 0.0 {
            let ahead = dot(push / reach, ray);
            by = PUSH_PIXELS * pixel_angle() * distance / sqrt(max(1.0 - ahead * ahead, 0.0025));
        }
        by = min(by, in.extra.z);
        position += push * by;
        edges += in.slopes * 2.0 * by;
        grid += vec2f(dot(push, chunk.grid_east.xyz), dot(push, chunk.grid_north.xyz)) * by;
    }
    var clip = frame.view_proj * vec4f(position, 1.0);
#if DEPTH_ONLY
    // Its own surface's depth, a little nearer: what the terrain is
    // tested against, and what is drawn after it, as the terrain's would
    // be. The finest level is the terrain's own surface, and at its very
    // depth the rounding would leave half the terrain to be shaded.
    clip.z *= window(position, OVER_PIXELS, OVER_METRES);
#else
    clip.z *= window(position, WINDOW_PIXELS, chunk.offset.w);
#endif
    let up = up_at(position);
    let light = lighting_at(position, 0.0, up);
    let ndc = clip.xy / max(abs(clip.w), 1e-6);
    let pixel = (vec2f(ndc.x, -ndc.y) * 0.5 + 0.5) * frame.viewport.xy;
    let haze = haze(ray, distance);
    let plan = position - chunk.field_origin.xyz;
    let field = (vec2f(dot(plan, chunk.field_east.xyz), dot(plan, chunk.field_north.xyz)) - vec2f(chunk.field_east.w, chunk.field_north.w))
        / (max(chunk.field_origin.w, 1e-3) * max(chunk.field_size.xy, vec2f(1.0)));
    return VsOut(
        clip,
        position,
        in.normal.xyz,
        clip.w,
        light.sun,
        light.moon,
        light.sky,
        haze.added,
        haze.transmittance,
        grid,
        edges,
        u32(in.extra.x + 0.5),
        in.extra.y,
        in.extra.w,
        field,
    );
}

// How much of the pavement the far mesh draws, from the pixel's
// footprint on the ground, `dx` and `dy`: none while the footprint along
// the view is within four of the shortest sides (`FAR_SIDE`), all of it
// from eight; and none while the footprint across it is under half the
// narrowest paint (`FAR_ACROSS`), all from the whole of it, which is
// more than half a texel: what a pixel resolves across the view, a
// stripe or an edge, is drawn by the mesh, as it is. On a runway, its
// far end is a long way along the view and a short way across it, and
// the mesh draws it and its threshold's stripes.
fn far_share(dx: vec3f, dy: vec3f, up: vec3f) -> f32 {
    let gx = dx - up * dot(dx, up);
    let gy = dy - up * dot(dy, up);
    // The footprint's axes: the square roots of the eigenvalues of
    // its Gram matrix.
    let a = dot(gx, gx);
    let b = dot(gx, gy);
    let c = dot(gy, gy);
    let mid = 0.5 * (a + c);
    let spread = sqrt(max(0.25 * (a - c) * (a - c) + b * b, 0.0));
    let along = sqrt(mid + spread);
    let across = sqrt(max(mid - spread, 0.0));
    return smoothstep(4.0 * FAR_SIDE, 8.0 * FAR_SIDE, along) * smoothstep(0.5 * FAR_ACROSS, FAR_ACROSS, across);
}

// How much of the pixel is inside a line, from the distance to it and
// how fast that changes across the pixel: a box filter's share.
fn inside(distance: f32) -> f32 {
    let across = fwidth(distance) + 1e-6;
    return clamp(0.5 + distance / across, 0.0, 1.0);
}

// What a fragment of pavement writes: the scene's, and the depth its
// test is made with (`window`).
struct PavementOut {
    @location(0) color: vec4f,
    @location(1) distance: vec4f,
}

// The window: how much nearer the camera a point is taken to be, as the
// factor its reversed depth is multiplied by, the distance over the
// distance less as far as the pixels of height, and the level's own
// depth below the finest ground, come to along the line of sight, held
// to a quarter of the distance. Each corner its own, behind the camera
// too, so that a triangle under the camera is brought nearer as a whole
// and its depth between the corners is no farther than the ground.
fn window(position: vec3f, pixels: f32, metres: f32) -> f32 {
    let distance = max(length(position), 1e-3);
    let grazing = max(abs(dot(position / distance, up_at(position))), 1e-4);
    let height = pixels * pixel_angle() * distance + metres;
    let nearer = min(height / grazing, WINDOW_MOST * distance);
    // Reversed depth is the near plane's distance over the view depth.
    return distance / (distance - nearer);
}

@fragment
fn fs(in: VsOut) -> PavementOut {
    // Derivatives first, before any branching.
    let s = vec4f(inside(in.edges.x), inside(in.edges.y), inside(in.edges.z), inside(in.edges.w));
    let position_dx = dpdx(in.position);
    let position_dy = dpdy(in.position);
    let road_at = in.grid * chunk.road_place.xy + chunk.road_place.zw;
    let road_dx = dpdx(road_at);
    let road_dy = dpdy(road_at);
    let footprint = sqrt(length(position_dx) * length(position_dy));
    let field_dx = dpdx(in.field);
    let field_dy = dpdy(in.field);
    let far = in.kind == FAR_KIND;
    // How much the far mesh draws here: on a far mesh, its share; on a
    // chunk of a level, whether it draws all.
    let handed = select(0.0, far_share(position_dx, position_dy, up_at(in.position)), chunk.field_size.z > 0.5);
    // The far field under the pixel: paved, how light, white and yellow.
    var texel = vec4f(0.0);
    if chunk.field_size.w > 0.5 && (handed > 0.0 || !far) {
        texel = textureSampleGrad(far_field, far_sampler, in.field, field_dx, field_dy);
    }

    // The share of the pixel covered: across the two pairs of lines,
    // each pair exact across a strip narrower than the pixel.
    let across_first = max(s.x + s.z - 1.0, 0.0);
    let across_second = max(s.y + s.w - 1.0, 0.0);
    var cover = across_first * across_second;
    // At a corner where the outline turns in, inside either.
    if in.either > 0.5 {
        cover = across_first + across_second - across_first * across_second;
    }
    // What the next level leaves out fades as the pixel grows to it.
    if in.fade > 0.0 {
        cover *= 1.0 - smoothstep(0.5 * in.fade, in.fade, footprint);
    }
    // The far mesh: its outline's cover, which holds all the field's,
    // times how much of the pixel the field paves, by how much it draws
    // here. Over a level's chunk, which it is drawn after: where it draws
    // some, it lies over that chunk's pavement, whole; where all, the
    // chunk draws nothing.
    if far {
        cover *= texel.x * handed;
    } else if handed >= 1.0 {
        cover = 0.0;
    }
    let painted = select(0.0, (texel.z + texel.w) / max(texel.x, 1e-3), far);
#if DEPTH_ONLY
    // Before the terrain, the depth of what covers its pixels whole, and
    // nothing else (`render::Draw::PavementDepth`): the terrain under it
    // is not shaded. A cheap fragment, the only one of the pavement's
    // that discards.
    if cover < 1.0 {
        discard;
    }
    return PavementOut(vec4f(0.0), vec4f(0.0));
#else
    // Its paint left out, for a survey (`render::Tuning`).
    if tuned(TUNED_PAVEMENT_NO_PAINT) && in.kind >= 2u && !far {
        cover = 0.0;
    }
#if COUNT
    // Counted as drawn where it covers some of the pixel, as before: the
    // counting pass adds what is drawn and is not the picture.
    if cover <= 0.0 {
        discard;
    }
#else
    // An uncovered pixel contributes zero to both blend targets.
    if cover <= 0.0 {
        return PavementOut(vec4f(0.0), vec4f(0.0));
    }
#endif

    let up = up_at(in.position);
    let to_eye = normalize(-in.position);
    let normal = normalize(in.normal);
    // Shaded a flat lit colour, for a survey to time what the shading
    // costs (`render::Tuning::pavement_flat`): its cover, haze and
    // window as ever.
    if tuned(TUNED_PAVEMENT_FLAT) {
        let flat = vec3f(0.09) * dot(in.sun, vec3f(0.2126, 0.7152, 0.0722)) / PI;
        var plain = fs_out_own(flat * in.through + in.added, vec3f(0.0), vec3f(0.0), in.distance);
        plain.color = vec4f(plain.color.rgb * cover, cover);
        plain.distance = vec4f(plain.distance.xyz * cover, cover);
        return PavementOut(plain.color, plain.distance);
    }
    // Shadows reduce direct sunlight only. Skip shadow lookups where no sunlight reaches the surface.
    var sunlit = 1.0;
    if !NIGHT_ONLY && any(in.sun > vec3f(0.0)) {
        // Less work where no landmark's shadow lies, or none softer than its
        // map's own edges (`render::shadow::Shadows`).
#if CLEAR
        let landmarks = 1.0;
#else
#if SHARP
        let landmarks = landmark_shadow_of(in.position, normal, 0.0, 0.0, false);
#else
        let landmarks = landmark_shadow(in.position, normal, 0.0, 0.0);
#endif
#endif
        sunlit = terrain_shadow(in.position, 0.0) * aircraft_shadow(in.position) * landmarks
        * cloud_shadow(in.position, 0.0);
    }
    let light = lighting_of(in.sun, in.moon, in.sky, up);
    let night = !DAY_ONLY && (NIGHT_ONLY || 0.5 * dot(in.sky, vec3f(0.2126, 0.7152, 0.0722)) < ROADWAY_SWITCH);

    // The surface: asphalt or concrete, laid out on the tile of roads'
    // metres as the roads' shader laid it out, or paint over it.
    let road_metres = vec2f(mix(chunk.road_metres.x, chunk.road_metres.y, road_at.y / 256.0), chunk.road_metres.z);
    let at = noise_at3(frame.noise_cell.xyz, frame.noise_frac.xyz, in.position / 4096.0);
    let texture_footprint = vec2f(length(road_dx * road_metres), length(road_dy * road_metres));
    // As light as the survey has it here, or as its kind is.
    let paved = max(texel.x, 1e-3);
    let tone = select(select(ASPHALT_TONE, CONCRETE_TONE, in.kind == 1u), texel.y / paved * TONE_MOST, texel.x > 0.02);
    let concrete = tone > sqrt(ASPHALT_TONE * CONCRETE_TONE);
    var surface = material_surface(select(MATERIAL_ROAD, MATERIAL_CONCRETE, concrete), road_at * road_metres, texture_footprint, at, at, 0.0, vec4f(0.0));
    surface.color *= tone / select(ASPHALT_TONE, CONCRETE_TONE, concrete);
    if far {
        // The paint over it by its share, as worn as far off it is not
        // seen to be.
        if !tuned(TUNED_PAVEMENT_NO_PAINT) {
            let white = min(texel.z / paved, 1.0);
            let yellow = min(texel.w / paved, 1.0 - white);
            surface.color = surface.color * (1.0 - white - yellow) + road_paint_colour(0u) * white + road_paint_colour(1u) * yellow;
        }
    } else if in.kind > 1u {
        // Paint wears off in patches a few decimetres across, down to
        // three quarters of what was laid, over what it is laid on.
        // The wear is in the paint's colour, not its cover, so that
        // where marks overlap the paint is worn as one coat, as the
        // roads' shader has it.
        let worn = 1.0 - 0.25 * material_noise(at, 14u) * material_visible(0.25, sqrt(texture_footprint.x * texture_footprint.y));
        surface.color = surface.color * (1.0 - worn) + road_paint_colour(in.kind - 2u) * worn;
    }

    var own = spot_ground(surface, normal, to_eye, in.position);
    var colour = lit(surface, light, normal, to_eye, up, sunlit) + own;
    var unmeant = vec3f(0.0);
    if night {
        // The land's light seen as points, from the tile of roads it lies
        // on, as the terrain has it: the survey's pavement has car parks in
        // it. Without the street lights, of which a service road over an
        // apron has none.
        // By the pixel's footprint on the level ground along the line of
        // sight, whatever way the triangle here lies: seen at a slant, a
        // degree of its slope is a fifth of the footprint, and a point's
        // light would change with the level of detail drawn.
        let steep = dot(in.position, up);
        let slide = select(in.position / steep, vec3f(0.0), abs(steep) < 1e-3 * length(in.position));
        let off = vec2f(dot(position_dx, up), dot(position_dy, up));
        let level_dx = position_dx - slide * off.x;
        let level_dy = position_dy - slide * off.y;
        let longest = max(length(level_dx), length(level_dy));
        colour += surface.color / PI * flood_ground_over(in.position, position_dx, position_dy);
        if road_land_lit(road_at, longest, road_metres.y) {
            let shed = road_land_light(road_at, longest, road_metres.y, 0.0, length(in.position), true, windows_on(dot(in.sky, vec3f(0.2126, 0.7152, 0.0722))));
            let land = vec3f(shed.y, shed.yz);
            let points = land_points(at, up, level_dx, level_dy, land);
            colour += points / PI;
            unmeant = (points - land_mean(land)) / PI;
        }
    }
    var out = fs_out_own(colour * in.through + in.added, own * in.through, unmeant * in.through, in.distance);
#if COUNT
#else
    // Blended over what is there with its alpha premultiplied, as the
    // landmarks are (`render::gpu`, `OVER`).
    out.color = vec4f(out.color.rgb * cover, cover);
    out.distance = vec4f(out.distance.xyz * cover, cover);
#endif
#if PAINT_COVER
    // How much of each pixel the paint covers, for a test to read back
    // (`Renderer::show_paint_cover`): the pavement black, the paint a
    // sixty-fourth of what the target stores, both blended by their
    // cover as ever, so that the pixel holds the paint's cover, samples
    // and all, times that.
    let paint = select(select(0.0, 1.0, in.kind >= 2u), min(painted, 1.0), far);
    out.color = vec4f(vec3f(PAINT_COVER_STORED * paint * cover), cover);
#endif
    return PavementOut(out.color, out.distance);
#endif
}

#if UNDER
// Where the pavement is drawn over the terrain, blended, in the
// depth-first hybrid scene's "scene under" pass (`render::gpu::
// Draw::PavementUnflag`): what the solid pass writes there is not the
// terrain's alone, so the pixel is not left out of it (`Draw::ThinMask`).
@fragment
fn fs_under() -> @location(0) vec4f {
    return vec4f(0.0);
}
#endif
