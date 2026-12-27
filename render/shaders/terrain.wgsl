// The ground: terrain tiles as meshes, coloured by the land's reflectance
// (README, "The land's colour"), with the roads on it and an airport's pavement and
// its paint over those (roads.wgsl), and the shadows of the hills, of
// the aircraft and of the landmarks; and, drawn as the shore (`SHORE`),
// water (water.wgsl). Open water has a draw of its own (water_pass.wgsl).

struct Tile {
    // The tile's origin relative to the camera.
    offset: vec4f,
    // Where a point of this tile is in the tile of roads bound with it,
    // which may be a tile above this one: both count 0 to 256 east and
    // north, and the roads' place is this one's times xy plus zw.
    road_place: vec4f,
    // The length of a unit of the roads' tile, m: east at its southern
    // edge, east at its northern edge, and north.
    road_metres: vec4f,
    // Where a point of this tile has its land's colour, which may be
    // that of a tile above it, in texels of the waves' tiles: its place
    // (0 to 256 east and north) times x plus yz, in layer w
    // (`render::gpu::LandAtlas`).
    land: vec4f,
}

@group(1) @binding(0) var<uniform> tile: Tile;
// The tile's surface at every sample of its grid, whatever stride it
// is drawn at (`render::gpu::surface_levels`), with mipmaps: xyz the
// normal, w the fraction of water, or below 0 the ground's cover
// (`land`).
@group(1) @binding(5) var tile_surface: texture_2d<f32>;
@group(1) @binding(6) var surface_sampler: sampler;


// The illuminance on a vertical surface facing the northern sky below
// which street lights are on, lx: `lights::fixture::ROADWAY_SWITCH`.
const ROADWAY_SWITCH = 16.1459;

// Samples along a tile's side: `render::terrain::GRID`.
const TILE_GRID = 257u;

struct VsIn {
    // Which vertex of the tile: `render::terrain` has the order.
    @builtin(vertex_index) index: u32,
    // Relative to the tile's origin.
    @location(0) position: vec3f,
    // xyz: the surface normal. w: the fraction of water, 0 to 1. The
    // fragment reads both from the tile's surface (`tile_surface`).
    @location(1) normal_water: vec4f,
    // Height above sea level, m.
    @location(2) height: f32,
}

struct VsOut {
    // The same in the land's, the open water's and the shore's draws
    // (`Draw::OpenWater`, `Draw::Shore`), whose triangles meet at shared
    // edges: no pinholes between them.
    @builtin(position) @invariant clip: vec4f,
    // Relative to the camera.
    @location(0) position: vec3f,
    @location(2) height: f32,
    @location(4) distance: f32,
    // The light here, as `lighting` gives it, an apron's floodlights with
    // the sky's (`flood_ground`), and the haze between here
    // and the camera. Both change over kilometres, not over a pixel, and
    // are worked out at the vertices; open water's triangles are larger
    // and its shader looks the haze up again (water_pass.wgsl).
    @location(5) sun: vec3f,
    @location(6) moon: vec3f,
    @location(7) sky: vec3f,
    @location(8) added: vec3f,
    @location(9) through: vec3f,
    // Where this is in the tile: east and north, 0 to 256.
    @location(10) grid: vec2f,
    // The illuminance on a vertical surface facing the northern sky, lx:
    // half the sky's on level ground, what street lights switch at
    // (`ROADWAY_SWITCH`). A value of its own, so that the fragment does
    // not read the sky's light before the vehicles, whose loops would
    // then hold it.
    @location(11) switch_light: f32,
}

// Where a vertex is in its tile, from its number: the grid in rows from
// the south, then the skirts, which hang under the southern, northern,
// western and eastern edges and under the middle row and column
// (`render::terrain::skirt_vertex`).
fn grid_of(index: u32) -> vec2f {
    let cells = TILE_GRID * TILE_GRID;
    if index < cells {
        return vec2f(f32(index % TILE_GRID), f32(index / TILE_GRID));
    }
    let n = f32((index - cells) % TILE_GRID);
    let last = f32(TILE_GRID - 1u);
    switch (index - cells) / TILE_GRID {
        case 0u: { return vec2f(n, 0.0); }
        case 1u: { return vec2f(n, last); }
        case 2u: { return vec2f(0.0, n); }
        case 3u: { return vec2f(last, n); }
        case 4u: { return vec2f(n, 0.5 * last); }
        default: { return vec2f(0.5 * last, n); }
    }
}

// Up, at a point relative to the camera: away from the centre of the
// earth, which is straight down from the camera.
fn up_at(position: vec3f) -> vec3f {
    return normalize(position + frame.up.xyz * frame.sphere.x);
}

// The terrain's depth alone (`render::gpu::Draw::TerrainDepth`), from the
// position `vs` has, and `AHEAD` of the distance farther than it: at a
// kilometre 24 cm. So each surface, drawn after it, is nearer than its own
// depth here by far more than a depth is rounded by, and the surfaces hide
// each other as they do without it, the first of two at one depth included.
// In the shader, not by the pipeline's depth bias: with that, on Apple's
// GPU, the terrain was hidden by its own depth at the horizon.
const AHEAD = 1.0 / 4096.0;

struct DepthOut {
    @builtin(position) @invariant clip: vec4f,
}

@vertex
fn vs_depth(in: VsIn) -> DepthOut {
    var clip = frame.view_proj * vec4f(in.position + tile.offset.xyz, 1.0);
    // The depth is the near plane's distance over the point's.
    clip.z *= 1.0 - AHEAD;
    return DepthOut(clip);
}

@fragment
fn fs_depth() -> FsOut {
    return FsOut(vec4f(0.0), vec4f(0.0));
}

@vertex
fn vs(in: VsIn) -> VsOut {
    let position = in.position + tile.offset.xyz;
    let clip = frame.view_proj * vec4f(position, 1.0);
    let light = lighting_at(position, in.height, up_at(position));
    let ndc = clip.xy / max(abs(clip.w), 1e-6);
    let pixel = (vec2f(ndc.x, -ndc.y) * 0.5 + 0.5) * frame.viewport.xy;
    let haze = haze(normalize(position), length(position));
    let switch_light = 0.5 * dot(light.sky, vec3f(0.2126, 0.7152, 0.0722));
    // The floodlights of an apron, with the sky's light: from above too,
    // and as wide as the vertices are close, so none of it is a fragment's
    // work.
    var above = light.sky;
    if switch_light < ROADWAY_SWITCH {
        above += flood_ground(position);
    }
    return VsOut(
        clip,
        position,
        in.height,
        clip.w,
        light.sun,
        light.moon,
        above,
        haze.added,
        haze.transmittance,
        grid_of(in.index),
        switch_light,
    );
}

// Values from 0 to 1 at the four corners of a cell of whole-number
// coordinates, (0, 0), (1, 0), (0, 1) and (1, 1) from it: an integer
// hash, Chris Wellons's "lowbias32" (2018,
// https://nullprogram.com/blog/2018/07/31/), of the coordinates mixed by
// multiplying them with odd constants. A corner has the same value
// whichever of its four cells it is worked out for, on any GPU. A hash in
// floating point does not: it turns the smallest difference in rounding
// into a different value, and a compiler may round the same expression
// differently where it is inlined. Under NVIDIA's Vulkan driver the
// floating-point hash gave a corner different values in different cells,
// and the ground a seam along every cell's edge.
fn corners(cell: vec2f) -> vec4f {
    let c = bitcast<vec2u>(vec2i(cell));
    let x = vec4u(c.x, c.x + 1u, c.x, c.x + 1u);
    let y = vec4u(c.y, c.y, c.y + 1u, c.y + 1u);
    var h = (x * 0x9e3779b1u) ^ (y * 0x85ebca77u);
    h = (h ^ (h >> vec4u(16u))) * 0x7feb352du;
    h = (h ^ (h >> vec4u(15u))) * 0x846ca68bu;
    h = h ^ (h >> vec4u(16u));
    // The top 24 bits, which a float holds exactly.
    return vec4f(h >> vec4u(8u)) / 16777216.0;
}

fn noise(p: vec2f) -> f32 {
    let h = corners(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(h.x, h.y, u.x), mix(h.z, h.w, u.x), u.y);
}

// How much of a pattern with the given feature size survives at this
// pixel footprint; fades detail out before it can alias.
fn visible(feature: f32, footprint: f32) -> f32 {
    return 1.0 - smoothstep(0.3 * feature, 1.2 * feature, footprint);
}

// 1 inside [lo, hi], with edges softened over one pixel footprint.
fn band(x: f32, lo: f32, hi: f32, footprint: f32) -> f32 {
    let soft = 0.5 * footprint + 1e-4;
    return smoothstep(lo - soft, lo + soft, x) * (1.0 - smoothstep(hi - soft, hi + soft, x));
}

// The covers' reflectances: `ground_ramp` (//ground) has them and the
// scale they are on.
const COVER_GARDEN = vec3f(0.058, 0.078, 0.036);
const COVER_ASPHALT = vec3f(0.118, 0.115, 0.109);
const COVER_CONCRETE = vec3f(0.28, 0.27, 0.25);

// How far apart the lumps of a closed wood are, m. ESTIMATE.
const CROWN: f32 = 14.0;

// The land's reflectance here: its tile of the land's colour, one
// filtered read between its points (500 m apart at the finest), mottled
// at three scales so that there is texture at every altitude. The tiles
// are held in cells of the layers after the waves' in their tiles'
// array (render::gpu, `LandAtlas`), each value as 2√r - 1
// (`land::encode_snorm`).
// The place in the tile is rounded to the 1/256 texel that a filter reads
// to, before the cell's is added: the sum is then exact, and the colour
// is the same in whichever cell the tile is. Where a triangle covers a part
// of a pixel and not its middle, the place there can be outside the tile, by
// many samples far off: it is held to the tile, or the colour would be from
// the cell beside it, of a tile that may be anywhere.
// What people have put over the land is laid on that before the mottling:
// `cover`, the last value of the tile's surface, is 0 for none, or above,
// where there is water, and runs down to -1, a garden at a third of the
// way, asphalt at two and concrete at the end.
fn land(grid: vec2f, g: vec2f, grain: f32, cover: f32) -> vec3f {
    let texel = round(clamp(grid, vec2f(0.0), vec2f(256.0)) * tile.land.x * 256.0) / 256.0 + tile.land.yz;
    let root = 0.5 * textureSampleLevel(wave_tiles, wave_sampler, texel / 256.0, i32(tile.land.w), 0.0).rgb + 0.5;
    let at = -3.0 * cover;
    let paved = saturate(at - 1.0);
    let color = mix(mix(mix(root * root, COVER_GARDEN, saturate(at)), COVER_ASPHALT, paved), COVER_CONCRETE, saturate(at - 2.0));
    if tuned(TUNED_NO_MOTTLE) {
        return color;
    }
    // Each scale is worked out only where some of it is left: seen from
    // the air, most pixels are too large for the finest.
    var mottle = 0.0;
    if grain < 1.2 * 90.0 {
        mottle = 0.4 * (noise(g / 90.0) - 0.5) * visible(90.0, grain);
    }
    if grain < 1.2 * 6.0 {
        mottle += 0.35 * (noise(g / 6.0) - 0.5) * visible(6.0, grain);
        if grain < 1.2 * 0.4 {
            mottle += 0.35 * (noise(g * 2.5) - 0.5) * visible(0.4, grain);
        }
    }
    // A closed wood, whose own trees are drawn only near (`thin.rs`), is
    // dark and green: it has lumps as wide as crowns, light on the sun's
    // side, and as light between the trees as they are. ESTIMATE.
    let wood = saturate(vec3f(3.4 - 68.0 * color.g, 180.0 * (color.g - color.r), 1.0 - at));
    let woods = wood.x * wood.y * wood.z;
    if woods > 0.0 && grain < 1.2 * CROWN {
        // `noise`, and how it slopes, from one read of its corners.
        let p = g / CROWN;
        let h = corners(floor(p));
        let f = fract(p);
        let u = f * f * (3.0 - 2.0 * f);
        let sides = mix(h.xz, h.yw, u.x);
        let step = f - f * f;
        let slope = step * vec2f(mix(h.y - h.x, h.w - h.z, u.y), sides.y - sides.x);
        let sunward = slope.x * frame.ground_east.xyz + slope.y * frame.ground_north.xyz;
        mottle += woods * visible(CROWN, grain) * (0.5 * mix(sides.x, sides.y, u.y) - 0.25 - 2.5 * dot(sunward, frame.sun_dir.xyz));
    }
    // Soil and gardens are mottled. Asphalt and concrete are laid even.
    return color * (1.0 + 0.35 * woods) * (1.0 + mottle - mottle * paved);
}

@fragment
fn fs(in: VsOut) -> FsOut {
    // Derivatives are taken where every fragment of a quad runs: here,
    // and after the vehicles (`road_vehicles`).
    // Where this is in the tile of roads, and how that changes across
    // the pixel.
    let road_at = in.grid * tile.road_place.xy + tile.road_place.zw;
    let road_dx = dpdx(road_at);
    let road_dy = dpdy(road_at);
#if SHORE
    // The water at the tile's own samples, between whichever vertices it
    // is drawn with, which decides where the land is worked out.
    let water = textureSample(tile_surface, surface_sampler, (in.grid + 0.5) / f32(TILE_GRID)).w;
#endif

    // Shaded down to a flat colour (`Tuning::terrain_flat`), its haze
    // still on it: what the terrain's own shading costs.
#if TERRAIN_FLAT
    let flat = vec3f(0.08, 0.12, 0.05) * dot(in.sun, vec3f(0.2126, 0.7152, 0.0722)) / PI;
    return fs_out_own(flat * in.through + in.added, vec3f(0.0), vec3f(0.0), in.distance);
#else

    // Street lights and the land's other light come on as the light
    // fails, at the illuminance their photocells switch at on a surface
    // facing the northern sky: half the sky's on level ground
    // (`lights::fixture::ROADWAY_SWITCH`).
    let night = !DAY_ONLY && (NIGHT_ONLY || in.switch_light < ROADWAY_SWITCH);
#if SHORE
    // How much of the pixel is water. The land is worked out only where
    // some of it is land, and the water only where some is water: on a
    // shore drawn with large triangles, much of what this draw shades
    // is all one or all the other.
    let wet = smoothstep(0.35, 0.65, water);
    let dry = wet < 1.0;
#else
    let dry = true;
#endif
    // The cell of roads the fragment walks, and their vehicles, first:
    // here the shader holds few other values (`road_vehicles`).
    let road_metres = vec2f(mix(tile.road_metres.x, tile.road_metres.y, road_at.y / 256.0), tile.road_metres.z);
    var road_cell_at = 0u;
    var vehicles = Traffic(vec4f(0.0), 0.0);
    if dry {
        road_cell_at = road_walk(road_at, road_dx, road_dy, road_metres);
        vehicles = road_vehicles(road_cell_at, road_at, road_dx, road_dy, road_metres, night, in.position);
    }

    // Here, after the vehicles, which work out their own
    // (`traffic_ground`).
    let up = up_at(in.position);
    let sun = frame.sun_dir.xyz;
    let to_eye = normalize(-in.position);

    // The rest of what depends on the pixel's neighbours, here and not
    // before the vehicles, whose loops would hold it.
    // Where this is on the ground, east and north of the pattern origin.
    let offset = vec2f(dot(in.position, frame.ground_east.xyz), dot(in.position, frame.ground_north.xyz));
    let g = frame.ground_camera.zw + offset;
    let grain = sqrt(fwidth(g.x) * fwidth(g.y));
    let position_dx = dpdx(in.position);
    let position_dy = dpdy(in.position);
    // The pixel's size on the ground, the mean of its two sides, which
    // the waves are drawn as fine as.
    let footprint = sqrt(length(position_dx) * length(position_dy));
    // The normal and the water at the tile's own samples, between
    // whichever vertices it is drawn with.
    let surface_at = textureSample(tile_surface, surface_sampler, (in.grid + 0.5) / f32(TILE_GRID));
#if LIVE_PROBE
    // One more value held to the end (`Tuning::live_probe`): from a
    // texture, so not worked out again where it is used.
    let probe = surface_at.w;
#endif
    let normal = normalize(surface_at.xyz);
    // Shadows reduce direct sunlight only. Skip shadow lookups where no sunlight reaches the surface.
    var sunlit = 1.0;
    if !NIGHT_ONLY && any(in.sun > vec3f(0.0)) {
        sunlit = terrain_shadow(in.position, 0.0) * aircraft_shadow(in.position) * landmark_shadow(in.position, normal, 0.0, 0.0)
        * cloud_shadow(in.position, in.height);
    }

    let light = lighting_of(in.sun, in.moon, in.sky, up);

    // The moon casts no shadow.
    let illuminance = light.sun * max(dot(normal, sun), 0.0) * sunlit
        + light.moon * max(dot(normal, frame.moon_dir.xyz), 0.0) + ambient(light, normal, up);
    // What the meter takes apart is kept apart too (`fs_out_own`): the
    // aircraft's own landing and taxi lights' share, and below, the
    // land's points less their mean.
    var own = vec3f(0.0);
    var ground = vec3f(0.0);
    var unmeant = vec3f(0.0);
    if dry {
        // Land is matt.
        let albedo = land(in.grid, g, grain, surface_at.w);
#if SPOT_ONCE
        // The roads found first, and the aircraft's lights on the land and
        // on a road there worked out together (`spot_ground_twice`).
        let on = roads(road_at, road_dx, road_dy, road_metres, noise_at3(frame.noise_cell.xyz, frame.noise_frac.xyz, in.position / 4096.0), night, in.switch_light, in.position, road_cell_at, vehicles);
        var road_spot = vec3f(0.0);
        if on.road.cover > 0.0 && !tuned(TUNED_ROADS_MATT) {
            let both = spot_ground_twice(Surface(albedo, 0.0, 1.0, 0.04), on.road.surface, normal, to_eye, in.position);
            own = both.a;
            road_spot = both.b;
        } else {
            own = spot_ground(Surface(albedo, 0.0, 1.0, 0.04), normal, to_eye, in.position);
        }
        ground = albedo / PI * illuminance + own;
#else
        own = spot_ground(Surface(albedo, 0.0, 1.0, 0.04), normal, to_eye, in.position);
        ground = albedo / PI * illuminance + own;

        // The roads on it, by how much of the pixel they cover.
        let on = roads(road_at, road_dx, road_dy, road_metres, noise_at3(frame.noise_cell.xyz, frame.noise_frac.xyz, in.position / 4096.0), night, in.switch_light, in.position, road_cell_at, vehicles);
#endif
        var reflectance = albedo;
        if on.road.cover > 0.0 && tuned(TUNED_ROADS_MATT) {
            // Found, and shaded as the ground is in their colour
            // (`Tuning::roads_matt`): what their own shading costs.
            ground = mix(ground, on.road.surface.color / PI * illuminance, on.road.cover);
            reflectance = mix(albedo, on.road.surface.color, on.road.cover);
        } else if on.road.cover > 0.0 {
#if SPOT_ONCE
            let spot = road_spot;
#else
            let spot = spot_ground(on.road.surface, normal, to_eye, in.position);
#endif
            // The vehicles' shadows take the sun's direct light.
            ground = mix(ground, lit(on.road.surface, light, normal, to_eye, up, sunlit * (1.0 - on.traffic_shadow)) + spot, on.road.cover);
            own = mix(own, spot, on.road.cover);
            reflectance = mix(albedo, on.road.surface.color, on.road.cover);
        }
        // The street lights' pools on whatever is there, taken as matt, and
        // the light seen as points (`Ground::land`), in the lights' colours:
        // none by day.
        if !DAY_ONLY {
            let land_at = noise_at3(frame.noise_cell.xyz, frame.noise_frac.xyz, in.position / 4096.0);
            let land = land_points(land_at, up, position_dx, position_dy, on.land);
            ground += reflectance / PI * on.street * road_styles.light_colours[0].rgb + land / PI;
            // The vehicles' lamps.
            ground += on.traffic;
            // The meter reads the land's light at its mean, as a meter's
            // cell does, not where its sparse points happen to fall on its
            // grid: a turn of the view by a pixel would otherwise change
            // which lights it sees.
            unmeant = (land - land_mean(on.land)) / PI;
        }
    }

#if SHORE
    // Water is level on average, and its waves mirror the sky, the sun
    // and the moon. Shaded only where there is some.
    var surface = ground;
    if wet > 0.0 && tuned(TUNED_WATER_FLAT) {
        // The water a flat colour, lit as the ground is (`Tuning::water_flat`).
        surface = mix(ground, vec3f(0.02, 0.04, 0.06) / PI * illuminance, wet);
        own *= 1.0 - wet;
        unmeant *= 1.0 - wet;
    } else if wet > 0.0 {
        surface = mix(ground, water_surface(in.position, in.height, sunlit, footprint, in.sun, in.moon, in.sky), wet);
        own *= 1.0 - wet;
        unmeant *= 1.0 - wet;
    }
#else
    // Land alone. Water is drawn by draws of its own: where it is all
    // water, by its own shader (water_pass.wgsl), and the shore, part
    // land and part water, by this one with the water's in it (`SHORE`,
    // `Draw::Shore`). The water's shader here would hold every fragment
    // of land to the registers it needs.
    let surface = ground;
#endif

    // Aerial perspective: the air between scatters light in and takes
    // some of the ground's out. With `HAZE_TRUTH` (`haze-truth=on`),
    // marched here and not read from the table at the vertices.
#if HAZE_TRUTH
    let haze = along(normalize(in.position), length(in.position), 32u, false);
#else
    let haze = Haze(in.added, in.through);
#endif
    var out = fs_out_own(surface * haze.transmittance + haze.added, own * haze.transmittance, unmeant * haze.transmittance, in.distance);
#if WET_ALPHA
    // The hybrid scene's solid pass: how much of the pixel is water, for
    // its edges' pass to find the shore by (hybrid.wgsl, `EDGES`).
#if SHORE
    out.color.a = wet;
#else
    out.color.a = 0.0;
#endif
#endif
#if LIVE_PROBE
    // Never on: bit 30 of the tuning is not set.
    out.color.r += select(0.0, probe, tuned(30u));
#endif
    return out;
#endif
}

#if UNDER
// The depth-first hybrid scene's "scene under" pass (`render::gpu::
// depth_first`, `Draw::LandUnder`, `OpenUnder`, `ShoreUnder`): the
// terrain's depth, the same position as `vs`'s, which `@invariant` keeps
// to the last bit; and what the solid pass writes here that its edges'
// pass reads, worked out as `fs` works it out: log2 of the distance as
// `distance_out` writes it, and the water's share as `WET_ALPHA` does,
// none on land, all on open water, the shore's from the tile's surface.
// 1 in `.b`: the solid surface here is the terrain's.
struct UnderOut {
    @builtin(position) @invariant clip: vec4f,
    @location(4) distance: f32,
    @location(10) grid: vec2f,
}

@vertex
fn vs_under(in: VsIn) -> UnderOut {
    let position = in.position + tile.offset.xyz;
    let clip = frame.view_proj * vec4f(position, 1.0);
    return UnderOut(clip, clip.w, grid_of(in.index));
}

@fragment
fn fs_under(in: UnderOut) -> @location(0) vec4f {
#if UNDER_SHORE
    let surface_at = textureSample(tile_surface, surface_sampler, (in.grid + 0.5) / f32(TILE_GRID));
    let water = smoothstep(0.35, 0.65, surface_at.w);
#else
#if UNDER_OPEN
    let water = 1.0;
#else
    let water = 0.0;
#endif
#endif
    return vec4f(log2(max(in.distance, 1e-3)), water, 1.0, 1.0);
}
#endif
