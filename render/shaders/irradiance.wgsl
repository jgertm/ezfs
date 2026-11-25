// The sky's illuminance on level ground, Bruneton's irradiance table
// made from Hillaire's scattering: for each height and sun angle, the
// light the sky sends down, summed over the hemisphere above. Filled
// once, after the multiple scattering.

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let uv = at.xy / IRRADIANCE_SIZE;
    let mu_s = unit_from_texel(uv.x, IRRADIANCE_SIZE.x) * 2.0 - 1.0;
    let height = unit_from_texel(uv.y, IRRADIANCE_SIZE.y) * top_height();
    let r = R_TABLES + max(height, 1.0);
    let sin_s = sqrt(max(1.0 - mu_s * mu_s, 0.0));
    let rings = 8u;
    let segments = 16u;
    let d_theta = 0.5 * PI / f32(rings);
    let d_phi = 2.0 * PI / f32(segments);
    var irradiance = vec3f(0.0);
    for (var i = 0u; i < rings; i++) {
        let theta = (f32(i) + 0.5) * d_theta;
        let mu = cos(theta);
        for (var j = 0u; j < segments; j++) {
            let phi = (f32(j) + 0.5) * d_phi;
            let nu = sin(theta) * cos(phi) * sin_s + mu * mu_s;
            let sun = Light(mu_s, nu, 0.0);
            let path = through_air(r, mu, R_TABLES);
            let g = march(r, mu, max(path.y - path.x, 0.0), R_TABLES, sun, sun, 16u, false);
            irradiance += g.first * mu * sin(theta) * d_theta * d_phi;
        }
    }
    return vec4f(irradiance, 1.0);
}
