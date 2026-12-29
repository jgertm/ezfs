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

// How far a roadway head's light reaches, m: what it falls on beyond is
// left out.
const LAMP_REACH = 80.0;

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

#if BILLBOARD_ART
const BILLBOARD_FACE = 77u; // landmark/billboard/main.rs
@group(1) @binding(1) var billboard_art: texture_2d<f32>;
@group(1) @binding(2) var billboard_sampler: sampler;
#endif

// A tunnel's lighting (landmark/tunnel/README.md). By day, the share of
// the horizontal daylight outside that lights the inside: the k-ratio of
// a threshold zone, 0.05 to 0.1 in CIE 88:2004, its highest taken for
// speeds beyond the guide's. At night, lx: 10 cd/m² on a surface of
// reflectance 0.3, the guide's brightest interior zone. A lamp's face
// is that light's luminance on a white surface times a gain, a choice:
// bright enough to read as a lamp, and dim enough at night that the
// meter's cap on the brightest 2% (`NIGHT_HIGHLIGHT`, metering.rs)
// leaves the walls in sight.
const TUNNEL_K = 0.1;
const TUNNEL_NIGHT = 105.0;
const TUNNEL_LAMP_GAIN = 8.0;

// The share of a hospital's windows lit at night: the overnight lighting
// fraction of the nurse floors and corridors of the DOE prototype
// hospital, 0.5 from 16:00 to 08:00 every day (NREL openstudio-standards,
// ashrae_90_1.schedules.json, "Hospital BLDG_LIGHT_NURSEFLR234_SCH" and
// "Hospital BLDG_LIGHT_CORRIDOR_SCH"). The prototype large office has
// 0.05 overnight. The fraction is of the lighting's full power, so it is
// the share of windows lit at full light. Each lit window shows a ward at
// its general light, 100 lx, as bright as a lit home's of the regional
// layer about it (`OVERNIGHT`), in their 3,000 K white
// (`landmark_window`, building::rules::WARD_LUMINANCE, `BUILDING_WARM`).
const HOSPITAL_LIT = 0.5;
// An airport's halls, open all night, against a ward (WARD_LUMINANCE):
// arrival and departure halls have 200 lx and a ward 100 (EN 12464-1,
// 8.1.1, https://www.ageta.lt/app/webroot/files/uploads/filemanager/File/info/EN_12464-1.pdf).
// One hall is behind all the glass of the first storey: all of it is lit.
// The storeys above are offices and lounges, at an office's 500 lx, with the
// large office's overnight share of them lit (see HOSPITAL_LIT).
const HALL_LIGHT = 2.0;
const HALL_OFFICES = 5.0;
// How a hall's light varies behind its glass: how many bays wide a room or
// a gate's waiting area is, how much more or less light one has than the
// mean, and a bay than its room, and how much more the top of the glass has
// than its foot, where the ceiling's lamps are behind it: choices.
const HALL_ROOM = 5.0;
const HALL_ROOMS = 0.45;
const HALL_BAYS = 0.15;
const HALL_CEILING = 0.7;
// A lit window of a placed landmark, cd/m² in linear sRGB: representative.
const LANDMARK_WINDOW = vec3f(12.0, 9.5, 7.0);

// Ordinary buildings (`building::mesh`, render/src/bridges.rs): their
// walls and roofs of the albedo their part carries, by kind and look
// (`building::rules::albedo`), with windows in bands on the walls.
//
// Windows' spacing along a wall, m: a choice.
const BUILDING_BAY = 3.0;
// The share of a building's windows lit at night: a choice. The light
// a lit window sends out is the part's `window`, worked out with it.
const BUILDING_LIT = 0.35;
// How much of a storey and of a bay is window is the wall's
// (`building::look::Wall`, the part's `lines.w`), by day and by night.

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

// How much of a window is lit, by its `hash`: `share` of all windows are,
// and `most` of those, each going out over a quarter of the way.
fn building_lit(hash: u32, share: f32, most: f32) -> f32 {
    let rank = f32(hash >> 8u) / 16777216.0 / max(share, 1e-6);
    return select(0.0, clamp(5.0 * most - 4.0 * rank, 0.0, 1.0), rank < 1.0);
}

// The light of one octave's points at a fragment, per unit of a lit
// window's luminance. `to_pixels` takes an offset on the wall, m, into
// pixels; `area` is the pixel's on the wall, m².
fn building_octave(texture: vec2f, size: vec2f, octave: u32, look: u32, pane: f32, to_pixels: mat2x2f, area: f32, share: f32, most: f32) -> f32 {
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
                weight = building_lit(hash, share, most);
            } else {
                let h = (vec3f(vec3u(hash & 255u, (hash >> 8u) & 255u, hash >> 16u)) + 0.5) / vec3f(256.0, 256.0, 65536.0);
                middle = (vec2f(n) + h.xy) * cell;
                weight = most * windows * share * -log(h.z);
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

// A wall's lit windows as points of light, per unit of a lit window's
// luminance: a window in each cell of `size`, `pane` m² of glass in each, `most` of
// them lit (`building_lit`),
// `jacobian` the texture's change from pixel to pixel. The points are of
// the octave whose cells are two pixels across.
fn building_points(texture: vec2f, jacobian: mat2x2f, size: vec2f, look: u32, pane: f32, share: f32, most: f32) -> f32 {
    let mean = most * share * pane / (size.x * size.y);
    let det = determinant(jacobian);
    let area = abs(det);
    if area < 1e-8 {
        return mean;
    }
    let to_pixels = mat2x2f(vec2f(jacobian[1][1], -jacobian[0][1]), vec2f(-jacobian[1][0], jacobian[0][0])) * (1.0 / det);
    let w = max(building_across(jacobian, size), 0.0);
    if w >= f32(BUILDING_OCTAVES) + 1.0 {
        return mean;
    }
    let coarse = u32(floor(w));
    let f = w - floor(w);
    var points = 0.0;
    if coarse <= BUILDING_OCTAVES {
        points += (1.0 - f) * building_octave(texture, size, coarse, look, pane, to_pixels, area, share, most);
    }
    if f > 0.0 {
        points += f * select(mean, building_octave(texture, size, coarse + 1u, look, pane, to_pixels, area, share, most), coarse < BUILDING_OCTAVES);
    }
    return points;
}

// The octave whose cells are two pixels across: 0 where the cells of
// `size` are, along the pixel's longer side.
fn building_across(jacobian: mat2x2f, size: vec2f) -> f32 {
    return log2(2.0 * max(length(jacobian[0] / size), length(jacobian[1] / size)));
}

// A wall's window light, per unit of a lit window's luminance, as panes
// near and as points far: `resolved` is the panes' (`pane * share`).
fn building_windows(resolved: f32, texture: vec2f, jacobian: mat2x2f, size: vec2f, look: u32, pane: f32, share: f32) -> f32 {
    // Between the panes and the points, both, for the cells from four
    // pixels across to two.
    let far = clamp(building_across(jacobian, size) + 1.0, 0.0, 1.0);
    if far <= 0.0 {
        return resolved;
    }
    return mix(resolved, building_points(texture, jacobian, size, look, pane, share, 1.0), far);
}

#if BATCH
struct BuildingLook {
    surface: Surface,
    // What its lit windows send out at night, cd/m², averaged over the
    // pixel.
    glow: vec3f,
}

// What a building's part says of it (`render::bridges::Building::words`).
struct BuildingPart {
    kind: u32,
    wall: vec3f,
    roof: vec3f,
    // 0 punched, 1 strip, 2 curtain, 3 panel (`building::look::Form`).
    form: u32,
    storefront: bool,
    pitched: bool,
    arcade: bool,
    across: f32,
    along: f32,
    storey: f32,
}

// A colour of a part's word: 255ths, red lowest.
fn building_rgb(w: u32) -> vec3f {
    return vec3f(f32(w & 255u), f32((w >> 8u) & 255u), f32((w >> 16u) & 255u)) / 255.0;
}

fn building_part(part: BridgePart) -> BuildingPart {
    let w = part.lines.w;
    return BuildingPart(
        min(max(w & 15u, 1u) - 1u, 6u),
        building_rgb(part.lines.x),
        building_rgb(part.lines.y),
        (part.lines.x >> 24u) & 3u,
        ((part.lines.x >> 26u) & 1u) == 1u,
        ((part.lines.x >> 27u) & 1u) == 1u,
        ((part.lines.x >> 28u) & 1u) == 1u,
        f32((w >> 4u) & 255u) / 255.0,
        f32((w >> 12u) & 255u) / 255.0,
        max(f32(w >> 20u) / 10.0, 2.5),
    );
}

// A curtain wall's mullions and spandrels: anodised aluminium. ESTIMATE.
const BUILDING_MULLION = vec3f(0.40, 0.41, 0.42);
// What lies on a level roof, along the building's walls. Plant: units of a
// few metres in cells of 12 m, two cells in five, grey metal, each casting
// a shadow down the sunlight that stays in its cell. Rows of skylights on a
// shed's or a store's (`building::look::skylights`), which show bright on
// a grey roof and dark on a white one. A roof is laid and mended in
// strips, each as light as its age. ESTIMATE, all.
const BUILDING_PLANT_CELL = 12.0;
const BUILDING_PLANT_SHARE = 0.4;
const BUILDING_PLANT_MEAN = BUILDING_PLANT_SHARE * 3.5 * 2.5 / 144.0;
const BUILDING_PLANT = vec3f(0.46, 0.47, 0.48);
const BUILDING_SKYLIGHTS = vec2f(12.0, 10.0);
const BUILDING_SKYLIGHT = vec2f(3.0, 1.5);
const BUILDING_SKYLIGHT_MEAN = 3.0 * 1.5 / (12.0 * 10.0);
const BUILDING_SKYLIGHT_BRIGHT = vec3f(0.58, 0.60, 0.61);
const BUILDING_SKYLIGHT_DARK = vec3f(0.30, 0.32, 0.34);
const BUILDING_STRIP = 21.0;

// A point's place on the ground in metres east and north, within 65 km:
// for things laid out on a roof, from the noise's lattice, whose cells
// are 4,096 m.
fn building_plan(at: NoiseAt3) -> vec2f {
    let w = (vec3f(at.cell & vec3i(15)) + at.frac) * 4096.0;
    return vec2f(dot(w, frame.field_east.xyz), dot(w, frame.field_north.xyz));
}

// How much of a pixel `footprint` metres wide at `p` lies inside the box
// from `lo` to `hi`: a box filter each way.
fn building_box(p: vec2f, lo: vec2f, hi: vec2f, footprint: f32) -> f32 {
    return material_cover(p.x, lo.x, hi.x, footprint) * material_cover(p.y, lo.y, hi.y, footprint);
}

// A skylight's colour in a roof.
fn building_skylight(roof: vec3f) -> vec3f {
    return select(BUILDING_SKYLIGHT_BRIGHT, BUILDING_SKYLIGHT_DARK, roof.y > 0.5);
}

// The plant on a level roof at `p`, metres along and across the building:
// how much of the pixel is a unit and how much its shadow, which falls
// `sun` along the roof.
fn building_plant(p: vec2f, footprint: f32, sun: vec2f) -> vec2f {
    let cell = floor(p / BUILDING_PLANT_CELL);
    let h = noise_hash2(NOISE_BUILDING_MATERIALS, vec2u(vec2i(cell) + vec2i(1 << 20)));
    if f32(h & 255u) / 256.0 >= BUILDING_PLANT_SHARE {
        return vec2f(0.0);
    }
    let size = vec2f(2.0 + 3.0 * f32((h >> 8u) & 15u) / 15.0, 1.5 + 2.0 * f32((h >> 12u) & 15u) / 15.0);
    let lo = 3.0 + vec2f(f32((h >> 16u) & 255u), f32(h >> 24u)) / 255.0 * (BUILDING_PLANT_CELL - 6.0 - size);
    let q = p - cell * BUILDING_PLANT_CELL;
    let unit = building_box(q, lo, lo + size, footprint);
    let shade = building_box(q, lo - sun, lo + size - sun, footprint);
    return vec2f(unit, max(shade - unit, 0.0));
}

// `roof`: whether the face is turned up rather than out, and `flat`
// whether it is level. `jacobian` is how `texture` changes from pixel to
// pixel, `grain` the pixel's size on the face, m, and `on` how many of the windows lit at night are
// (`windows_on`).
// A building's look with nothing finer than its faces: what
// `building_look` comes to where its pattern is finer than a pixel. A
// roof its colour, a level one's plant at its mean share; a wall its
// colour, a shed's joints at their mean, its glass at its share of the
// wall, tinted and smooth as the panes are. Its windows' light at night
// is `building_glow`'s, as with all its detail. The houses past a few
// pixels are drawn with it alone
// (`Draw::BuildingsCheap`), and nearer it is what their detail fades to
// (`house_detail`).
fn building_mean(tag: u32, roof_face: bool, flat: bool) -> BuildingLook {
    let part = bridge_parts[tag];
    let b = building_part(part);
    if roof_face {
        var roof = b.roof;
        if flat && !b.pitched && part.fade.y > 16.0 * 6.0 {
            if (part.lines.y >> 29u) == 1u {
                roof = mix(roof, building_skylight(roof), BUILDING_SKYLIGHT_MEAN);
            }
            roof = mix(roof, BUILDING_PLANT, BUILDING_PLANT_MEAN);
        }
        return BuildingLook(Surface(roof, 0.0, 0.9, 0.04), vec3f(0.0));
    }
    var wall_color = select(b.wall, BUILDING_MULLION, b.form == 2u);
    if b.form == 3u && b.along > 0.0 {
        wall_color *= 1.0 - 0.5 * 0.15 / 7.5;
    }
    let pane = select(b.across * b.along, 0.0, b.along <= 0.0);
    let tint = select(vec3f(0.03, 0.035, 0.04), b.wall, b.form == 2u);
    return BuildingLook(Surface(mix(wall_color, tint, pane), 0.0, mix(0.85, 0.05, pane), 0.04), vec3f(0.0));
}

// What a building's mean colour, `own`, is multiplied by, so that it has
// its block's where the page swaps the two, and its own nearer
// (`Renderer::ease_buildings`): a district does not change colour in one
// picture.
fn building_ease(tag: u32, roof_face: bool, own: vec3f) -> vec3f {
    let word = bridge_parts[tag].lines.z >> 15u;
    let share = landmark_eased(tag).x;
    if share <= 0.0 || word == 0u {
        return vec3f(1.0);
    }
    // As `app::buildings::look` and `building_mean` have it.
    let vary = 1.0 + 0.1 * (2.0 * f32((word >> 10u) & 15u) / 15.0 - 1.0);
    var block = LOOK_ROOFS[(word >> 6u) & 15u] * vary;
    if !roof_face {
        let wall = LOOK_WALLS[(word & 63u) - 1u];
        let glass = LOOK_GLASS[(word & 63u) - 1u];
        block = select(mix(wall * vary, vec3f(0.03, 0.035, 0.04), glass), mix(BUILDING_MULLION, wall, -glass), glass < 0.0);
    }
    return mix(vec3f(1.0), block / max(own, vec3f(0.01)), share);
}

// How much of a building's detail is drawn, where a pixel is `pixel` m
// across: all of a building thicker than a house (`render::HOUSE_THICKNESS`);
// of a house, all where a house (`render::HOUSE`) is `HOUSE_DETAIL`
// pixels thick, none where it is `HOUSE_CHEAP`, where a cell of houses
// is drawn with `building_mean` alone.
const HOUSE_THICKNESS = 8.0;
const HOUSE = 5.0;
const HOUSE_DETAIL = 6.0;
const HOUSE_CHEAP = 4.0;
fn house_detail(tag: u32, pixel: f32) -> f32 {
    if bridge_parts[tag].fade.x / 8.0 > HOUSE_THICKNESS || tuned(TUNED_HOUSES_FULL) {
        return 1.0;
    }
    return smoothstep(HOUSE_CHEAP, HOUSE_DETAIL, HOUSE / pixel);
}

fn building_look(tag: u32, roof_face: bool, flat: bool, texture: vec2f, footprint: vec2f, jacobian: mat2x2f, grain: f32, on: f32, at: NoiseAt3, up: vec3f, detail: f32, distance: f32, world: BuildingWorld) -> BuildingLook {
    let mean = building_mean(tag, roof_face, flat);
    let ease = building_ease(tag, roof_face, mean.surface.color);
    if detail <= 0.0 {
        return BuildingLook(Surface(mean.surface.color * ease, 0.0, mean.surface.roughness, 0.04), building_glow(tag, roof_face, texture, footprint, jacobian, on, distance, world));
    }
    let full = building_detail(tag, roof_face, flat, texture, footprint, jacobian, grain, on, at, up, distance, world);
    return BuildingLook(Surface(mix(mean.surface.color, full.surface.color, detail) * ease, 0.0, mix(mean.surface.roughness, full.surface.roughness, detail), 0.04), full.glow);
}

// How much of a pixel lies in an arch of a ground-floor arcade: one to a
// bay, round-headed, deep in shade. Its mean where a pixel spans a bay.
// ESTIMATE, from photographs of Stanford's Main Quad.
const BUILDING_ARCH = 1.05;
const BUILDING_ARCH_SPRING = 2.1;
fn building_arch(texture: vec2f, footprint: vec2f) -> f32 {
    let across = abs(fract(texture.y / BUILDING_BAY) - 0.5) * BUILDING_BAY;
    let edge = length(vec2f(across, max(texture.x - BUILDING_ARCH_SPRING, 0.0))) - BUILDING_ARCH;
    let pixel = max(footprint.x, footprint.y);
    let mean = 0.5;
    return mix(mean, clamp(0.5 - edge / max(pixel, 0.01), 0.0, 1.0), material_visible(BUILDING_BAY, pixel));
}

fn building_detail(tag: u32, roof_face: bool, flat: bool, texture: vec2f, footprint: vec2f, jacobian: mat2x2f, grain: f32, on: f32, at: NoiseAt3, up: vec3f, distance: f32, world: BuildingWorld) -> BuildingLook {
    let part = bridge_parts[tag];
    let b = building_part(part);
    let look = part.fade.z;
    // Mottling 2 m across, or the stains of a large level roof, 8 m across,
    // where a pixel can show it.
    let large = roof_face && flat && !b.pitched && part.fade.y > 16.0 * 6.0;
    let shown = material_visible(select(2.0, 8.0, large), grain);
    var mottle = 0.0;
    if shown > 0.0 {
        mottle = 0.5 * (material_noise(at, select(11u, 9u, large)) - 0.5) * shown;
    }
    if roof_face {
        var roof = b.roof * (1.0 + select(0.3, 0.5, large) * mottle);
        // What lies on the level roof of a building at least 6 m thick, as
        // shading only, gone into its mean where a pixel cannot show it.
        if large {
            let turn = f32((part.lines.y >> 24u) & 31u) * (0.5 * PI / 32.0);
            let axis = vec2f(cos(turn), sin(turn));
            let plan = building_plan(at);
            let p = vec2f(dot(plan, axis), dot(plan, vec2f(-axis.y, axis.x)));
            let strip = noise_hash2(NOISE_BUILDING_MATERIALS, vec2u(u32(i32(floor(p.x / BUILDING_STRIP)) + (1 << 20)), u32(look * 65536.0)));
            roof *= 0.82 + 0.36 * f32(strip >> 24u) / 255.0;
            if (part.lines.y >> 29u) == 1u {
                let glass = material_cover_repeating(p.x, BUILDING_SKYLIGHT.x, BUILDING_SKYLIGHTS.x, grain) * material_cover_repeating(p.y, BUILDING_SKYLIGHT.y, BUILDING_SKYLIGHTS.y, grain);
                roof = mix(roof, building_skylight(b.roof), glass);
            }
            var plant = vec2f(BUILDING_PLANT_MEAN, 0.0);
            let fade = material_visible(3.0, grain);
            if fade > 0.0 {
                let sun = frame.sun_dir.xyz;
                let level = vec2f(dot(sun, frame.field_east.xyz), dot(sun, frame.field_north.xyz));
                let fall = clamp(1.5 * vec2f(dot(level, axis), dot(level, vec2f(-axis.y, axis.x))) / max(dot(sun, up), 0.05), vec2f(-3.0), vec2f(3.0));
                plant = mix(plant, building_plant(p, grain, fall), fade);
            }
            roof = mix(roof, BUILDING_PLANT, plant.x) * (1.0 - 0.6 * plant.y);
        }
        return BuildingLook(Surface(roof, 0.0, 0.9, 0.04), vec3f(0.0));
    }
    var across = b.across;
    var along = b.along;
    // A shop's ground floor: glass most of its storey, by day.
    let ground = b.storefront && texture.x < 1.3 * b.storey;
    if ground {
        across = 0.85;
        along = 0.75;
    }
    var wall_color = b.wall;
    if b.form == 2u {
        wall_color = BUILDING_MULLION;
    }
    // A shed's panels: a metal one's ribs a metre apart as light and
    // shade, a tilt-up wall's joints every 7.5 m.
    if b.form == 3u {
        if b.along <= 0.0 {
            let rib = (material_cover_repeating(texture.y, 0.5, 1.0, footprint.y) - 0.5) * 0.16 * material_visible(1.0, footprint.y);
            wall_color *= 1.0 + rib;
        } else {
            wall_color *= 1.0 - 0.5 * material_cover_repeating(texture.y, 0.15, 7.5, footprint.y);
        }
    }
    let wall = Surface(wall_color * (1.0 + 0.3 * mottle), 0.0, 0.85, 0.04);
    // Windows: a box-filtered grid of panes, the storeys' from the foot
    // up and the bays' round the walls.
    let u = material_cover_repeating(texture.y - 0.5 * (1.0 - across) * BUILDING_BAY, across * BUILDING_BAY, BUILDING_BAY, footprint.y);
    let v = material_cover_repeating(texture.x - 0.5 * (1.0 - along) * b.storey, along * b.storey, b.storey, footprint.x);
    let pane = select(u * v, 0.0, texture.x < 0.0 || along <= 0.0);
    if b.arcade && texture.x < b.storey && texture.x >= 0.0 {
        let open = building_arch(texture, footprint);
        return BuildingLook(Surface(wall.color * (1.0 - 0.85 * open), 0.0, 0.85, 0.04), building_glow(tag, roof_face, texture, footprint, jacobian, on, distance, world));
    }
    // Glass: tinted, smooth, mirroring the sky (`lit`, `surroundings`); a
    // curtain wall's its own tint.
    let tint = select(vec3f(0.03, 0.035, 0.04), b.wall, b.form == 2u);
    let surface = Surface(mix(wall.color, tint, pane), 0.0, mix(wall.roughness, 0.05, pane), 0.04);
    return BuildingLook(surface, building_glow(tag, roof_face, texture, footprint, jacobian, on, distance, world));
}

// A place on a wall in cells that are the world's, not the building's:
// its height, and the axis of the earth that the wall goes along most.
// The points that a wall's windows are from far off lie in these cells, so
// that a building and the block that it is part of at the next level have
// the same ones.
struct BuildingWorld {
    texture: vec2f,
    jacobian: mat2x2f,
    key: u32,
}

// A cell's sides, m: up the wall, and along the earth's axis, which is a
// whole part of the noise's lattice and about a bay along a wall that
// stands at a slant to it.
const BUILDING_POINT = vec2f(3.0, 2.56);

fn building_world(position: vec3f, up: vec3f, normal: vec3f, texture: vec2f) -> BuildingWorld {
    let at = noise_at3(frame.noise_cell.xyz, frame.noise_frac.xyz, position / 4096.0);
    let p = (vec3f(at.cell & vec3i(15)) + at.frac) * 4096.0;
    let dx = dpdx(position);
    let dy = dpdy(position);
    let hx = dpdx(texture.x);
    let hy = dpdy(texture.x);
    let t = abs(cross(up, normal));
    var axis = 0u;
    if t.y > t.x && t.y >= t.z {
        axis = 1u;
    } else if t.z > t.x {
        axis = 2u;
    }
    // Walls one behind another have their own.
    let beside = u32(p[select(0u, 2u, axis == 0u)] / 64.0);
    return BuildingWorld(vec2f(texture.x, p[axis]), mat2x2f(vec2f(hx, dx[axis]), vec2f(hy, dy[axis])), beside * 4u + axis);
}

// A wall's lit windows at night, cd/m² as the pixel averages them: its
// panes where they are resolved and its lit ones as points of light where
// they are not (`building_windows`), `on` of those lit at night
// (`windows_on`); none by day, on a roof, or for a survey
// (`Tuning::no_windows`). The same whatever the wall's detail
// (`house_detail`), so that a town's lights are as they were.
fn building_glow(tag: u32, roof_face: bool, texture: vec2f, footprint: vec2f, jacobian: mat2x2f, on: f32, distance: f32, world: BuildingWorld) -> vec3f {
    if roof_face || on <= 0.0 || tuned(TUNED_NO_WINDOWS) {
        return vec3f(0.0);
    }
    let part = bridge_parts[tag];
    let b = building_part(part);
    let look = part.fade.z;
    // Which panes are lit, of the wall's own grid: by `noise` of the
    // building's look, the storey and the bay; where a pixel spans
    // several, their share.
    let cell = vec2u(vec2i(floor(vec2f(texture.x / b.storey, texture.y / BUILDING_BAY))) + vec2i(1 << 20));
    let seed = u32(look * 16777216.0);
    // Houses, flats, and what the map calls only a building, most of which
    // are homes (`building::Kind`; `paver::land` counts them so too).
    let home = b.kind <= 1u || b.kind == 6u;
    // The rest of its light is on the ground (roads.wgsl).
    var bright = select(buildings_near(distance), homes_near(distance) / OVERNIGHT, home);
    if bright <= 0.0 {
        return vec3f(0.0);
    }
    // A household's evening activity tapers after 22 by the sun, with a low
    // overnight floor and a gradual rise as people wake in the morning.
    var occupancy = select(1.0, residential_occupancy(), home);
    // The light too is its block's where the page swaps the two
    // (`building_ease`): the block's kind and glass, and its tile's scale.
    let eased = landmark_eased(tag);
    if eased.x > 0.0 {
        var there = bright * eased.y;
        let word = part.lines.z >> 15u;
        if word != 0u {
            let kind = word >> 14u;
            let homes = kind <= 1u || kind == 6u;
            there = select(buildings_near(distance), homes_near(distance) / OVERNIGHT, homes) * eased.y
                * LOOK_WINDOWS[kind] / max(LOOK_WINDOWS[b.kind], 1.0)
                * abs(LOOK_GLASS[(word & 63u) - 1u]) / max(b.across * b.along, 0.05);
            occupancy = mix(occupancy, select(1.0, residential_occupancy(), homes), eased.x);
        }
        bright = mix(bright, there, eased.x);
    }
    let share = on * BUILDING_LIT * occupancy;
    // The panes go out one by one as the points come on (below), so that as
    // many windows are lit at every distance.
    let size = vec2f(b.storey, BUILDING_BAY);
    let far = clamp(building_across(jacobian, size) + 1.5, 0.0, 1.0);
    let lit = building_lit(noise_hash3(NOISE_BUILDING_WINDOWS, vec3u(seed, cell)), share, 1.0 - far);
    // At night, the wall's own glass: a shop's ground floor is lit as the
    // storeys above, as the light the tile sends out is counted.
    let night_u = material_cover_repeating(texture.y - 0.5 * (1.0 - b.across) * BUILDING_BAY, b.across * BUILDING_BAY, BUILDING_BAY, footprint.y);
    let night_v = material_cover_repeating(texture.x - 0.5 * (1.0 - b.along) * b.storey, b.along * b.storey, b.storey, footprint.x);
    let night_pane = select(night_u * night_v, 0.0, texture.x < 0.0 || b.along <= 0.0);
    let resolved = night_pane * lit;
    let panes = b.across * BUILDING_BAY * b.along * b.storey;
    var windows = resolved;
    if far > 0.0 {
        let density = panes / (size.x * size.y);
        windows = resolved + building_points(world.texture, world.jacobian, BUILDING_POINT, world.key, density * BUILDING_POINT.x * BUILDING_POINT.y, share, far);
    }
    return bright * BUILDING_WARM * part.fade.w * windows;
}
#endif

struct VsOut {
    @builtin(position) clip: vec4f,
    // Relative to the camera.
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) texture: vec2f,
#if PLANTS
#else
    @location(3) @interpolate(flat) material: u32,
#endif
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
#if PLANTS
    // A plant's finish is its colour and roughness, the roughness below 0
    // on a far one (`HARD_PLANT`).
    @location(11) @interpolate(flat) base: vec4f,
#if DRY
    // How far towards the sun the crown without its bumps is, m: that casts
    // the shadow (foliage.rs), which else would fill each hollow.
    @location(12) lift: f32,
#endif
#else
#if PLACED
    // Where a plant's colour lies between its cool and its warm one, 0 to 1
    // (`leaves_tint`). The fragment reads the rest of its finish, so that
    // the vectors stay within `render::gpu::CULLED_VECTORS`.
    @location(11) @interpolate(flat) tint: f32,
#endif
#endif
}

#if FAR
// A plant lit at its corners: its light with the haze on it, how much of the
// pixel it covers, and its distance.
struct FarOut {
    @builtin(position) clip: vec4f,
    @location(0) seen: vec3f,
    @location(1) cover_distance: vec2f,
}
#endif

#if PLACED
// What a plant's colour is multiplied by, from cool to warm.
fn leaves_tint(tint: f32) -> vec3f {
    return mix(vec3f(.72, .82, .88), vec3f(1.38, 1.18, 1.03), tint);
}
#endif

// Up, at a point relative to the camera: away from the centre of the
// earth, which is straight down from the camera.
fn landmark_up(position: vec3f) -> vec3f {
    return normalize(position + frame.up.xyz * frame.sphere.x);
}

#if PLANTS
// A plant less than this many pixels wide has its shadows without the
// sun's penumbra: the search for it is most of what a fragment costs.
const HARD_PLANT = 16.0;
#if FAR
const PLANT_SOFT = false;
#else
const PLANT_SOFT = true;
#endif
// A tree's trunk has the finish of ballast (`render::gpu::TRUNK`): its
// colour and roughness in materials.wgsl.
const TRUNK = 5u;
// How many pixels across a crown is where the first of its bumps rises
// (`render::gpu::NEAR_PLANT`, foliage.rs). At twice that, they are whole.
const NEAR_PLANT = 32.0;
#endif

@vertex
#if PLACED
#if FAR
fn vs(raw: VsIn, p: Placement) -> FarOut {
#else
fn vs(raw: VsIn, p: Placement) -> VsOut {
#endif
#if BATCH
    // Placed landmarks of one prototype drawn together (`Draw::Placed`):
    // each instance names its landmark's slot among the arena's parts,
    // as landmark_shadow.wgsl's do.
    var in = placed_vertex(raw, p);
    if p.scale.x != 0.0 {
        in.material = (in.material & 255u) | (p.ordinal << 8u);
    }
#if PLANTS
#if DRY
    // The tree's middle, and what its leaves' colour is multiplied by.
    let stands = landmark_offset(in.material >> 8u) + p.translation + placed_rotate(p.rotation, vec3f(0.0, 0.0, 0.5 * p.scale.z));
    var mottled = 1.0;
    var lift = 0.0;
    if raw.texture.y == 1.0 {
        let grown = smoothstep(NEAR_PLANT, 2.0 * NEAR_PLANT, 2.0 * p.scale.x / (length(stands) * sqrt(frame.viewport.z)));
        in.position += grown * in.reach_right;
        lift = grown * max(-dot(in.reach_right, in.normal_light.xyz), 0.0) / max(dot(in.normal_light.xyz, frame.sun_dir.xyz), 0.3);
        in.normal_light = vec4f(mix(in.normal_light.xyz, normalize(placed_rotate(p.rotation, raw.reach_up / p.scale)), grown), in.normal_light.w);
        mottled = mix(1.0, raw.place.x, grown);
        in.reach_right = placed_rotate(p.rotation, vec3f(p.scale.x, 0.0, 0.0));
        in.reach_up = placed_rotate(p.rotation, vec3f(0.0, p.scale.y, 0.0));
        in.place = vec3f(0.0, 0.0, 0.5 * p.scale.z);
    }
#endif
#endif
#else
    let in = placed_vertex(raw, p);
#endif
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
    // A placed landmark does not fade with a road: its part in the
    // arena has no fade (`Draw::Placed`).
    var fade = 1.0;
#if BATCH
#if PLACED
#else
    fade = landmark_fade(tag, pixel / sqrt(max(level, 0.01)));
#endif
#else
    fade = landmark_fade(tag, pixel / sqrt(max(level, 0.01)));
#endif
    var cover = w.cover * fade;
#if BUILDING
    // Level 10 drops blocks no taller than its 38.4 m tolerance
    // (building::lod::LOW_LEFT_OUT). With buildings' SHARP = 1.5
    // it can replace children from 25.6 m/pixel. Ease low roofs into
    // the terrain before that switch, using the existing coverage
    // mask. Use screen pixel size, as the LOD traversal does, rather
    // than the grazing-angle ground footprint used by road decks:
    // the traversal's pixels, `viewport.w` (the buildings' detail)
    // times the picture's, so that the fade moves out with the
    // switch.
    // All low blocks finish fading; taper the effect on taller ones
    // to avoid a new boundary between houses and larger buildings.
    // The vertical reach includes the 4 m buried wall skirt
    // (building::mesh::SINK). Height, rather than plan thickness,
    // keeps a narrow tall building out of the suburb fade.
    let tall = 2.0 * in.place.z - 4.0;
    let low = 1.0 - smoothstep(38.4, 48.0, tall);
    cover *= 1.0 - low * low_gone(pixel);
#endif
    position += moved;
#if SOLID
    // The far buildings in the hybrid scene's solid pass, one sample a
    // pixel (`Draw::BuildingsSolid`): what covers too little of a pixel to
    // be drawn with four samples is not drawn, so that it hides nothing
    // behind it and sets no distance. Its corners are all put on its axis,
    // where it has no area. Not with a `discard`: an M1 Pro then drew far
    // buildings before each other differently in every frame.
    if cover < 1.0 / 16.0 {
        position = middle;
    }
#endif

#if PLACED
    let crown_material = in.material & 255u;
    if is_leaves(crown_material) {
        cover *= smoothstep(1.0, 2.0, 2.0 * p.scale.x / max(pixel, 1e-6));
    }
#endif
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
    let haze = haze(normalize(position), length(position));
    var texture = in.texture;
#if PLACED
    let finish = in.material & 255u;
    var record = finish_of(finish);
    // Stable across camera movement and LODs. Each root already carries
    // a seeded rotation; reuse it for modest warm/cool and value shifts.
    let tint = fract(p.rotation.z * 17.31);
#if PLANTS
    if is_leaves(finish) {
        record.color *= leaves_tint(tint);
    }
    if finish == TRUNK {
        record.color = vec3f(0.22, 0.20, 0.18);
        record.roughness = 0.95;
    }
#if DRY
    // How far off the tree's middle is: the same at each of its corners.
    texture = vec2f(max(dot(stands, frame.cam_forward.xyz), 1.0), mottled);
#endif
#else
    let coordinates = record.coordinates;
    if finish >= 19u && coordinates == TAPER {
        // A tapered face retains its window pitch along each horizontal
        // section. The ring stores its floor and the template its bays/m.
        texture.y *= in.place.x * length(in.reach_right);
    }
    if finish >= 19u && coordinates == CYLINDER {
        texture = vec2f(in.place.y * length(in.reach_up), in.texture.x * in.place.x);
    }
    let seating = coordinates == RAKE;
    if finish >= 19u && (seating || coordinates == METRIC) {
        // Finish coordinates in metres from the model origin. The same
        // plane continues across adjoining roof triangles and wall panels.
        let vertical = landmark_up(landmark_offset(tag));
        let east = normalize(cross(vec3f(0., 0., 1.), vertical) + vec3f(1e-10, 0., 0.));
        let n = in.normal_light.xyz;
        let tangent = normalize(cross(vertical, n) + 1e-7 * east);
        texture = vec2f(dot(in.position, vertical), dot(in.position, tangent));
        if seating {
            // Horizontal run across the rows from elevation and the surveyed
            // rake. Constant elevation contours follow the bowl around bends.
            let cosine = clamp(abs(dot(normalize(n), vertical)), 0.0, 1.0);
            texture.x *= cosine / sqrt(max(0.01, 1.0 - cosine * cosine));
        } else if abs(dot(n, vertical)) > 0.5 {
            texture = vec2f(dot(in.position, cross(vertical, east)), dot(in.position, east));
        }
    }
    if record.form == BAYS { texture /= record.detail.xy; }
#endif
#endif
    let out = VsOut(
        clip,
        position,
        in.normal_light.xyz,
        texture,
#if PLANTS
#else
        in.material,
#endif
        vec2f(cover, in.normal_light.w),
        light.sun,
        light.moon,
        light.sky,
        haze.added,
        haze.transmittance,
        half_thickness(in, -frame.sun_dir.xyz, normalize(cross(frame.sun_dir.xyz, frame.cam_up.xyz + vec3f(1e-6, 2e-6, 0.0)))),
#if PLANTS
        vec4f(record.color, select(record.roughness, -record.roughness, 2.0 * p.scale.x < HARD_PLANT * pixel)),
#if DRY
        lift,
#endif
#else
#if PLACED
        tint,
#endif
#endif
    );
#if FAR
    return FarOut(clip, plant_seen(out), vec2f(clamp(cover, 0.0, 1.0), dot(position, frame.cam_forward.xyz)));
#else
    return out;
#endif
}

#if PLANTS
// `lit` for leaves, whose finishes are all of roughness 0.95 or so: such a
// surface sends the sun and the moon back as a matt one does, with a sheen
// about a quarter of its reflectance head on, and mirrors no more of the
// sky than its light all round. Works out no highlight and reads no sky.
fn leaves_lit(surface: Surface, light: Lighting, normal: vec3f, to_eye: vec3f, up: vec3f, sunlit: f32) -> vec3f {
    let f0 = surface.f0;
    var shone = light.moon * max(dot(normal, frame.moon_dir.xyz), 0.0);
    if !NIGHT_ONLY {
        shone += light.sun * (sunlit * max(dot(normal, frame.sun_dir.xyz), 0.0));
    }
    let round = ambient(light, normal, up);
    let sheen = mirrored(vec3f(f0), surface.roughness, max(dot(normal, to_eye), 1e-4));
    return ((surface.color * (1.0 - f0) + 0.25 * f0) * shone + (surface.color + sheen) * round) / PI;
}

// The light of the trees and the low plants (`render::gpu::Draw::Plants`)
// at the camera: what `fs` draws of a finish with only a colour and a roughness, worked out alone.
fn plant_seen(in: VsOut) -> vec3f {
    let up = landmark_up(in.position);
    let normal = normalize(in.normal);
    let height = camera_radius() - ground_radius() + dot(in.position, frame.up.xyz);
#if DRY
    let surface = Surface(in.base.rgb * in.texture.y, 0.0, abs(in.base.w), 0.04);
    let shaded = in.position + in.lift * frame.sun_dir.xyz;
#else
    let surface = Surface(in.base.rgb, 0.0, abs(in.base.w), 0.04);
    let shaded = in.position;
#endif
    let sunlit = terrain_shadow_at(in.position) * aircraft_shadow(in.position + normal * 0.02)
        * landmark_shadow_of(shaded, normal, in.own, 1.0, PLANT_SOFT && in.base.w >= 0.0) * cloud_shadow(in.position, height);
    let light = lighting_of(in.sun, in.moon, in.sky * in.cover_light.y, up);
    let to_eye = normalize(-in.position);
    let luminance = leaves_lit(surface, light, normal, to_eye, up, sunlit) + spot_light(surface, normal, to_eye, in.position);
    return luminance * in.through + in.added;
}

#if FAR
@fragment
fn fs(in: FarOut) -> FsOut {
    let cover = in.cover_distance.x;
#if COUNT
    return FsOut(counted(), distance_out(in.cover_distance.y, vec3f(0.0), vec3f(0.0)));
#else
    return FsOut(vec4f(compressed(in.seen) * cover, cover), distance_out(in.cover_distance.y, in.seen, vec3f(0.0)));
#endif
}
#else
@fragment
fn fs(in: VsOut) -> FsOut {
#if COUNT
    return FsOut(counted(), distance_out(dot(in.position, frame.cam_forward.xyz), vec3f(0.0), vec3f(0.0)));
#else
    let seen = plant_seen(in);
#if DRY
    // The hybrid scene's solid pass (`Draw::PlantsLarge`): whole, and all of
    // a tree at the distance of its middle. A round crown recedes so fast at
    // its outline that the edges' pass would see no jump from it to the next.
    // On the water's side of that pass, for the edges against the ground.
    return FsOut(vec4f(compressed(seen), 1.0), distance_out(in.texture.x, seen, vec3f(0.0)));
#else
    let cover = clamp(in.cover_light.x, 0.0, 1.0);
    return FsOut(vec4f(compressed(seen) * cover, cover), distance_out(dot(in.position, frame.cam_forward.xyz), seen, vec3f(0.0)));
#endif
#endif
}
#endif
#else
#if CHEAP
// The houses small enough on screen to need no more than their faces'
// mean colours (`render::gpu::Draw::BuildingsCheap`): what `fs` draws of
// a building with no detail (`house_detail`), worked out alone. Their
// cover as `fs`'s: as samples in the hybrid scene, alpha to coverage
// without.
#if SAMPLE_MASK
struct FsOutCheap {
    @location(0) color: vec4f,
    @location(1) distance: vec4f,
    @builtin(sample_mask) mask: u32,
}

fn cheap_mask(cover: f32, at: vec2f) -> u32 {
    let cell = vec2u(at) & vec2u(1u);
    let threshold = (f32(cell.x + 2u * cell.y) + 0.5) / 4.0;
    let n = u32(clamp(floor(clamp(cover, 0.0, 1.0) * 4.0 + threshold), 0.0, 4.0));
    return (1u << n) - 1u;
}

@fragment
fn fs(in: VsOut) -> FsOutCheap {
#else
@fragment
fn fs(in: VsOut) -> FsOut {
#endif
    let up = landmark_up(in.position);
    let faced = normalize(cross(dpdx(in.position), dpdy(in.position)) + vec3f(1e-12, 0.0, 0.0));
    let normal = select(faced, -faced, dot(faced, in.position) > 0.0);
    let height = camera_radius() - ground_radius() + dot(in.position, frame.up.xyz);
    let windows = select(windows_on(dot(in.sky, vec3f(0.2126, 0.7152, 0.0722))), 0.0, DAY_ONLY);
    let on = select(0.0, windows, buildings_near(length(in.position)) > 0.0);
    let roof = dot(normal, up) > 0.7;
    let b = building_mean(in.material >> 8u, roof, dot(normal, up) > 0.97);
    let glow = building_glow(in.material >> 8u, roof, in.texture, fwidth(in.texture), mat2x2f(dpdx(in.texture), dpdy(in.texture)), on, length(in.position), building_world(in.position, up, normal, in.texture));
    let sunlit = terrain_shadow(in.position, above_ground(in.position))
        * landmark_shadow(in.position, normal, in.own, 1.0) * cloud_shadow(in.position, height);
    let light = lighting_of(in.sun, in.moon, in.sky * in.cover_light.y, up);
    let ease = building_ease(in.material >> 8u, roof, b.surface.color);
    var luminance = lit(Surface(b.surface.color * ease, 0.0, b.surface.roughness, 0.04), light, normal, normalize(-in.position), up, sunlit);
    luminance += glow;
    let seen = luminance * in.through + in.added;
    let cover = clamp(in.cover_light.x, 0.0, 1.0);
#if COUNT
    return FsOut(counted(), distance_out(dot(in.position, frame.cam_forward.xyz), vec3f(0.0), vec3f(0.0)));
#else
#if SAMPLE_MASK
    return FsOutCheap(vec4f(compressed(seen), 1.0), distance_out(dot(in.position, frame.cam_forward.xyz), seen, vec3f(0.0)), cheap_mask(cover, in.clip.xy));
#else
    return FsOut(vec4f(compressed(seen), cover), distance_out(dot(in.position, frame.cam_forward.xyz), seen, vec3f(0.0)));
#endif
#endif
}
#else
#if SAMPLE_MASK
// The buildings in the hybrid scene's thin pass (`render::Tuning::hybrid`):
// their cover as which of a pixel's four samples they write, not as alpha
// to coverage, which would write the cover into the alpha the pass is
// laid over the solid surfaces by as well.
struct FsOutCover {
    @location(0) color: vec4f,
    @location(1) distance: vec4f,
    @builtin(sample_mask) mask: u32,
}

// As many of four samples as `cover` of them, the rounding dithered
// over each block of two by two pixels (a threshold a sixteenth apart in
// each), so that a block covers its share in sixteenths, as alpha to
// coverage does, and a thin part's cover changes by a sixteenth, not a
// quarter, as it moves: always the same samples of a pixel for a count.
fn cover_mask(cover: f32, at: vec2f) -> u32 {
    let cell = vec2u(at) & vec2u(1u);
    let threshold = (f32(cell.x + 2u * cell.y) + 0.5) / 4.0;
    let n = u32(clamp(floor(clamp(cover, 0.0, 1.0) * 4.0 + threshold), 0.0, 4.0));
    return (1u << n) - 1u;
}

@fragment
fn fs(in: VsOut) -> FsOutCover {
#else
@fragment
fn fs(in: VsOut) -> FsOut {
#endif
#if BILLBOARD_ART
    let duv_dx = dpdx(in.texture);
    let duv_dy = dpdy(in.texture);
    let footprint = abs(duv_dx) + abs(duv_dy);
#else
    let footprint = fwidth(in.texture);
#endif
    let jacobian = mat2x2f(dpdx(in.texture), dpdy(in.texture));
    let up = landmark_up(in.position);
    var normal = normalize(in.normal);
#if BUILDING
    // A building's faces share their corners: each face's normal is
    // worked out from how its position changes across the picture,
    // turned towards the camera, the side drawn.
    let spread = cross(dpdx(in.position), dpdy(in.position));
    let faced = normalize(spread + vec3f(1e-12, 0.0, 0.0));
    normal = select(faced, -faced, dot(faced, in.position) > 0.0);
#endif
    let at = noise_at3(frame.noise_cell.xyz, frame.noise_frac.xyz, in.position / 4096.0);
    let height = camera_radius() - ground_radius() + dot(in.position, frame.up.xyz);
#if BUILDING
    // A building's surface is its own (`building_look`), of none of the
    // materials. As the light fails, its windows are lit (`windows_on`).
    let windows = select(windows_on(dot(in.sky, vec3f(0.2126, 0.7152, 0.0722))), 0.0, DAY_ONLY);
    // How much of its detail it shows: a house's fades out as it shrinks
    // to a few pixels (`house_detail`).
    let pixel = length(in.position) * sqrt(frame.viewport.z);
    let detail = house_detail(in.material >> 8u, pixel);
    let on = select(0.0, windows, buildings_near(length(in.position)) > 0.0);
    // A level roof's texture is the same all over: the pixel's size on a
    // roof is from the area it covers, which holds no more registers.
    let roof = dot(normal, up) > 0.7;
    let grain = select(sqrt(footprint.x * footprint.y), sqrt(length(spread)), roof);
    let look = building_look(in.material >> 8u, roof, dot(normal, up) > 0.97, in.texture, footprint, jacobian, grain, on, at, up, detail, length(in.position), building_world(in.position, up, normal, in.texture));
    let surface = look.surface;
#else
    // The point of sea level under the fragment, for what runs down.
    let foot = noise_at3(frame.noise_cell.xyz, frame.noise_frac.xyz, (in.position - up * height) / 4096.0);
#if DECK_PAINT
    let face = in.material & 255u;
    // The concrete riding surface uses deck UVs, including for paint, on both
    // batched and placed decks. Vertical concrete faces never receive stripes.
    let concrete_road = face == 60u;
    let material = select(face, MATERIAL_CONCRETE, concrete_road);
    let marked = concrete_road || material == MATERIAL_ROAD || material == MATERIAL_BALLAST;
#else
    let material = in.material & 255u;
    let marked = material == MATERIAL_ROAD || material == MATERIAL_BALLAST;
#endif
#if PLACED
    var finish = finish_of(in.material & 255u);
    if is_leaves(in.material & 255u) {
        finish.color *= leaves_tint(in.tint);
    }
#endif
    var paint = vec4f(0.0);
    if marked {
        paint = material_lines(in.material >> 8u, in.texture, footprint);
    }
    var surface = material_surface(
#if PLACED
        finish,
#endif
        material, in.texture, footprint, at, foot, 1.0 - abs(dot(normal, up)), paint);
#if BILLBOARD_ART
    if material == BILLBOARD_FACE {
        // Sweeps carry (along, across). Image UVs run across, then down.
        let uv = in.texture.yx;
        surface.color = textureSampleGrad(billboard_art, billboard_sampler, uv, duv_dx.yx, duv_dy.yx).rgb;
    }
#endif
#endif
#if PLACED
    // The survey supplies coordinates in storeys and bays. Use the same
    // pixel-filtered pane in the daylight surface and in its night emission.
    let dusk = select(select(1.0 - smoothstep(0.5 * LANDMARK_SWITCH, 2.0 * LANDMARK_SWITCH, 0.5 * dot(in.sky, vec3f(0.2126, 0.7152, 0.0722))), 0.0, DAY_ONLY), 1.0, NIGHT_ONLY);
    // The windows people light come on before the floodlights.
    let windows = select(windows_on(dot(in.sky, vec3f(0.2126, 0.7152, 0.0722))), 0.0, DAY_ONLY);
    var window_on = dusk;
    var window_light = select(0.0, 1.0, material >= 19u && finish.light == LIT_PANE);
    if material >= 19u && finish.window.w != 0.0 {
        let glass_width = finish.window.x;
        let glass_height = finish.window.y;
        let tex = in.texture;
        let u = material_cover_repeating(tex.y - (1.0 - glass_width) * 0.5, glass_width, 1.0, footprint.y);
        let v = material_cover_repeating(tex.x - (1.0 - glass_height) * 0.5, glass_height, 1.0, footprint.x);
        var pane = u * v;
        if (finish.light & HALL) != 0u {
            pane *= material_cover(tex.x, 0.0, 1000.0, footprint.x);
        }
        if finish.window.w == ARCH {
            // Round heads over the three tall window groups in the waiting
            // room. Average the curved cap into its area when unresolved.
            let p = (fract(tex.y) - 0.5) / (glass_width * 0.5);
            let cap = sqrt(max(0.0, 1.0 - p * p));
            let top = 0.71 + 0.235 * mix(PI * 0.25, cap, material_visible(1.0, footprint.y));
            pane = u * material_cover(tex.x, 0.055, top, footprint.x);
        }
        let tint = GLASS_TINTS[u32(finish.window.z)];
        surface = Surface(mix(surface.color, tint, pane), 0.0, mix(surface.roughness, select(0.05, surface.roughness, finish.window.z == SHADE), pane), 0.04);
        // Salesforce's Day for Night crown and the occupied Palo Alto
        // panes are separate surfaces. Leave those lighting surveys intact.
        window_light *= pane;
        if windows > 0.0 && (finish.light & WINDOW_POINTS) != 0u {
            // Survey coordinates already count storeys and bays. Use the
            // same cell, noise stream and energy filter as building_glow.
            let cell = vec2u(vec2i(floor(tex)) + vec2i(1 << 20));
            let hash = noise_hash3(NOISE_BUILDING_WINDOWS, vec3u(material, cell));
            let share = windows * BUILDING_LIT;
            let lit = f32(hash >> 8u) < share * 16777216.0;
            window_on = 1.0;
            window_light = building_windows(select(0.0, pane, lit), tex, jacobian,
                vec2f(1.0), material, glass_width * glass_height, share);
        } else if windows > 0.0 && (finish.light & OCCUPIED) != 0u {
            let cell = vec2u(vec2i(floor(tex)));
            let hash = noise_hash3(NOISE_BUILDING_WINDOWS, vec3u(cell, material));
            var fraction = select(0.35, 0.14, material == 99u || material == 101u);
            if (finish.light & WARD) != 0u {
                fraction = HOSPITAL_LIT;
            }
            // DOE large office overnight share (see HOSPITAL_LIT).
            if (finish.light & (OFFICE_NIGHT | HALL)) != 0u {
                fraction = 0.05;
            }
            fraction *= windows;
            window_on = 1.0;
            let occupied = select(0.0, 1.0, f32(hash >> 8u) < fraction * 16777216.0);
            window_light = pane * mix(fraction, occupied, material_visible(1.0, max(footprint.x, footprint.y)));
            if (finish.light & HALL) != 0u {
                let first = material_cover(tex.x, 0.0, 1.0, footprint.x);
                let all = max(material_cover(tex.x, 0.0, 1000.0, footprint.x), 1e-3);
                // What is behind the glass: rooms of HALL_ROOM bays, each at
                // its own light, a little from bay to bay, and brightest at
                // the ceiling. All of mean 1, which it is where a pixel
                // spans them.
                let room = noise_hash3(NOISE_BUILDING_WINDOWS, vec3u(vec2u(vec2i(floor(tex / vec2f(1.0, HALL_ROOM)))), material + 256u));
                let own = 1.0 + HALL_ROOMS * (f32(room >> 8u) / 8388608.0 - 1.0);
                let bay = 1.0 + HALL_BAYS * (f32(hash >> 8u) / 8388608.0 - 1.0);
                let rise = 1.0 + HALL_CEILING * (fract(tex.x) - 0.5) / glass_height;
                let behind = mix(1.0, own, material_visible(HALL_ROOM, footprint.y))
                    * mix(1.0, bay, material_visible(1.0, footprint.y)) * mix(1.0, rise, material_visible(1.0, footprint.x));
                window_light = mix(HALL_OFFICES * window_light, HALL_LIGHT * behind * windows * pane, first / all);
            }
        }
    }
#endif

    // In the shadow of the hills, of the aircraft, and of the landmarks,
    // itself among them.
#if BUILDING
    // The aircraft's shadow and its own lights on a building fade with
    // its detail: a house a few pixels across is kilometres away.
    var aircraft = 1.0;
    if detail > 0.0 {
        aircraft = mix(1.0, aircraft_shadow(in.position + normal * 0.02), detail);
    }
    let sunlit = terrain_shadow(in.position, above_ground(in.position)) * aircraft
        * landmark_shadow(in.position, normal, in.own, 1.0) * cloud_shadow(in.position, height);
#else
    let sunlit = terrain_shadow(in.position, above_ground(in.position)) * aircraft_shadow(in.position + normal * 0.02)
        * landmark_shadow(in.position, normal, in.own, 1.0) * cloud_shadow(in.position, height);
#endif
    // The sky's light as far as the surface sees the sky: under a deck,
    // little (`landmark::girder`).
    let light = lighting_of(in.sun, in.moon, in.sky * in.cover_light.y, up);
    var luminance = lit(surface, light, normal, normalize(-in.position), up, sunlit);
#if BUILDING
    if detail > 0.0 {
        luminance += detail * spot_light(surface, normal, normalize(-in.position), in.position);
    }
    luminance += look.glow;
#else
#if BATCH
#else
#if PLACED
    // A tunnel's inside is lit by its own lamps (`TUNNEL_LIT` below):
    // not by the sun, the sky or the sunlit ground, which its shell and
    // its shadows do not keep out well enough.
    if material >= 19u && (finish.light & TUNNEL_LIT) != 0u {
        luminance = vec3f(0.0);
    }
#endif
#endif
    luminance += spot_light(surface, normal, normalize(-in.position), in.position);
    // The floodlights of the apron it stands on.
    if !DAY_ONLY && 0.5 * dot(in.sky, vec3f(0.2126, 0.7152, 0.0722)) < LANDMARK_SWITCH {
        luminance += surface.color * (1.0 - surface.metallic) / PI * flood_light(in.position, normal) * in.cover_light.y;
    }
#if BATCH
    // What is drawn together has no lights of its own.
#else
    // Its own roadway lights, on below their photocells' switch: each a
    // full cutoff head (`lights::fixture::roadway`, roads.wgsl's
    // `roadway_shape`), lighting what is below it. What a head's light
    // falls on beyond 80 m is left out.
    let count = u32(landmark.lamp_info.x);
    if !DAY_ONLY && count > 0u && 0.5 * dot(in.sky, vec3f(0.2126, 0.7152, 0.0722)) < LANDMARK_SWITCH {
        var e = 0.0;
        // The heads are sorted along a line (`render::landmark::
        // lamp_order`): those within reach are found by their places
        // along it, the first by halving.
        let axis = landmark.lamp_axis.xyz;
        let here = dot(in.position - landmark.offset.xyz, axis);
        let last = min(count, MAX_LAMPS);
        var lo = 0u;
        var hi = last;
        while lo < hi {
            let mid = (lo + hi) / 2u;
            if dot(landmark.lamps[mid].xyz, axis) < here - LAMP_REACH {
                lo = mid + 1u;
            } else {
                hi = mid;
            }
        }
        for (var n = lo; n < last; n++) {
            if dot(landmark.lamps[n].xyz, axis) > here + LAMP_REACH {
                break;
            }
            let head = landmark.offset.xyz + landmark.lamps[n].xyz;
            let v = in.position - head;
            let d2 = dot(v, v);
            let drop = -dot(v, up);
            if d2 > LAMP_REACH * LAMP_REACH || drop <= 0.0 {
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
    let window_white = select(LANDMARK_WINDOW, BUILDING_WARM * landmark_window(in.material >> 8u), (finish.light & (WARD | OFFICE_NIGHT | WINDOW_POINTS | HALL)) != 0u);
    // A ward's window is a lit home's, scaled as homes are (`OVERNIGHT`).
    let ward = select(1.0, 1.0 / OVERNIGHT, (finish.light & WARD) != 0u);
    luminance += window_white * ward * window_on * window_light;
    // Estimated warm light transmitted through the temple spire lattice.
    if material == 91u { luminance += vec3f(10.0, 5.0, 1.2) * dusk; }
    if material >= 19u && (finish.light & (FLOOD_WARM | FLOOD_WHITE | FLOOD_COLOR)) != 0u {
        // White architectural floodlighting uses a representative reflected luminance.
        let flood = select(vec3f(3.0, 1.6, 0.55), vec3f(3.0), finish.light == FLOOD_WHITE)
            // The warm lamps give the Palace's travertine (finish 19) the luminance above.
            * select(vec3f(1.0), surface.color / vec3f(.66, .48, .30), finish.light == FLOOD_COLOR);
        luminance += flood * dusk * in.cover_light.y * (1.0 - max(dot(normal, up), 0.0));
    }
    if material >= 19u && (finish.light & (TUNNEL_LIT | TUNNEL_LAMP)) != 0u {
        // A tunnel's lamps light it by day as its threshold zone is lit,
        // a share of the daylight outside, and at night as its interior
        // zone (`TUNNEL_K`, `TUNNEL_NIGHT`). Their faces dim with them.
        let daylight = dot(in.sun * max(dot(up, frame.sun_dir.xyz), 0.0) + in.sky, vec3f(0.2126, 0.7152, 0.0722));
        let level = max(TUNNEL_NIGHT, TUNNEL_K * daylight) / PI;
        if (finish.light & TUNNEL_LIT) != 0u {
            // The lamps on the walls light the floor most, the walls
            // less and the ceiling least: a choice, which also lets the
            // eye tell the faces apart.
            let facing = 0.7 + 0.3 * dot(normal, up);
            luminance += surface.color * (1.0 - surface.metallic) * level * facing;
        } else {
            luminance += vec3f(TUNNEL_LAMP_GAIN * level);
        }
    }
#endif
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
#if SAMPLE_MASK
    return FsOutCover(vec4f(compressed(seen), 1.0), distance_out(dot(in.position, frame.cam_forward.xyz), seen, vec3f(0.0)), cover_mask(cover, in.clip.xy));
#else
#if COVERAGE
    return FsOut(vec4f(compressed(seen), cover), distance_out(dot(in.position, frame.cam_forward.xyz), seen, vec3f(0.0)));
#else
#if DRY
#if PLACED
    // The hybrid scene's solid pass (`Draw::LandmarkLarge`): whole, its level
    // faces on the water's side of the edges' pass.
    return FsOut(vec4f(compressed(seen), select(0.0, 1.0, dot(normal, up) > 0.7)), distance_out(dot(in.position, frame.cam_forward.xyz), seen, vec3f(0.0)));
#else
    // The hybrid scene's solid pass: whole, and no water (`Draw::BuildingsLarge`).
    return FsOut(vec4f(compressed(seen), 0.0), distance_out(dot(in.position, frame.cam_forward.xyz), seen, vec3f(0.0)));
#endif
#else
    return FsOut(vec4f(compressed(seen) * cover, cover), distance_out(dot(in.position, frame.cam_forward.xyz), seen, vec3f(0.0)));
#endif
#endif
#endif
#endif
}
#endif
#endif

#if UNDER
// The large buildings' depth alone, in the depth-first hybrid scene's
// "scene under" pass (`render::gpu::Draw::LargeUnder`), and the far ones'
// (`Draw::SolidUnder`), an airport's bodies' (`Draw::BodiesUnder`) and the
// large plants' (`Draw::PlantsUnder`): drawn with `vs`, nothing written but the depth.
@fragment
fn fs_under() -> @location(0) vec4f {
    return vec4f(0.0);
}
#endif
