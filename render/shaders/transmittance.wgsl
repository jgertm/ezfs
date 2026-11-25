// The transmittance table: from each height towards the top of the
// atmosphere at each angle above the horizon. Filled once.

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let hm = transmittance_at(at.xy / TRANSMITTANCE_SIZE);
    let r = R_TABLES + hm.x;
    let mu = hm.y;
    let length = max(to_sphere(r, mu, R_TABLES + top_height()), 0.0);
    // The optical depth, by the midpoint rule.
    let steps = 64u;
    let dt = length / f32(steps);
    var depth = vec3f(0.0);
    for (var i = 0u; i < steps; i++) {
        let t = (f32(i) + 0.5) * dt;
        let height = sqrt(t * t + 2.0 * r * mu * t + r * r) - R_TABLES;
        depth += medium(height).extinction * dt;
    }
    return vec4f(exp(-depth), 1.0);
}
