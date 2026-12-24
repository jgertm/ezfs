// Vehicles on the roads: the slot rule of `road::traffic`, which
// documents it, in WGSL. Whole numbers only where Rust and the GPU must
// agree bit for bit (`//road:traffic_wgsl_test`): the place on a lane,
// the hash and whether a slot holds a vehicle. roads.wgsl draws what
// this finds (`road_traffic`).
//
// Needs noise.wgsl only.

// `road::traffic`: a slot, m, and log2 of it in units of 1/65,536 m;
// the coarsest octave of super-slots.
const TRAFFIC_SLOT = 8.0;
const TRAFFIC_SLOT_SHIFT = 19u;
const TRAFFIC_MOST_OCTAVE = 6u;
// `road::traffic::CAPACITY`: the most vehicles a lane carries in an
// hour.
const TRAFFIC_CAPACITY = 2400.0;

// `road::traffic::SIZES`: length and width of a car, a van, a truck and
// a bus, m.
const TRAFFIC_SIZES = array<vec2f, 4>(vec2f(4.6, 1.8), vec2f(5.6, 2.0), vec2f(7.6, 2.5), vec2f(7.6, 2.55));

struct TrafficVehicle {
    occupied: bool,
    // `road::traffic::Kind` and an index into `traffic_paint`.
    kind: u32,
    paint: u32,
    // Length and width, m.
    size: vec2f,
    // Its middle, m from the start of its super-slot.
    middle: f32,
    // How many vehicles its light stands for.
    weight: f32,
}

// `road::traffic::place`: where a point `s` of a lane is in its moving
// row of slots, units of 1/65,536 m, modulo 2^32.
fn traffic_place(s: u32, odometer: u32, travel: i32) -> u32 {
    if travel >= 0 {
        return s - odometer;
    }
    return s + odometer;
}

// `road::traffic::lane_word`.
fn traffic_lane_word(lane: u32, travel: i32, octave: u32) -> u32 {
    return (lane & 15u) | (select(0u, 1u, travel < 0) << 4u) | (octave << 8u);
}

// `road::traffic::lane_class`.
fn traffic_lane_class(route: u32, lane: u32) -> u32 {
    let faster = route + 1u;
    let slower = min(lane, 2u);
    return min(select(0u, faster - slower, faster >= slower), 31u);
}

// `road::traffic::speed`, m/s.
fn traffic_speed(speed_class: u32) -> f32 {
    return 5.0 * exp2(f32(speed_class) * log2(1.07));
}

// `road::traffic::octave_chance`: by squaring, as Rust does, so that
// both round alike.
fn traffic_chance(p: f32, octave: u32) -> f32 {
    if octave == 0u {
        return p;
    }
    var miss = 1.0 - p;
    for (var j = 0u; j < octave; j++) {
        miss = miss * miss;
    }
    return 1.0 - miss;
}

// A lane's row of super-slots: the hash of `road::traffic::vehicle`
// before its last word, the super-slot. A pixel looks in several slots
// of a row, most of them empty, and works this out once.
fn traffic_row(route: u32, lane_word: u32) -> u32 {
    return noise_word(noise_word(vec4u(NOISE_TRAFFIC + NOISE_PRIME_5 + 12u), vec4u(route)), vec4u(lane_word)).x;
}

// `road::traffic::vehicle`: the vehicle in super-slot `k` of a lane's
// `row` (`traffic_row`) at `octave`; `chance` is `traffic_chance` of `p`.
fn traffic_vehicle(row: u32, octave: u32, k: u32, p: f32, chance: f32, outer: bool) -> TrafficVehicle {
    var out = TrafficVehicle(false, 0u, 0u, vec2f(0.0), 0.0, 0.0);
    let threshold = u32(chance * 65536.0);
    let hash = noise_avalanche(noise_word(vec4u(row), vec4u(k))).x;
    if (hash >> 16u) >= threshold {
        return out;
    }
    let roll = hash & 15u;
    var kind = 0u;
    if roll >= 11u && roll <= 13u {
        kind = 1u;
    } else if roll == 14u && outer {
        kind = 2u;
    } else if roll == 15u && outer {
        kind = 3u;
    }
    let size = TRAFFIC_SIZES[kind];
    let slot = TRAFFIC_SLOT * f32(1u << octave);
    out.occupied = true;
    out.kind = kind;
    out.paint = (hash >> 4u) & 15u;
    out.size = size;
    out.middle = 0.5 * size.x + (slot - size.x) * f32((hash >> 8u) & 255u) / 255.0;
    out.weight = 1.0;
    if octave > 0u {
        out.weight = p * f32(1u << octave) / max(chance, 1e-6);
    }
    return out;
}

// The paint of a vehicle, linear reflectance: white, black, greys,
// silver, blue, red and green in about the shares of new cars (chosen).
fn traffic_paint(paint: u32) -> vec3f {
    switch paint {
        case 0u, 1u, 2u, 3u: { return vec3f(0.62, 0.62, 0.60); }
        case 4u, 5u, 6u: { return vec3f(0.025, 0.025, 0.028); }
        case 7u, 8u, 9u: { return vec3f(0.13, 0.135, 0.14); }
        case 10u, 11u: { return vec3f(0.38, 0.39, 0.40); }
        case 12u, 13u: { return vec3f(0.02, 0.05, 0.16); }
        case 14u: { return vec3f(0.36, 0.025, 0.02); }
        default: { return vec3f(0.04, 0.10, 0.05); }
    }
}
