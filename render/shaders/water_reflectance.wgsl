// The share of an even sky the sea reflects, once: for each angle of
// view and spread of the slopes, the facets seen, each mirroring with
// its own Fresnel reflectance what the waves around it do not hide,
// summed over the slopes by brute force as water::reflectance does.
// The quadrature in `water_surface` spreads the sky it mirrors; this
// sets how much of it, which a few nodes cannot get right near grazing
// incidence, where the waves hide what each other mirrors.
//
// The slopes are taken as even in every direction, with the variance
// they have along the line of sight: water.rs shows that is within 1%
// of the uneven slopes' share over every wind and view.

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let uv = at.xy / WATER_REFLECTANCE_SIZE;
    let root = unit_from_texel(uv.x, WATER_REFLECTANCE_SIZE.x);
    let v_z = max(root * root, 1e-4);
    let x_s = unit_from_texel(uv.y, WATER_REFLECTANCE_SIZE.y);
    let variance = max(WATER_SLOPES_TOP * x_s * x_s, 1e-4);
    let up = vec3f(0.0, 0.0, 1.0);
    let wu = vec3f(1.0, 0.0, 0.0);
    let wc = vec3f(0.0, 1.0, 0.0);
    let slopes = vec2f(variance);
    let v = vec3f(sqrt(max(1.0 - v_z * v_z, 0.0)), 0.0, v_z);
    let lambda_v = water_lambda(v, up, wu, wc, slopes);
    let sigma = sqrt(variance);
    let steps = 64u;
    let reach = 5.0;
    let dx = 2.0 * reach / f32(steps);
    var sum = 0.0;
    for (var i = 0u; i < steps; i++) {
        let x = (-reach + (f32(i) + 0.5) * dx) * sigma;
        for (var j = 0u; j < steps; j++) {
            let y = (-reach + (f32(j) + 0.5) * dx) * sigma;
            let seen = v_z - x * v.x;
            let m = normalize(vec3f(-x, -y, 1.0));
            let v_m = dot(v, m);
            let r = 2.0 * v_m * m - v;
            if seen > 0.0 && r.z > 0.0 {
                let p = exp(-0.5 * (x * x + y * y) / variance) / (2.0 * PI) * dx * dx;
                let g2 = 1.0 / (1.0 + lambda_v + water_lambda(r, up, wu, wc, slopes));
                sum += p * seen * water_fresnel(v_m) * g2;
            }
        }
    }
    return vec4f(sum / v_z, 0.0, 0.0, 1.0);
}
