// Open water: the triangles of the terrain's tiles that are water all
// over, drawn with the water's shader alone (`Draw::OpenWater`,
// render/src/gpu.rs); the shore, part land and part water, is drawn with
// the terrain's shader with the water's in it (terrain.wgsl, `SHORE`),
// and land with the land's alone. Not one shader for all three: a GPU
// gives every fragment of a shader the registers its longest path needs,
// and the water's held every fragment of land to them (on 2026-11-30, on
// the M1 Pro at 3024×1724, the open Pacific took 275 ms a frame with it
// in the terrain's shader and 45 ms with it out).

@fragment
fn fs_water(in: VsOut) -> FsOut {
    // Derivatives are taken here, before any branching.
    let footprint = sqrt(length(dpdx(in.position)) * length(dpdy(in.position)));
    // The normal at the tile's own samples, as the terrain has it.
    let surface_at = textureSample(tile_surface, surface_sampler, (in.grid + 0.5) / f32(TILE_GRID));
#if LIVE_PROBE
    // One more value held to the end (`Tuning::live_probe`): from a
    // texture, so not worked out again where it is used.
    let probe = surface_at.w;
#endif
    let normal = normalize(surface_at.xyz);
#if SEA_SHADE
    sea_pixel = vec2i(in.clip.xy);
#endif
    var water: vec3f;
    if tuned(TUNED_WATER_FLAT) {
        // A flat colour, lit as level ground is (`Tuning::water_flat`).
        let up = up_at(in.position);
        let light = lighting_of(in.sun, in.moon, in.sky, up);
        let illuminance = light.sun * max(dot(up, frame.sun_dir.xyz), 0.0) + light.moon * max(dot(up, frame.moon_dir.xyz), 0.0) + ambient(light, up, up);
        water = vec3f(0.02, 0.04, 0.06) / PI * illuminance;
    } else {
#if WATER_NO_SHADOWS
        // To time the water's own shadows (`Tuning::water_no_shadows`).
        let sunlit = 1.0;
#else
        // Each left out to time it (`Tuning::water_no_terrain_shadow` and the rest).
        var sunlit = 1.0;
#if WATER_NO_TERRAIN_SHADOW
#else
        sunlit *= terrain_shadow(in.position, 0.0);
#endif
#if WATER_NO_AIRCRAFT_SHADOW
#else
        sunlit *= aircraft_shadow(in.position);
#endif
#if WATER_NO_LANDMARK_SHADOW
#else
        sunlit *= landmark_shadow(in.position, normal, 0.0, 0.0);
#endif
#if WATER_NO_CLOUD_SHADOW
#else
        sunlit *= cloud_shadow(in.position, in.height);
#endif
#endif
        water = water_surface(in.position, in.height, sunlit, footprint, in.sun, in.moon, in.sky);
    }
    // All water, whatever its share where a fragment of a triangle smaller
    // than a pixel is shaded, at the pixel's centre outside it.
    // All of the pixel water, as the hybrid scene's edges' pass reads the
    // colour's alpha (terrain.wgsl, `WET_ALPHA`): as written.
#if WATER_COUNTS
    // The waves' counts, and a mark that this is open water.
    // The second (bit 29 of the tuning, `water=counts2`): the faint and
    // the fading bands.
    if tuned(29u) {
        return fs_out_own(vec3f(wave_counts.z, wave_counts.w, 7777.0), vec3f(0.0), vec3f(0.0), in.distance);
    }
    return fs_out_own(vec3f(wave_counts.x, wave_counts.y, 7777.0), vec3f(0.0), vec3f(0.0), in.distance);
#endif
    var out = fs_out_own(water * in.through + in.added, vec3f(0.0), vec3f(0.0), in.distance);
#if LIVE_PROBE
    // Never on: bit 30 of the tuning is not set.
    out.color.r += select(0.0, probe, tuned(30u));
#endif
    return out;
}

// The sea's state at each pixel of open water, before it is shaded
// (`render::gpu::sea_split`, `Draw::SeaState`): the waves the pixel resolves
// (`waves_here`) and the whitecaps' share, for `water_surface` to read
// (`SEA_SHADE`). The waves' loop and the shading each in a fragment of
// its own, neither holding the other's values in its registers.
struct SeaVsOut {
    // The same as `vs`'s, to the last bit: the open water's draw in the
    // solid pass reads this at its own pixels.
    @builtin(position) @invariant clip: vec4f,
    @location(0) position: vec3f,
    @location(2) height: f32,
}

@vertex
fn vs_sea(in: VsIn) -> SeaVsOut {
    let position = in.position + tile.offset.xyz;
    return SeaVsOut(frame.view_proj * vec4f(position, 1.0), position, in.height);
}

// The slope the eye sees along the wind and across it, and the slope
// variances the drawn waves leave along and across; and the whitecaps'
// share. In 16-bit
// floats: to 2^-11 of each, a slope to under a thousandth of the sea's
// spread of slopes.
struct SeaOut {
    @location(0) slopes: vec4f,
    @location(1) foam: vec4f,
}

@fragment
fn fs_sea(in: SeaVsOut) -> SeaOut {
    // Derivatives are taken here, before any branching.
    let footprint = sqrt(length(dpdx(in.position)) * length(dpdy(in.position)));
#if LIVE_PROBE
    // One more value held to the end (`Tuning::live_probe`): from a
    // texture, at the pixel, so neither worked out again where it is
    // used nor the same for every fragment.
    let probe = textureSampleLevel(wave_tiles, wave_sampler, in.clip.xy / 256.0, 0, 0.0).w;
#endif
    let drawn = waves_here(in.position, in.height, footprint);
    let up = normalize(in.position + frame.up.xyz * frame.sphere.x);
    let wu = wind_along(up);
    let wc = cross(up, wu);
    // Whitecaps: as `water_surface` has them without this pass.
    let threshold = waves.misc.y * sqrt(drawn.elevation_variance);
    let unresolved = max(drawn.elevation_variance - drawn.drawn_elevation, 1e-8);
#if FOAM_FIXED
    let foam = 0.01;
#else
#if FOAM_LINEAR
    let foam = select(0.0, clamp(0.5 - 0.5 * (threshold - drawn.elevation) / sqrt(2.0 * unresolved), 0.0, 1.0), waves.misc.x > 0.0);
#else
    let foam = select(0.0, 0.5 * (1.0 - erf_scaled((threshold - drawn.elevation) / sqrt(2.0 * unresolved))), waves.misc.x > 0.0);
#endif
#endif
    // The slope the eye sees and the slopes the drawn waves leave, as
    // `water_surface` takes them: worked out here, where the registers
    // allow, not in the shading, which is at their limit.
    let slope = seen_slope(drawn, normalize(-in.position), up, wu, wc);
    let slopes = max(water.wind.xy - vec2f(drawn.upwind, drawn.crosswind), vec2f(1e-5));
    var out = SeaOut(vec4f(dot(slope, wu), dot(slope, wc), slopes), vec4f(foam, 0.0, 0.0, 0.0));
#if LIVE_PROBE
    // Never on: bit 30 of the tuning is not set.
    out.foam.y += select(0.0, probe, tuned(30u));
#endif
    return out;
}
