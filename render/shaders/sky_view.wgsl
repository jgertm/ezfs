// The sky seen from the camera, every frame: Hillaire's sky-view table
// (2020, section 5.3), here around the full circle of azimuth, since
// the moon breaks the sky's symmetry about the sun. Below the horizon
// it holds the ground at sea level, lit and seen through the air, which
// is what is seen where no terrain is drawn.

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let dir = sky_view_dir(at.xy / SKY_VIEW_SIZE);
    let luminance = along(dir, 1e12, 32u, true).added;
    return vec4f(luminance * frame.exposure.x, 1.0);
}
