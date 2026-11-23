// The aircraft: flat-coloured boxes lit by the sun and the sky.

struct VsIn {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec3f,
}

struct VsOut {
    @builtin(position) position: vec4f,
    @location(0) normal: vec3f,
    @location(1) color: vec3f,
    @location(2) view: vec3f,
}

@vertex
fn vs(in: VsIn) -> VsOut {
    let world = frame.model * vec4f(in.position, 1.0);
    return VsOut(
        frame.view_proj * world,
        (frame.model * vec4f(in.normal, 0.0)).xyz,
        in.color,
        -world.xyz,
    );
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4f {
    let normal = normalize(in.normal);
    let sun = frame.sun_dir.xyz;
    let direct = SUN_COLOR * max(dot(normal, sun), 0.0);
    // Light from the sky above and bounced off the ground below.
    let ambient = mix(vec3f(0.12, 0.14, 0.09), vec3f(0.30, 0.38, 0.52), dot(normal, frame.up.xyz) * 0.5 + 0.5);
    let half_way = normalize(sun + normalize(in.view));
    let gloss = SUN_COLOR * pow(max(dot(normal, half_way), 0.0), 60.0) * 0.25;
    return encode(in.color * (direct + ambient) + gloss);
}
