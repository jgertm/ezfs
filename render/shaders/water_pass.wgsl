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
