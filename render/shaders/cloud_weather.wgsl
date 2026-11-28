// The weather map, drawn every frame: for each texel of its grid
// (`clouds::field::WeatherGrid`), how much of the sky each layer covers
// there, red for the first layer to alpha for the fourth. The march and
// the shadows read it between texels (`cloud_weather` in clouds.wgsl);
// `field::weather_texel` is the same on the CPU.
//
// Nubis's weather map has a cloud's type and height in it as well
// (Schneider, SIGGRAPH 2017): here they are each METAR layer's, the same
// everywhere, and the map has a channel for each layer.

// What texel `texel` holds: `field::weather_texel` of each layer.
fn cloud_weather_texel(texel: vec2f) -> vec4f {
    let n = clouds.grid_east.w;
    let ij = texel + 0.5 - 0.5 * n;
    let p = clouds.grid_origin.xyz + (clouds.grid_east.xyz * ij.x + clouds.grid_north.xyz * ij.y) * clouds.grid_origin.w;
    var covers = vec4f(0.0);
    for (var i = 0u; i < clouds.count.x; i++) {
        let l = clouds.layers[i];
        let cover = l.heights.z;
        if cover <= 0.0 || cover >= 1.0 {
            covers[i] = cover;
        } else {
            // At the layer's base above the grid's plane.
            let up = cross(clouds.grid_east.xyz, clouds.grid_north.xyz);
            covers[i] = cloud_local_cover(cover, cloud_map(l, p + up * l.heights.x));
        }
    }
    return covers;
}

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return cloud_weather_texel(floor(at.xy));
}
