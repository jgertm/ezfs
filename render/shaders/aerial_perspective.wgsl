// The haze in front of the camera, every frame: Hillaire's
// aerial-perspective volume (2020, section 5.4), AERIAL_SIZE slices of
// AERIAL_SIZE by AERIAL_SIZE rays across the picture, side by side in
// one row; the light the haze adds in the left half of the target, how
// much it lets through in the right half. `haze` in atmosphere.wgsl
// reads them. One target and not two, so that a shader reading the
// haze binds one texture: WebGPU's default is 16 to a stage.

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let half = AERIAL_SIZE * AERIAL_SIZE;
    let right = at.x >= half;
    let column = select(at.x, at.x - half, right);
    let slice = floor(column / AERIAL_SIZE);
    let x = column - slice * AERIAL_SIZE;
    let ndc = vec2f(x / AERIAL_SIZE * 2.0 - 1.0, 1.0 - at.y / AERIAL_SIZE * 2.0);
    let dir = normalize(frame.cam_forward.xyz + ndc.x * frame.cam_right.xyz + ndc.y * frame.cam_up.xyz);
    let distance = slice_distance(haze_start(dir), slice);
    let h = along(dir, distance, 16u, false);
    if right {
        return vec4f(h.transmittance, 1.0);
    }
    return vec4f(h.added * frame.exposure.x, 1.0);
}
