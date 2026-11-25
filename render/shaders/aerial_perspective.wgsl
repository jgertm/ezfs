// The haze in front of the camera, every frame: Hillaire's
// aerial-perspective volume (2020, section 5.4), AERIAL_SIZE slices of
// AERIAL_SIZE by AERIAL_SIZE rays across the picture, side by side in
// one row of the two targets. `haze` in atmosphere.wgsl reads them.

struct Out {
    @location(0) scattering: vec4f,
    @location(1) transmittance: vec4f,
}

@fragment
fn fs(@builtin(position) at: vec4f) -> Out {
    let slice = floor(at.x / AERIAL_SIZE);
    let x = at.x - slice * AERIAL_SIZE;
    let ndc = vec2f(x / AERIAL_SIZE * 2.0 - 1.0, 1.0 - at.y / AERIAL_SIZE * 2.0);
    let dir = normalize(frame.cam_forward.xyz + ndc.x * frame.cam_right.xyz + ndc.y * frame.cam_up.xyz);
    let distance = slice_distance(haze_start(dir), slice);
    let h = along(dir, distance, 16u, false);
    return Out(vec4f(h.added * frame.exposure.x, 1.0), vec4f(h.transmittance, 1.0));
}
