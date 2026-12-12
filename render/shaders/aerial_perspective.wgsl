// The haze around the camera, made and kept with the sky-view table
// (render/src/sky_view.rs): Hillaire's
// aerial-perspective volume (2020, section 5.4), AERIAL_SIZE slices of
// AERIAL_SIZE by AERIAL_SIZE rays in the directions of the sky-view
// table's mapping (`haze_dir`), fixed to the world and not to the
// view, so that the haze on a distant hill does not change as the
// camera pitches or banks. The slices lie side by side in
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
    let dir = haze_dir(vec2f(x, at.y) / AERIAL_SIZE);
    let distance = slice_distance(haze_start(dir), slice);
    let h = along(dir, distance, 16u, false);
    return AerialOut(vec4f(h.added * frame.exposure.y, 1.0), vec4f(h.transmittance, 1.0));
}
