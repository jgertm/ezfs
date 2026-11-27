// The sky seen from the water, once: for water at each height and a
// light at each angle from its zenith, the light the air scatters
// towards the water from every direction above it, per lx of the
// light's illuminance outside the atmosphere. What a facet of a wave
// mirrors is read from it (`water_sky` in water.wgsl), for the sun and
// the moon alike. The sky view table cannot stand in for it: it is the
// sky from the camera, which from altitude is darker, bluer and has its
// horizon lower, and it does not follow the sun's height across water
// hundreds of kilometres wide.

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let texel = floor(at.xy);
    let tile = floor(texel / vec2f(WATER_SKY_AZIMUTHS, WATER_SKY_ZENITHS));
    let within = texel - tile * vec2f(WATER_SKY_AZIMUTHS, WATER_SKY_ZENITHS);
    let x_phi = within.x / (WATER_SKY_AZIMUTHS - 1.0);
    let x_mu = within.y / (WATER_SKY_ZENITHS - 1.0);
    let x_s = tile.x / (WATER_SKY_LIGHTS - 1.0);
    let x_h = tile.y / (WATER_SKY_HEIGHTS - 1.0);
    let phi = PI * x_phi * x_phi;
    let mu = x_mu * x_mu;
    let t = 2.0 * x_s - 1.0;
    let mu_s = sign(t) * t * t;
    let height = WATER_SKY_TOP * x_h * x_h;
    let nu = mu * mu_s + sqrt(max((1.0 - mu * mu) * (1.0 - mu_s * mu_s), 0.0)) * cos(phi);
    let r = R_TABLES + max(height, 1.0);
    let light = Light(mu_s, nu, WATER_SKY_LIGHT_RADIUS);
    let path = through_air(r, mu, R_TABLES);
    let g = march(r, mu, max(path.y - path.x, 0.0), R_TABLES, light, light, 32u, false, false);
    return vec4f(colour(g.first) * WATER_SKY_SCALE, 1.0);
}
