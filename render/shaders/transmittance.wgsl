// The transmittance table: from each height towards the top of the
// atmosphere at each angle above the horizon, two tiles side by side:
// the colour of the sunlight that comes through, and the columns of air,
// aerosol and ozone it comes through, km at a density of 1. Filled once.

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let tile = floor(at.x / TRANSMITTANCE_SIZE.x);
    let hm = transmittance_at(vec2f(at.x - tile * TRANSMITTANCE_SIZE.x, at.y) / TRANSMITTANCE_SIZE);
    let r = R_TABLES + hm.x;
    let mu = hm.y;
    let length = max(to_sphere(r, mu, R_TABLES + top_height()), 0.0);
    // The columns, by the midpoint rule.
    let steps = 64u;
    let dt = length / f32(steps);
    var columns = vec3f(0.0);
    for (var i = 0u; i < steps; i++) {
        let t = (f32(i) + 0.5) * dt;
        let height = sqrt(t * t + 2.0 * r * mu * t + r * r) - R_TABLES;
        columns += densities(height) * dt;
    }
    if tile > 0.5 {
        return vec4f(columns / 1000.0, 1.0);
    }
    return vec4f(colour(through_columns(columns)), 1.0);
}
