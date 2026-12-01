// The haze in front of the camera, every frame: Hillaire's
// aerial-perspective volume (2020, section 5.4), AERIAL_SIZE slices of
// AERIAL_SIZE by AERIAL_SIZE rays across the picture, side by side in
// one row; the light the haze adds, and how much it lets through, from
// one march, into two targets that are then copied side by side into
// one, the left half and the right (`Renderer::join_aerial`). `haze` in
// atmosphere.wgsl reads them. One table and not two, so that a shader
// reading the haze binds one texture: WebGPU's default is 16 to a stage.

struct AerialOut {
    @location(0) added: vec4f,
    @location(1) through: vec4f,
}

@fragment
fn fs(@builtin(position) at: vec4f) -> AerialOut {
    let slice = floor(at.x / AERIAL_SIZE);
    let x = at.x - slice * AERIAL_SIZE;
    let ndc = vec2f(x / AERIAL_SIZE * 2.0 - 1.0, 1.0 - at.y / AERIAL_SIZE * 2.0);
    let dir = normalize(frame.cam_forward.xyz + ndc.x * frame.cam_right.xyz + ndc.y * frame.cam_up.xyz);
    let distance = slice_distance(haze_start(dir), slice);
    let h = along(dir, distance, 16u, false);
    return AerialOut(vec4f(h.added * frame.exposure.x, 1.0), vec4f(h.transmittance, 1.0));
}
