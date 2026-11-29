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
const MATERIAL_GALVANIZED_STEEL = 3u;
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
// curtain wall's its glass's tint, and a roof's. For a landmark's
// generator to name one as its own material, so that the two do not
// drift apart; none does yet.
const LOOK_WALLS = array<vec3f, 30>(vec3f(0.72, 0.7, 0.64), vec3f(0.66, 0.58, 0.44), vec3f(0.52, 0.43, 0.32), vec3f(0.56, 0.56, 0.54), vec3f(0.64, 0.64, 0.62), vec3f(0.34, 0.38, 0.42), vec3f(0.35, 0.39, 0.31), vec3f(0.54, 0.48, 0.38), vec3f(0.3, 0.14, 0.1), vec3f(0.72, 0.7, 0.64), vec3f(0.66, 0.58, 0.44), vec3f(0.52, 0.43, 0.32), vec3f(0.3, 0.14, 0.1), vec3f(0.5, 0.5, 0.48), vec3f(0.36, 0.35, 0.33), vec3f(0.5, 0.48, 0.44), vec3f(0.3, 0.14, 0.1), vec3f(0.46, 0.37, 0.26), vec3f(0.7, 0.68, 0.62), vec3f(0.36, 0.35, 0.33), vec3f(0.5, 0.48, 0.44), vec3f(0.46, 0.37, 0.26), vec3f(0.02, 0.04, 0.05), vec3f(0.05, 0.035, 0.025), vec3f(0.03, 0.032, 0.035), vec3f(0.62, 0.63, 0.62), vec3f(0.33, 0.35, 0.37), vec3f(0.5, 0.45, 0.36), vec3f(0.52, 0.5, 0.46), vec3f(0.38, 0.37, 0.35));
const LOOK_ROOFS = array<vec3f, 12>(vec3f(0.7, 0.7, 0.68), vec3f(0.55, 0.54, 0.5), vec3f(0.4, 0.4, 0.39), vec3f(0.24, 0.23, 0.21), vec3f(0.1, 0.1, 0.1), vec3f(0.07, 0.07, 0.07), vec3f(0.15, 0.15, 0.15), vec3f(0.14, 0.1, 0.07), vec3f(0.22, 0.2, 0.17), vec3f(0.3, 0.17, 0.11), vec3f(0.24, 0.2, 0.17), vec3f(0.33, 0.35, 0.37));

fn material_look_wall(n: u32) -> Surface {
    return Surface(LOOK_WALLS[min(n, 29u)], 0.0, 0.85, 0.04);
}

fn material_look_roof(n: u32) -> Surface {
    return Surface(LOOK_ROOFS[min(n, 11u)], 0.0, 0.9, 0.04);
}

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

// How the paint of `lines` covers a point of a road surface: its
// reflectance in rgb, each line's weighted by its cover, and the cover
// of them all in a.
fn material_lines(lines: ptr<function, array<PaintedLine, MAX_LINES>>, count: u32, texture: vec2f, footprint: vec2f) -> vec4f {
    var paint = vec4f(0.0);
    for (var n = 0u; n < min(count, MAX_LINES); n++) {
        let line = (*lines)[n];
        var cover = material_cover(texture.y, line.place.x - line.place.y, line.place.x + line.place.y, footprint.y);
        if line.place.z > 0.0 {
            cover *= material_cover_repeating(texture.x - line.paint.x, line.place.w, line.place.z, footprint.x);
        }
        paint += vec4f(line.paint.yzw, 1.0) * cover;
    }
    return paint / max(paint.a, 1.0);
}

// The surface of material `id` at texture coordinates `texture`, a
// pixel being `footprint` metres along and across there. `at` is where
// the fragment is on the earth's lattice of 4096 m, `foot` where the
// point of sea level under it is, and `steep` how far the surface is
// from level, 0 to 1: rain streaks what is upright, and a streak is the
// same all the way down, so it is read at the foot. `paint` is what
// `material_lines` gave, for a road.
fn material_surface(id: u32, texture: vec2f, footprint: vec2f, at: NoiseAt3, foot: NoiseAt3, steep: f32, paint: vec4f) -> Surface {
    let grain = sqrt(footprint.x * footprint.y);
    // Mottling 2 m, 0.25 m and 3 cm across, each while a pixel can show it.
    let mottle = 0.5 * (material_noise(at, 11u) - 0.5) * material_visible(2.0, grain)
        + 0.3 * (material_noise(at, 14u) - 0.5) * material_visible(0.25, grain)
        + 0.2 * (material_noise(at, 17u) - 0.5) * material_visible(0.03, grain);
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
            return Surface(concrete, 0.0, 0.9, 0.04);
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
#if PLACED
        case 17u, 20u: {
#else
        case 17u: {
#endif
            return Surface(vec3f(0.73, 0.72, 0.69) * (1.0 + 0.10 * mottle), 0.0, 0.9, 0.04); }
#if PLACED
        // Landmark finishes. Shared wall/roof colours are generated from
        // building::look. The architectural colours are estimates in linear RGB.
        case 29u: { return material_look_wall(25u); } // Curtain spandrel
        case 30u, 31u: { // Precast white quartz aggregate, Transamerica
            return Surface(vec3f(0.77, 0.76, 0.72) * (1.0 + 0.14 * mottle), 0.0, 0.78, 0.04);
        }
        case 32u, 42u: { // Sand-beige stucco
            var s = material_look_wall(1u);
            s.color *= 1.0 + 0.18 * mottle;
            return s;
        }
        case 33u: { // Clay pan tile, with its flutes filtered to the pixel
            var s = material_look_roof(9u);
            let ridge = material_cover_repeating(texture.y, 0.09, 0.22, footprint.y) - 0.09 / 0.22;
            s.color *= (1.0 + 0.32 * ridge + 0.18 * mottle);
            return s;
        }
        case 34u: { // Greenish-brown Colusa sandstone (Port Commission)
            let row = floor(texture.x / 0.45);
            let horizontal = material_cover_repeating(texture.x, 0.015, 0.45, footprint.x);
            let end = material_cover_repeating(texture.y + 0.45 * row, 0.015, 0.9, footprint.y);
            return Surface(vec3f(0.46, 0.44, 0.36) * (1.0 + 0.20 * mottle - 0.4 * max(horizontal, end)), 0.0, 0.88, 0.04);
        }
        case 35u: { return material_look_wall(1u); } // Recessed arcade framing
        case 36u, 37u, 38u: {
            var s = material_look_wall(16u); // Diridon's tapestry brick
            s.color *= 1.0 + 0.55 * mottle;
            return s;
        }
        case 39u: { return material_look_wall(18u); } // Concrete office frame
        case 40u: { return Surface(material_look_wall(24u).color, 0.0, 0.05, 0.04); }
        case 41u: { return material_look_roof(11u); }
        case 47u: { // The unoccupied arena's recessed glass and aluminium mullions.
            let mullion = max(material_cover_repeating(texture.x, 0.09, 3.6, footprint.x),
                              material_cover_repeating(texture.y, 0.08, 1.8, footprint.y));
            return Surface(mix(material_look_wall(24u).color, material_look_roof(1u).color, mullion),
                           0.0, mix(0.05, 0.48, mullion), 0.04);
        }
        case 43u: { // Single-ply light membrane over the surveyed roof
            var s = material_look_roof(0u);
            // Runoff and patches on the light membrane remain visible after
            // the smaller surface grain has fallen below a pixel.
            let wear = (material_noise(at, 8u) - 0.5) * material_visible(16.0, grain);
            s.color *= 1.0 + 0.35 * mottle + 0.11 * wear;
            return s;
        }
        case 44u, 46u: { // Painted sheet and its folded joints
            var s = material_look_roof(select(1u, 0u, id == 46u));
            let joint = material_cover_repeating(texture.y, 0.055, 1.45, footprint.y);
            s.color *= 1.0 + 0.18 * mottle - 0.42 * joint;
            s.roughness = 0.48;
            return s;
        }
        case 22u, 23u, 25u, 45u: {
            var color = vec3f(0.147, 0.042, 0.045);
            if id == 23u { color = vec3f(0.032, 0.092, 0.070); }
            if id == 25u { color = vec3f(0.025, 0.058, 0.14); }
            if id == 45u { color = material_look_roof(1u).color; }
            // Architectural Record, January 1931: typical backed and unbacked
            // row depths of 30 and 28 inches. Exposed tread between seat rows.
            let pitch = select(0.762, 0.7112, id == 45u);
            let tread = material_cover_repeating(texture.x, pitch * 0.32, pitch, footprint.x);
            return Surface(color * (1.12 - 0.48 * tread), 0.0, 0.8, 0.04);
        }
        // Representative matte brown patina of architectural copper.
        case 28u: { return Surface(vec3f(0.16, 0.095, 0.066), 0.25, 0.65, 0.04); }
        case 26u: { return Surface(vec3f(0.17, 0.40, 0.62), 0.0, 0.6, 0.04); }
        case 27u: { return Surface(vec3f(0.76, 0.47, 0.10), 0.6, 0.4, 0.04); }
        // Representative matte fired-clay roof tile.
        case 21u: { return Surface(vec3f(0.43, 0.13, 0.055), 0.0, 0.9, 0.04); }
        // Buff architectural stone is carried only by the landmark draw.
        case 19u: { return Surface(vec3f(0.66, 0.48, 0.30) * (1.0 + 0.10 * mottle), 0.0, 0.9, 0.04); }
#endif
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
