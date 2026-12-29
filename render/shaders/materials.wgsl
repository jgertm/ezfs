// The materials landmarks are made of: a small library that every
// generated structure shares, so that a bridge in California and one in
// Norway are the same concrete without either carrying a texture.
//
// A vertex names its material (`landmark::mesh::material`) and has two
// texture coordinates in metres, along and across (for a deck, the
// station and the offset from its axis). `material_surface` gives the
// surface there, as common.wgsl's `lit` takes it.
//
// Reflectances are of weathered surfaces, as an aircraft sees them:
//
// - Asphalt 0.12 and concrete 0.30: Pomerantz, Pon, Akbari and Chang,
//   "The Effect of Pavements' Temperatures on Air Temperatures in Large
//   Cities", LBNL-43442, 2000, table 1 (asphalt concrete 0.05 new, 0.10
//   to 0.15 aged; cement concrete 0.35 to 0.40 new, 0.25 to 0.30 aged).
// - White traffic paint 0.6 and yellow 0.4 in luminance: the least a
//   new white and yellow marking must have by ASTM D6628's daytime
//   colour boxes is 0.35 and 0.25; worn paint on a road is between
//   that and the 0.8 of the fresh material.
// - Paint on steel and galvanized steel are a mid grey and a dull zinc
//   grey, a hangar's painted sheet metal a pale warm grey, roofing a
//   dark one and a wind cone orange: chosen.
// - An unsealed road 0.26, a light dry soil: Oke, "Boundary Layer
//   Climates", 2nd edition, 1987, table 1.1 has soils from 0.05, dark
//   and wet, to 0.40, light and dry. Its colour, and a railway's
//   ballast as a grey-brown crushed stone of 0.20, are chosen.
//
// Weathering is the `noise` crate's lattice, fixed to the earth: the
// same stain is on the same square metre from any camera (README,
// "Randomness"; stream WEATHERING).

const MATERIAL_ROAD = 0u;
const MATERIAL_CONCRETE = 1u;
const MATERIAL_PAINTED_STEEL = 2u;
const MATERIAL_GRAVEL = 4u;
const MATERIAL_BALLAST = 5u;
const MATERIAL_PAINTED_METAL = 6u;
const MATERIAL_ROOFING = 7u;
const MATERIAL_WINDSOCK = 8u;
const MATERIAL_FILL = 9u;

// A line painted along a road surface: `landmark::mesh::Line`.
struct PaintedLine {
    // Its middle across the surface, half its width, and for a broken
    // line the length of a cycle and of a stripe, m; a cycle of 0 for
    // a solid one.
    place: vec4f,
    // Where along the surface a stripe begins, m; then the paint's
    // reflectance.
    paint: vec4f,
}

const MAX_LINES = 16u;

// The ordinary buildings' walls and roofs (`building::look::WALLS` and
// `ROOFS`, as `building::look::wgsl` writes them): a wall's colour, a
// curtain wall's its glass's tint, a roof's, and how much of a wall is
// glass, below 0 for a curtain wall. For a landmark's
// generator to name one as its own material, so that the two do not
// drift apart.
const LOOK_WALLS = array<vec3f, 33>(vec3f(0.72, 0.7, 0.64), vec3f(0.66, 0.58, 0.44), vec3f(0.52, 0.43, 0.32), vec3f(0.56, 0.56, 0.54), vec3f(0.64, 0.64, 0.62), vec3f(0.34, 0.38, 0.42), vec3f(0.35, 0.39, 0.31), vec3f(0.54, 0.48, 0.38), vec3f(0.3, 0.14, 0.1), vec3f(0.72, 0.7, 0.64), vec3f(0.66, 0.58, 0.44), vec3f(0.52, 0.43, 0.32), vec3f(0.3, 0.14, 0.1), vec3f(0.5, 0.5, 0.48), vec3f(0.36, 0.35, 0.33), vec3f(0.5, 0.48, 0.44), vec3f(0.3, 0.14, 0.1), vec3f(0.46, 0.37, 0.26), vec3f(0.7, 0.68, 0.62), vec3f(0.36, 0.35, 0.33), vec3f(0.5, 0.48, 0.44), vec3f(0.46, 0.37, 0.26), vec3f(0.02, 0.04, 0.05), vec3f(0.05, 0.035, 0.025), vec3f(0.03, 0.032, 0.035), vec3f(0.62, 0.63, 0.62), vec3f(0.33, 0.35, 0.37), vec3f(0.5, 0.45, 0.36), vec3f(0.52, 0.5, 0.46), vec3f(0.38, 0.37, 0.35), vec3f(0.35, 0.265, 0.145), vec3f(0.35, 0.265, 0.145), vec3f(0.42, 0.345, 0.265));
const LOOK_ROOFS = array<vec3f, 13>(vec3f(0.7, 0.7, 0.68), vec3f(0.55, 0.54, 0.5), vec3f(0.4, 0.4, 0.39), vec3f(0.24, 0.23, 0.21), vec3f(0.1, 0.1, 0.1), vec3f(0.07, 0.07, 0.07), vec3f(0.15, 0.15, 0.15), vec3f(0.14, 0.1, 0.07), vec3f(0.22, 0.2, 0.17), vec3f(0.3, 0.17, 0.11), vec3f(0.24, 0.2, 0.17), vec3f(0.33, 0.35, 0.37), vec3f(0.24, 0.105, 0.065));
const LOOK_GLASS = array<f32, 33>(0.1575, 0.1575, 0.1575, 0.1575, 0.1575, 0.1575, 0.1575, 0.1575, 0.1575, 0.225, 0.225, 0.225, 0.225, 0.225, 0.39000002, 0.39000002, 0.39000002, 0.39000002, 0.39000002, 0.45, 0.45, 0.45, -0.78200006, -0.78200006, -0.78200006, 0.0, 0.0, 0.0, 0.2, 0.2, 0.175, 0.2, 0.25);
const LOOK_WINDOWS = array<f32, 7>(10.345071, 10.345071, 51.725353, 31.035212, 51.725353, 0.0, 10.345071);

// How much of a pattern with features of `feature` metres is left to
// draw where a pixel is `footprint` metres: it fades out before it can
// alias.
fn material_visible(feature: f32, footprint: f32) -> f32 {
    return 1.0 - smoothstep(0.3 * feature, 1.2 * feature, footprint);
}

// The share of a pixel `footprint` wide, centred on `x`, that lies
// between `lo` and `hi`: a box filter, so that a line thinner than a
// pixel is as much fainter, and neither thicker nor gone.
fn material_cover(x: f32, lo: f32, hi: f32, footprint: f32) -> f32 {
    let half = 0.5 * footprint + 1e-5;
    return clamp((min(hi, x + half) - max(lo, x - half)) / (2.0 * half), 0.0, 1.0);
}

// The same for a pattern that repeats: `period` long, on from 0 to `on`.
fn material_cover_repeating(x: f32, on: f32, period: f32, footprint: f32) -> f32 {
    let half = 0.5 * footprint + 1e-5;
    // The length that is on up to a point, counted from the beginning.
    let a = x - half;
    let b = x + half;
    let upto_a = floor(a / period) * on + min(a - floor(a / period) * period, on);
    let upto_b = floor(b / period) * on + min(b - floor(b / period) * period, on);
    return clamp((upto_b - upto_a) / (2.0 * half), 0.0, 1.0);
}

// Value noise of the stream WEATHERING on the earth's lattice at one
// octave: cells of 4096 m halved `octave` times. `at` is the fragment's
// place on the lattice of 4096 m.
fn material_noise(at: NoiseAt3, octave: u32) -> f32 {
    let along = at.frac * f32(1u << octave);
    let finer = bitcast<vec3i>((bitcast<vec3u>(at.cell) << vec3u(octave)) + bitcast<vec3u>(vec3i(floor(along))));
    return noise_value3(noise_octave(NOISE_WEATHERING, octave), finer, fract(along));
}

// The surface of material `id` at texture coordinates `texture`, a
// pixel being `footprint` metres along and across there. `at` is where
// the fragment is on the earth's lattice of 4096 m, `foot` where the
// point of sea level under it is, and `steep` how far the surface is
// from level, 0 to 1: rain streaks what is upright, and a streak is the
// same all the way down, so it is read at the foot. `paint` is what
// `material_lines` (parts.wgsl) gave, for a road.

#if PLACED
// Each mesh material from BUFF_STONE on indexes one architectural finish.
// Dimensions are metres unless the survey provides normalised bay coordinates.
// `color` is last: a vec3f followed by a scalar is a packed vector in
// Metal, which Firefox on a Mac cannot hold in a constant
// (render/src/gpu.rs, `packed_constants`).
struct Finish {
    metallic: f32, roughness: f32, grain: f32,
    form: u32, detail: vec4f, coordinates: u32, window: vec4f, light: u32,
    color: vec3f,
}
const PLAIN = 0u;
const RIBS = 1u;     // pitch, covered fraction, contrast, base
const COURSES = 2u;  // height, length, joint width, contrast
const PATCHES = 3u;  // weathering amplitude
const BAYS = 4u;     // divide metric coordinates by storey height and bay width
const SURVEY = 0u;
const METRIC = 1u;
const TAPER = 2u;
const RAKE = 3u;
const CYLINDER = 4u; // arc length and elevation on a revolved section
const RECT = 1.;
const ARCH = 2.;
const NONE = vec4f(0.);
const CLOSED = vec4f(0.);
// Window tint in a finish is an index into this glass palette. The campus
// glass is estimated from the IMEG exterior photograph.
const OFFICE_GLASS = 0.;
const GREY_GLASS = 1.;
const LAGOON_GLASS = 2.;
// The dark behind an open arch. It does not reflect the sky as glass does.
const SHADE = 3.;
const GLASS_TINTS = array(LOOK_WALLS[22], LOOK_WALLS[24], vec3f(.037,.16,.235), vec3f(.060,.046,.028));
const QUAD_SANDSTONE = vec3f(.35,.265,.145);
const TOWER_BUFF = vec3f(.42,.345,.265);
const STUCCO_BUFF = vec3f(.42,.335,.22);
const PALE_LIMESTONE = vec3f(.55,.51,.44);
const STANDARD = vec4f(.70,.58,GREY_GLASS,RECT); // width, height, glass tint, opening
const QUARTZ = vec3f(.77,.76,.72);
const OFF = 0u;
const OCCUPIED = 1u;
const LIT_PANE = 2u;
const FLOOD_WARM = 4u;
const FLOOD_WHITE = 8u;
// Lit by a tunnel's lamps, by day and by night (`TUNNEL_K`, landmark.wgsl).
const TUNNEL_LIT = 16u;
// A tunnel lamp's face, brighter than what it lights (`TUNNEL_LAMP_GAIN`, landmark.wgsl).
const TUNNEL_LAMP = 32u;
// With OCCUPIED: a hospital's windows, lit in the share `HOSPITAL_LIT` (landmark.wgsl).
const WARD = 64u;
const OFFICE_NIGHT = 128u;
// Use the regional window light and retain points of light at a distance.
const WINDOW_POINTS = 256u;
// An airport's halls (`HALL_LIGHT`, landmark.wgsl): glass above the
// texture's zero alone.
const HALL = 512u;
// The lamps of `FLOOD_WARM` on a surface that shows its own colour.
const FLOOD_COLOR = 1024u;
// The mesh reserves IDs 19..98 inclusive. Replace an unused row when a
// generator first uses a finish. Older renderers with this reservation draw
// an unfamiliar finish as neutral matte grey, including after dusk.
const UNUSED = Finish(0, .85, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, LOOK_WALLS[3]);
const FINISHES = array<Finish, 153>(
    Finish(0, .85, .18, PATCHES, vec4f(.085,0,0,0), METRIC, CLOSED, FLOOD_WARM, vec3f(.66,.48,.30)), // 19 Palace travertine
    Finish(0, .9, .15, PATCHES, vec4f(.07,0,0,0), METRIC, CLOSED, FLOOD_WHITE, vec3f(.73,.72,.69)), // 20 Floodlit concrete
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, vec3f(.43,.13,.055)), // 21 Terracotta
    Finish(0, .8, 0, RIBS, vec4f(.762,.32,-.48,1.12), RAKE, CLOSED, OFF, vec3f(.147,.042,.045)), // 22 Cardinal seats
    Finish(0, .8, 0, RIBS, vec4f(.762,.32,-.48,1.12), RAKE, CLOSED, OFF, vec3f(.032,.092,.070)), // 23 Green seats
    Finish(.1, .12, 0, PLAIN, NONE, METRIC, CLOSED, OFF, vec3f(.07,.12,.14)), // 24 Unoccupied glass
    Finish(0, .8, 0, RIBS, vec4f(.762,.32,-.48,1.12), RAKE, CLOSED, OFF, vec3f(.025,.058,.14)), // 25 Blue seats
    Finish(0, .6, 0, PLAIN, NONE, METRIC, CLOSED, OFF, vec3f(.17,.40,.62)), // 26 Blue roof
    Finish(.6, .4, 0, PLAIN, NONE, METRIC, CLOSED, OFF, vec3f(.76,.47,.10)), // 27 Gilt
    Finish(.25, .65, .22, PATCHES, vec4f(.23,0,0,0), METRIC, CLOSED, OFF, vec3f(.16,.095,.066)), // 28 Patinated copper
    Finish(0, .85, 0, PLAIN, NONE, SURVEY, vec4f(.97,10./14.75,OFFICE_GLASS,RECT), OFF, LOOK_WALLS[25]), // 29 Curtain wall, 10 ft of glass per 14 ft 9 in storey
    Finish(0, .78, .14, PLAIN, NONE, TAPER, STANDARD, OCCUPIED, QUARTZ), // 30 Quartz window courses
    Finish(0, .78, .14, PLAIN, NONE, METRIC, CLOSED, OFF, QUARTZ), // 31 Quartz wings
    Finish(0, .85, .18, PLAIN, NONE, METRIC, CLOSED, FLOOD_WARM, LOOK_WALLS[1]), // 32 Buff stucco
    Finish(0, .9, .18, RIBS, vec4f(.22,.09/.22,.32,1.-.32*.09/.22), METRIC, CLOSED, OFF, LOOK_ROOFS[9]), // 33 Clay pan tile
    Finish(0, .88, .20, COURSES, vec4f(.45,.9,.015,.40), METRIC, CLOSED, OFF, vec3f(.46,.44,.36)), // 34 Colusa sandstone
    Finish(0, .85, 0, PLAIN, NONE, SURVEY, vec4f(.90,.81,GREY_GLASS,RECT), OCCUPIED, LOOK_WALLS[1]), // 35 Recessed arcade glass
    Finish(0, .85, .55, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_WALLS[16]), // 36 Tapestry brick
    Finish(0, .85, .55, PLAIN, NONE, SURVEY, vec4f(.75,.89,GREY_GLASS,ARCH), OCCUPIED, LOOK_WALLS[16]), // 37 Arched waiting-room windows
    Finish(0, .85, .55, PLAIN, NONE, SURVEY, STANDARD, OCCUPIED, LOOK_WALLS[16]), // 38 Wing casements
    Finish(0, .85, 0, PLAIN, NONE, SURVEY, STANDARD, OFF, LOOK_WALLS[18]), // 39 Concrete office frame
    Finish(0, .05, 0, PLAIN, NONE, METRIC, CLOSED, LIT_PANE, LOOK_WALLS[24]), // 40 Illuminated glass
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[11]), // 41 Metal roof
    UNUSED, // 42
    Finish(0, .9, .35, PATCHES, vec4f(.11,0,0,0), METRIC, CLOSED, OFF, LOOK_ROOFS[0]), // 43 Roof membrane
    Finish(0, .48, .18, RIBS, vec4f(1.45,.055/1.45,-.42,1), METRIC, CLOSED, OFF, LOOK_ROOFS[1]), // 44 Sheet cladding
    Finish(0, .8, 0, RIBS, vec4f(.7112,.32,-.48,1.12), RAKE, CLOSED, OFF, LOOK_ROOFS[1]), // 45 Bench seating
    Finish(0, .48, .18, RIBS, vec4f(1.45,.055/1.45,-.42,1), METRIC, CLOSED, OFF, LOOK_ROOFS[0]), // 46 Canopy metal
    Finish(0, .48, 0, BAYS, vec4f(3.6,1.8,0,0), METRIC, vec4f(1.-0.08/(1.8),1.-0.09/3.6,GREY_GLASS,RECT), OFF, LOOK_ROOFS[1]), // 47 Arena curtain wall
    Finish(0, .9, .35, COURSES, vec4f(.067,.203,.01,.40), METRIC, CLOSED, OFF, LOOK_WALLS[16]), // 48 Ballpark brickwork
    Finish(0, .9, .30, COURSES, vec4f(1.2,3.6,.025,.25), METRIC, CLOSED, OFF, LOOK_WALLS[18]), // 49 Stadium concrete
    Finish(0, .48, 0, BAYS, vec4f(3.2,14.0,0,0), CYLINDER, vec4f(1.-0.07/(14.0),1.-0.06/3.2,GREY_GLASS,RECT), LIT_PANE, LOOK_ROOFS[1]), // 50 Apple Park, 14 m by 3.2 m glazing
    Finish(0, .48, 0, BAYS, vec4f(7.0,2.*3.14159265*20.5/44.,0,0), CYLINDER, vec4f(1.-0.03/(2.*3.14159265*20.5/44.),1.-0.0/7.0,GREY_GLASS,RECT), LIT_PANE, LOOK_ROOFS[1]), // 51 Theater, 44 full-height panes
    Finish(0, .55, .12, PATCHES, vec4f(.045,0,0,0), SURVEY, CLOSED, OFF, vec3f(.869,.069,0)), // 52 District International Orange
    Finish(.12, .60, .16, PATCHES, vec4f(.065,0,0,0), SURVEY, CLOSED, OFF, vec3f(.46,.49,.50)), // 53 Silver-grey bridge coating
    Finish(0, .52, .12, PATCHES, vec4f(.05,0,0,0), SURVEY, CLOSED, OFF, vec3f(.78,.79,.77)), // 54 White painted structural steel
    Finish(0, .58, .12, PATCHES, vec4f(.05,0,0,0), SURVEY, CLOSED, OFF, vec3f(.70,.10,.025)), // 55 Aviation orange paint
    Finish(0, .58, .12, PATCHES, vec4f(.05,0,0,0), SURVEY, CLOSED, OFF, vec3f(.80,.80,.78)), // 56 Aviation white paint
    Finish(0, .95, .55, PATCHES, vec4f(.20,0,0,0), METRIC, CLOSED, OFF, vec3f(.13,.22,.07)), // 57 Planted roof
    Finish(0, .55, .15, RIBS, vec4f(1.45,.055/1.45,-.32,1), METRIC, CLOSED, OFF, LOOK_ROOFS[0]), // 58 Pale roof sheets
    Finish(0, .90, .35, PATCHES, vec4f(.12,0,0,0), METRIC, CLOSED, OFF, LOOK_ROOFS[3]), // 59 Dark roof membrane
    Finish(0, .90, .30, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.31,.30,.28)), // 60 Concrete riding surface: survey UVs for lane paint in landmark.wgsl
    Finish(0, .55, 0, BAYS, vec4f(3.9,3.,0,0), METRIC, vec4f(.975,.975,OFFICE_GLASS,RECT), OFF, LOOK_WALLS[25]), // 61 Unlit campus facade
    Finish(0, .55, 0, BAYS, vec4f(3.9,3.,0,0), METRIC, vec4f(.975,.975,OFFICE_GLASS,RECT), LIT_PANE, LOOK_WALLS[25]), // 62 Same facade, occupied pane
    Finish(0, .85, .15, PATCHES, vec4f(.08,0,0,0), METRIC, CLOSED, OFF, vec3f(.62,.36,.20)), // 63 Rotunda dome
    Finish(0, .92, .28, COURSES, vec4f(.36,.80,.015,.35), METRIC, CLOSED, OFF, LOOK_WALLS[17]), // 64 Quarry-faced depot sandstone
    Finish(0, .80, .12, COURSES, vec4f(.15,3.65,.009,.32), METRIC, CLOSED, OFF, LOOK_WALLS[9]), // 65 Painted lap siding
    Finish(0, .89, .24, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_WALLS[0]), // 66 Pale station stucco
    Finish(0, .75, .12, PATCHES, vec4f(.045,0,0,0), SURVEY, CLOSED, OFF, LOOK_ROOFS[0]), // 67 Pale composite shell
    Finish(0, .5, 0, PLAIN, NONE, SURVEY, vec4f(.97,.87,LAGOON_GLASS,RECT), OCCUPIED | OFFICE_NIGHT, LOOK_WALLS[25]), // 68 Blue-green curtain glass
    Finish(0, .05, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, GLASS_TINTS[2]), // 69 Glazed mechanical crown
    Finish(0, .88, .24, COURSES, vec4f(.18,2.4,.008,.35), METRIC, CLOSED, OFF, vec3f(.19,.14,.10)), // 70 Weathered Cantina timber
    Finish(0, .65, 0, PLAIN, NONE, METRIC, CLOSED, OFF, vec3f(.25,.035,.42)), // 71 Cantina violet sign
    Finish(0, .55, 0, PLAIN, NONE, METRIC, CLOSED, OFF, vec3f(.77,.009,.038)), // 72 Red sign enamel
    Finish(0, .55, 0, PLAIN, NONE, METRIC, CLOSED, OFF, vec3f(.0,.109,.402)), // 73 Blue sign enamel
    Finish(0, .92, .23, COURSES, vec4f(.20,.55,.008,.22), METRIC, CLOSED, OFF, vec3f(.36,.32,.25)), // 74 Weathered cedar shingles
    Finish(.25, .65, .18, PATCHES, vec4f(.20,0,0,0), METRIC, CLOSED, OFF, vec3f(.38,.43,.37)), // 75 Patinated windmill copper cap
    Finish(0, .90, .20, COURSES, vec4f(.25,.40,.008,.25), METRIC, CLOSED, OFF, vec3f(.24,.26,.27)), // 76 Windmill slate shingles
    UNUSED, // 77 Billboard artwork: landmark.wgsl supplies the color.
    Finish(0, .5, 0, PLAIN, NONE, METRIC, CLOSED, OFF, vec3f(.78,.78,.76)), // 78 Wind turbine nacelle
    Finish(0, .48, 0, PLAIN, NONE, METRIC, CLOSED, OFF, vec3f(.80,.80,.78)), // 79 Wind turbine blade
    Finish(0, .78, .12, RIBS, vec4f(.28,.045/.28,-.15,1), METRIC, CLOSED, OFF, vec3f(.27,.065,.035)), // 80 Oxide container
    Finish(0, .78, .12, RIBS, vec4f(.28,.045/.28,-.15,1), METRIC, CLOSED, OFF, vec3f(.035,.10,.18)), // 81 Blue container
    Finish(0, .78, .12, RIBS, vec4f(.28,.045/.28,-.15,1), METRIC, CLOSED, OFF, vec3f(.06,.14,.10)), // 82 Green container
    Finish(0, .78, .12, RIBS, vec4f(.28,.045/.28,-.15,1), METRIC, CLOSED, OFF, vec3f(.46,.47,.43)), // 83 Grey container
    Finish(0, .95, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.060,.115,.035)), // 84 Broadleaf crown
    Finish(0, .95, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.041,.058,.022)), // 85 Olive crown
    Finish(0, .95, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.033,.054,.024)), // 86 Fir crown
    Finish(0, .95, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.070,.112,.072)), // 87 Eucalyptus crown
    Finish(.6, .4, 0, PLAIN, NONE, METRIC, CLOSED, FLOOD_WARM, vec3f(.76,.47,.10)), // 88 Illuminated temple gilt
    Finish(.25, .35, 0, PLAIN, NONE, METRIC, CLOSED, FLOOD_WARM, vec3f(.035,.15,.28)), // 89 Temple blue glass mosaic
    Finish(0, .9, .15, PATCHES, vec4f(.07,0,0,0), METRIC, CLOSED, FLOOD_WARM, vec3f(.73,.72,.69)), // 90 Warm floodlit white granite
    Finish(0, .7, 0, PLAIN, NONE, METRIC, CLOSED, OFF, vec3f(.12,.07,.02)), // 91 Temple lattice interior
    Finish(0, .96, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.105,.142,.061)), // 92 Coastal scrub
    Finish(0, .96, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.37,.28,.105)), // 93 Dry grass
    Finish(0, .96, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.12,.14,.057)), // 94 Salt marsh
    Finish(0, .96, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.15,.205,.073)), // 95 Emergent reeds
    Finish(0, .30, 0, PLAIN, NONE, METRIC, CLOSED, TUNNEL_LAMP, vec3f(.90,.90,.88)), // 96 Tunnel lamp
    Finish(0, .85, .15, PATCHES, vec4f(.06,0,0,0), METRIC, CLOSED, TUNNEL_LIT, vec3f(.55,.55,.53)), // 97 Tunnel concrete
    Finish(0, .60, .10, PATCHES, vec4f(.05,0,0,0), METRIC, CLOSED, TUNNEL_LIT, vec3f(.62,.30,.06)), // 98 Tunnel bay paint
    Finish(0, .85, .20, PLAIN, NONE, SURVEY, vec4f(.48,.82,GREY_GLASS,ARCH), OCCUPIED, vec3f(.45,.44,.42)), // 99 Granite arcade
    Finish(0, .9, .24, COURSES, vec4f(.50,1.05,.025,.35), METRIC, CLOSED, OFF, vec3f(.40,.40,.38)), // 100 Rusticated granite
    Finish(0, .85, .18, PLAIN, NONE, SURVEY, vec4f(.44,.64,GREY_GLASS,RECT), OCCUPIED, vec3f(.59,.59,.56)), // 101 Pale granite casements
    Finish(.24, .65, .18, PATCHES, vec4f(.14,0,0,0), METRIC, CLOSED, OFF, vec3f(.16,.20,.18)), // 102 Grey-green dome sheathing
    // Regional roof choices, in building::look::ROOFS order.
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[0]),
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[1]),
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[2]),
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[3]),
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[4]),
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[5]),
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[6]),
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[7]),
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[8]),
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[9]),
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[10]),
    Finish(0, .9, 0, PLAIN, NONE, METRIC, CLOSED, OFF, LOOK_ROOFS[11]),
    // Airfield marking paint, FAA AC 150/5370-10H item P-620 table 1:
    // FED-STD-595 37925 white, 31136 red and 33538 yellow. Colours are the
    // standard's CIE XYZ under illuminant C (Jaffer's FED-STD-595C table,
    // https://people.csail.mit.edu/jaffer/Color/FED-STD-595C.txt), scaled
    // to the D65 white and converted to linear sRGB. Yellow's blue is clipped to 0.
    Finish(0, .6, .12, PATCHES, vec4f(.05,0,0,0), METRIC, CLOSED, OFF, vec3f(.914,.906,.874)), // 115 Marking white
    Finish(0, .6, .12, PATCHES, vec4f(.05,0,0,0), METRIC, CLOSED, OFF, vec3f(.338,.038,.038)), // 116 Marking red
    Finish(0, .6, .12, PATCHES, vec4f(.05,0,0,0), METRIC, CLOSED, OFF, vec3f(.944,.420,0)), // 117 Marking yellow
    // Hospital walls: finishes 29, 38 and 39 with the wards' lit windows.
    Finish(0, .85, 0, PLAIN, NONE, SURVEY, vec4f(.97,10./14.75,OFFICE_GLASS,RECT), OCCUPIED | WARD, LOOK_WALLS[25]), // 118 Hospital curtain wall
    Finish(0, .85, .55, PLAIN, NONE, SURVEY, STANDARD, OCCUPIED | WARD, LOOK_WALLS[16]), // 119 Hospital casements
    Finish(0, .85, 0, PLAIN, NONE, SURVEY, STANDARD, OCCUPIED | WARD, LOOK_WALLS[18]), // 120 Hospital concrete frame
    // Staggered silver modules. Estimate the joints and pitch from the
    // roof photographs at https://heatherwick.com/project/google-charleston-east/
    Finish(.29, .46, .14, COURSES, vec4f(1.05,1.75,.062,.61), METRIC, CLOSED, OFF, vec3f(.13,.18,.22)), // 121 Dragonscale
    Finish(0, .5, 0, PLAIN, NONE, SURVEY, vec4f(.95,.82,OFFICE_GLASS,RECT), OCCUPIED | OFFICE_NIGHT, LOOK_WALLS[25]), // 122 Campus curtain wall
    // Facade proportions estimated from the photographs in assets/landmarks/README.md.
    Finish(0, .68, 0, PLAIN, NONE, SURVEY, vec4f(.69,.96,GREY_GLASS,RECT), OCCUPIED | WINDOW_POINTS, vec3f(.19,.122,.092)), // 123 Bronze bays
    Finish(0, .78, 0, PLAIN, NONE, SURVEY, vec4f(.70,.86,GREY_GLASS,RECT), OCCUPIED | WINDOW_POINTS, vec3f(.60,.56,.49)), // 124 Precast piers
    Finish(0, .74, 0, PLAIN, NONE, SURVEY, vec4f(.85,.75,OFFICE_GLASS,RECT), OCCUPIED | WINDOW_POINTS, vec3f(.63,.61,.57)), // 125 Office grid
    Finish(0, .5, 0, PLAIN, NONE, SURVEY, vec4f(.97,.87,LAGOON_GLASS,RECT), OCCUPIED | WINDOW_POINTS, LOOK_WALLS[25]), // 126 Blue-green highrise glass
    Finish(0, .85, .18, PLAIN, NONE, SURVEY, vec4f(.44,.64,GREY_GLASS,RECT), OCCUPIED | WINDOW_POINTS, vec3f(.59,.59,.56)), // 127 Granite highrise casements
    Finish(0, .5, 0, PLAIN, NONE, SURVEY, vec4f(.95,.82,OFFICE_GLASS,RECT), OCCUPIED | WINDOW_POINTS, LOOK_WALLS[25]), // 128 Highrise curtain wall
    Finish(0, .74, .12, PLAIN, NONE, METRIC, CLOSED, OFF, vec3f(.35,.215,.164)), // 129 Rose granite
    // FED-STD-595C 26270 haze grey, converted as the markings above are, and
    // the flight deck's grey, weathered paler than 26008 in the photographs
    // of USS Hornet in assets/landmarks/README.md.
    Finish(0, .62, .14, PATCHES, vec4f(.09,0,0,0), METRIC, CLOSED, OFF, vec3f(.231,.253,.261)), // 130 Haze grey
    Finish(0, .90, .30, PATCHES, vec4f(.14,0,0,0), METRIC, CLOSED, OFF, vec3f(.165,.185,.200)), // 131 Flight deck
    Finish(0, .48, .18, RIBS, vec4f(1.45/3.,.055/1.45,-.42,1), SURVEY, vec4f(.97,10./14.75,OFFICE_GLASS,RECT), OCCUPIED | HALL, LOOK_ROOFS[1]), // 132 Terminal wall: sheet cladding and halls' glass
    // Parked airliners (landmark/airliners): no airline's paint. A cabin
    // window is a half of its pitch wide and most of its belt high.
    Finish(0, .28, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.80,.81,.82)), // 133 Airliner white
    Finish(0, .38, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.44,.46,.48)), // 134 Airliner grey
    Finish(0, .28, 0, PLAIN, NONE, SURVEY, vec4f(.72,.48,GREY_GLASS,RECT), OFF, vec3f(.80,.81,.82)), // 135 Dark cabin
    Finish(0, .28, 0, PLAIN, NONE, SURVEY, vec4f(.72,.48,GREY_GLASS,RECT), LIT_PANE, vec3f(.80,.81,.82)), // 136 Lit cabin
    Finish(0, .28, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.017,.045,.15)), // 137 Airliner navy
    Finish(0, .28, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.42,.018,.028)), // 138 Airliner red
    Finish(0, .28, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.008,.115,.135)), // 139 Airliner teal
    // Stanford University's Main Quad, Memorial Church and Hoover Tower. The
    // reflectances are measured (assets/landmarks/README.md, "Stanford colours").
    Finish(0, .92, .30, COURSES, vec4f(.45,.95,.03,.30), METRIC, CLOSED, OFF, QUAD_SANDSTONE), // 140 Quarry-faced sandstone
    Finish(0, .92, .30, PLAIN, NONE, SURVEY, vec4f(.40,.66,GREY_GLASS,RECT), OCCUPIED | WINDOW_POINTS, QUAD_SANDSTONE), // 141 Its windows
    Finish(0, .92, .30, PLAIN, NONE, SURVEY, vec4f(.76,.90,SHADE,ARCH), OCCUPIED | WINDOW_POINTS, QUAD_SANDSTONE), // 142 Its arcades from afar
    Finish(0, .9, .22, RIBS, vec4f(.25,.36,.32,1.-.32*.36), METRIC, CLOSED, OFF, vec3f(.24,.105,.065)), // 143 Red clay tile
    Finish(0, .9, .15, PATCHES, vec4f(.10,0,0,0), METRIC, CLOSED, OFF, vec3f(.164,.124,.096)), // 144 Court paving
    Finish(0, .95, .60, PATCHES, vec4f(.40,0,0,0), METRIC, CLOSED, OFF, vec3f(.055,.075,.030)), // 145 Planted beds
    Finish(0, .92, .30, PLAIN, NONE, SURVEY, vec4f(.56,.90,OFFICE_GLASS,ARCH), OCCUPIED | WINDOW_POINTS, QUAD_SANDSTONE), // 146 Church windows
    Finish(0, .6, .30, PLAIN, NONE, METRIC, CLOSED, FLOOD_COLOR, vec3f(.47,.39,.137)), // 147 Gold mosaic
    Finish(0, .6, .55, PLAIN, NONE, METRIC, CLOSED, FLOOD_COLOR, vec3f(.22,.177,.145)), // 148 Mosaic of figures, mean colour
    Finish(0, .6, .45, PLAIN, NONE, METRIC, CLOSED, FLOOD_COLOR, vec3f(.30,.246,.133)), // 149 Mosaic of leaves on gold
    Finish(0, .6, .30, PLAIN, NONE, METRIC, CLOSED, FLOOD_COLOR, vec3f(.10,.14,.20)), // 150 Blue robes
    Finish(0, .6, .30, PLAIN, NONE, METRIC, CLOSED, FLOOD_COLOR, vec3f(.25,.10,.075)), // 151 Red robes
    Finish(0, .6, .30, PLAIN, NONE, METRIC, CLOSED, FLOOD_COLOR, vec3f(.42,.37,.30)), // 152 White robes
    Finish(0, .9, .16, PATCHES, vec4f(.06,0,0,0), METRIC, CLOSED, OFF, TOWER_BUFF), // 153 Hoover Tower concrete
    Finish(0, .9, .16, PATCHES, vec4f(.06,0,0,0), METRIC, CLOSED, FLOOD_COLOR, TOWER_BUFF), // 154 Its floodlit belfry
    Finish(0, .9, .16, PLAIN, NONE, SURVEY, vec4f(.62,.90,SHADE,ARCH), FLOOD_COLOR, TOWER_BUFF), // 155 Its arched openings
    Finish(0, .9, .16, PLAIN, NONE, SURVEY, vec4f(.26,.30,GREY_GLASS,RECT), OCCUPIED | WINDOW_POINTS, TOWER_BUFF), // 156 Its slits
    // The parked aircraft made from the playable ones (landmark/parked), in
    // the colours of those (assets/aircraft/*/model.py).
    Finish(0, .28, 0, PLAIN, NONE, SURVEY, vec4f(.72,.31,GREY_GLASS,RECT), OFF, vec3f(.80,.81,.82)), // 157 Dark cabin, windows far apart
    Finish(0, .28, 0, PLAIN, NONE, SURVEY, vec4f(.72,.31,GREY_GLASS,RECT), LIT_PANE, vec3f(.80,.81,.82)), // 158 Lit cabin, windows far apart
    Finish(.85, .30, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.56,.57,.58)), // 159 Bare metal
    // More buildings of Stanford University, with measured reflectances
    // (assets/landmarks/README.md, "Stanford colours").
    Finish(0, .9, .14, PATCHES, vec4f(.06,0,0,0), METRIC, CLOSED, OFF, STUCCO_BUFF), // 160 Campus stucco
    Finish(0, .9, .14, PLAIN, NONE, SURVEY, vec4f(.34,.56,GREY_GLASS,RECT), OCCUPIED | WINDOW_POINTS, STUCCO_BUFF), // 161 Its windows
    Finish(0, .9, .14, PLAIN, NONE, SURVEY, vec4f(.76,.90,SHADE,ARCH), OCCUPIED | WINDOW_POINTS, STUCCO_BUFF), // 162 Its arcades from afar
    Finish(0, .88, .16, COURSES, vec4f(.60,1.2,.012,.18), METRIC, CLOSED, OFF, PALE_LIMESTONE), // 163 Limestone cladding
    Finish(0, .88, .16, PLAIN, NONE, SURVEY, vec4f(.46,.66,GREY_GLASS,RECT), OCCUPIED | WINDOW_POINTS, PALE_LIMESTONE), // 164 Its windows
    // The lawn of Old Union: 0.24, 0.41 and 0.17 of the pale path beside it,
    // an estimated 0.2: https://commons.wikimedia.org/wiki/File:Stanford_University_(2018)_-_31.jpg
    Finish(0, .95, .3, PATCHES, vec4f(.12,0,0,0), SURVEY, CLOSED, OFF, vec3f(.048,.082,.034)), // 165 Watered lawn
    // The leaves of 86 and 166 to 170 (`landmark::trees`): what a closed wood
    // of the kind sends back in summer, by the satellites Sentinel-2 (level 2A,
    // bands 4, 3 and 2) over the woods of LANDFIRE's classes, over the 0.55
    // that its own shade leaves of it here, then greener and darker by eye
    // (ESTIMATE). The cedar is an ESTIMATE.
    Finish(0, .95, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.075,.085,.045)), // 166 Crown of an oak that loses its leaves
    Finish(0, .95, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.031,.053,.020)), // 167 Redwood crown
    Finish(0, .95, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.046,.071,.046)), // 168 Cedar crown
    Finish(0, .95, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.054,.078,.034)), // 169 Pine crown
    Finish(0, .95, 0, PLAIN, NONE, SURVEY, CLOSED, OFF, vec3f(.046,.068,.028)), // 170 Cypress crown
    // A block of containers seen from afar. It is darker than the mean of the
    // four paints, 80 to 83, by the shade between the stacks: with this value
    // the pictures of the yards by day keep their mean colour.
    Finish(0, .78, 0, PLAIN, NONE, METRIC, CLOSED, OFF, vec3f(.11,.12,.13)), // 171 Mixed containers
);

// Whether a finish is a tree's leaves (`landmark::mesh::material::leaves`).
fn is_leaves(id: u32) -> bool {
    return (id >= 84u && id <= 87u) || (id >= 166u && id <= 170u);
}

fn finish_of(id: u32) -> Finish {
    return FINISHES[max(id, 19u) - 19u];
}

fn finish_surface(f: Finish, texture: vec2f, footprint: vec2f, at: NoiseAt3, mottle: f32) -> Surface {
    let d = f.detail;
    var shade = 1.0 + f.grain * mottle;
    var s = Surface(f.color, f.metallic, f.roughness, 0.04);
    switch f.form {
        case RIBS: {
            let along = select(texture.y, texture.x, f.coordinates == RAKE);
            let width = select(footprint.y, footprint.x, f.coordinates == RAKE);
            shade += d.w - 1.0 + d.z * material_cover_repeating(along, d.x * d.y, d.x, width);
        }
        case COURSES: {
            let row = floor(texture.x / d.x);
            let bed = material_cover_repeating(texture.x, d.z, d.x, footprint.x);
            let end = material_cover_repeating(texture.y + 0.5 * d.y * row, d.z, d.y, footprint.y);
            shade -= d.w * max(bed, end);
        }
        case PATCHES: {
            shade += d.x * (material_noise(at, 8u) - 0.5) * material_visible(16.0, sqrt(footprint.x * footprint.y));
        }
        default: {}
    }
    s.color *= shade;
    return s;
}
#endif

fn material_grain(at: NoiseAt3, grain: f32) -> f32 {
    // Each scale is worked out only where some of it is left.
    var mottle = 0.0;
    if grain < 1.2 * 2.0 {
        mottle = 0.5 * (material_noise(at, 11u) - 0.5) * material_visible(2.0, grain);
        if grain < 1.2 * 0.25 {
            mottle += 0.3 * (material_noise(at, 14u) - 0.5) * material_visible(0.25, grain);
            if grain < 1.2 * 0.03 {
                mottle += 0.2 * (material_noise(at, 17u) - 0.5) * material_visible(0.03, grain);
            }
        }
    }
    return mottle;
}

fn material_surface(
#if PLACED
    finish: Finish,
#endif
    id: u32, texture: vec2f, footprint: vec2f, at: NoiseAt3, foot: NoiseAt3, steep: f32, paint: vec4f) -> Surface {
    let grain = sqrt(footprint.x * footprint.y);
    // Mottling 2 m, 0.25 m and 3 cm across, each while a pixel can show it.
#if PLACED
    var mottle = 0.0;
    if id < 19u || finish.grain > 0.0 {
        mottle = material_grain(at, grain);
    }
    if id >= 19u { return finish_surface(finish, texture, footprint, at, mottle); }
#else
    let mottle = material_grain(at, grain);
#endif
    switch id {
        case MATERIAL_ROAD: {
            // Tyres polish and darken the lanes; the mottling is finer
            // than concrete's.
            let asphalt = vec3f(0.12, 0.12, 0.125) * (1.0 + 0.5 * mottle);
            return Surface(mix(asphalt, paint.rgb, paint.a), 0.0, 0.85, 0.04);
        }
        case MATERIAL_CONCRETE: {
            // Streaks down upright faces, half a metre wide; none where
            // the face is level.
            let streak = (material_noise(foot, 13u) - 0.5) * material_visible(0.5, grain) * steep;
            let concrete = vec3f(0.31, 0.30, 0.28) * (1.0 + 0.3 * mottle + 0.3 * streak);
#if DECK_PAINT
            return Surface(mix(concrete, paint.rgb, paint.a), 0.0, 0.9, 0.04);
#else
            return Surface(concrete, 0.0, 0.9, 0.04);
#endif
        }
        case MATERIAL_PAINTED_STEEL: {
            let steel = vec3f(0.33, 0.34, 0.33) * (1.0 + 0.25 * mottle);
            return Surface(steel, 0.0, 0.6, 0.04);
        }
        case MATERIAL_GRAVEL: {
            // Graded earth and gravel: patchier than anything sealed.
            let gravel = vec3f(0.31, 0.26, 0.19) * (1.0 + 0.6 * mottle);
            return Surface(gravel, 0.0, 0.95, 0.04);
        }
        case MATERIAL_BALLAST: {
            // Crushed stone, stained along the rails.
            let ballast = vec3f(0.22, 0.20, 0.18) * (1.0 + 0.5 * mottle);
            // A deck's rails are lines (`material_lines`).
            return Surface(mix(ballast, paint.rgb, paint.a), 0.0, 0.95, 0.04);
        }
        case MATERIAL_PAINTED_METAL: {
            // A hangar's sheet metal under a pale paint, its ribs 0.3 m
            // apart across the sheets, streaked a little where rain
            // runs down a wall.
            let rib = 0.06 * (step(0.85, fract(texture.y / 0.3)) - 0.15) * material_visible(0.3, footprint.y);
            let streak = (material_noise(foot, 13u) - 0.5) * material_visible(0.5, grain) * steep;
            let metal = vec3f(0.52, 0.51, 0.47) * (1.0 + 0.15 * mottle + 0.2 * streak - rib);
            return Surface(metal, 0.0, 0.5, 0.04);
        }
        case MATERIAL_ROOFING: {
            // A roof's membrane or felt, weathered and patchy.
            let roofing = vec3f(0.20, 0.20, 0.19) * (1.0 + 0.5 * mottle);
            return Surface(roofing, 0.0, 0.9, 0.04);
        }
        case MATERIAL_FILL: {
            // An embankment's grassed earth: the terrain's lowland green
            // (terrain.wgsl, `land`), patchy.
            let earth = vec3f(0.13, 0.22, 0.07) * (1.0 + 0.6 * mottle);
            return Surface(earth, 0.0, 0.95, 0.04);
        }
        case 10u: { // Aviation orange on a marked obstruction.
            return Surface(vec3f(0.70, 0.10, 0.025), 0.0, 0.6, 0.04);
        }
        case 11u: { // White obstruction marking.
            return Surface(vec3f(0.80, 0.80, 0.78), 0.0, 0.6, 0.04);
        }
#if PLACED
        case 12u, 24u: { return Surface(vec3f(0.07, 0.12, 0.14), 0.1, 0.12, 0.04); }
#else
        case 12u: { return Surface(vec3f(0.07, 0.12, 0.14), 0.1, 0.12, 0.04); }
#endif
        case 13u: { return Surface(vec3f(0.04, 0.055, 0.08), 0.2, 0.28, 0.04); }
        // District International Orange, nominal CMYK (0,69,100,6),
        // converted from device-independent sRGB approximation to linear.
        case 16u: { return Surface(vec3f(0.869, 0.069, 0.0), 0.0, 0.6, 0.04); }
        // The Alcatraz light station survey calls the concrete tower white.
        // A pale, rough surface with representative weathering and reflectance.
        case 17u: {
            return Surface(vec3f(0.73, 0.72, 0.69) * (1.0 + 0.10 * mottle), 0.0, 0.9, 0.04); }
        // Pale aluminium louvers; diffuse light from inside is added in landmark.wgsl.
        case 18u: { return Surface(vec3f(0.70, 0.71, 0.72), 0.6, 0.5, 0.04); }
        case 15u: { return Surface(vec3f(0.035, 0.095, 0.09), 0.0, 0.15, 0.02); }
        case 14u: { return Surface(vec3f(0.055, 0.135, 0.04) * (1.0 + mottle), 0.0, 0.95, 0.04); }
        case MATERIAL_WINDSOCK: {
            // The orange of a wind cone's fabric (FAA AC 150/5345-27
            // allows orange, yellow or white).
            return Surface(vec3f(0.75, 0.22, 0.03), 0.0, 0.9, 0.04);
        }
        default: {
            // Galvanized steel, weathered: zinc gone dull.
            let zinc = vec3f(0.42, 0.43, 0.44) * (1.0 + 0.2 * mottle);
            return Surface(zinc, 0.6, 0.6, 0.04);
        }
    }
}
