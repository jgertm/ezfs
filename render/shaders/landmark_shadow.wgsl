// The landmarks from the sun, into one cascade of their shadow maps
// (render/src/shadow.rs). The bridges' cascade is the instance drawn;
// the landmarks' is given every instance alike (`cascade_numbers`), and
// a placed landmark's instance says whose it is, its slot among the
// arena's parts in `ordinal`, so that landmarks of one prototype are
// drawn in one draw from the indices of one of them.
//
// A part thinner than a texel is widened to one, as landmark.wgsl widens
// it to a pixel, so that it is drawn the same whatever the map's texels
// do, and is drawn as much fainter: not into the depth, which is all or
// nothing, but into the map's cover, a share of the sunlight let
// through, multiplied over every faint part in front of the nearest
// whole one. So the shadow of a pole 20 km off is a faint band, as its
// picture is a faint line, and neither flickers. Two draws: the parts
// drawn whole, into the depth; then, with FADED, the faint ones, tested
// against that depth and not writing it. Both draw every triangle, and
// each leaves out the fragments that are the other's.

struct ShadowOut {
    // The same in both draws, so that a fragment of a whole part is
    // exactly at the depth the first wrote and the second leaves it out.
    @builtin(position) @invariant clip: vec4f,
    @location(0) cover: f32,
}

// The cover above which a part is drawn whole.
const WHOLE = 0.999;

@vertex
#if PLACED
fn vs(raw: VsIn, p: Placement, @location(11) cascade: u32) -> ShadowOut {
    var in = placed_vertex(raw, p);
    if p.scale.x != 0.0 {
        in.material = (in.material & 255u) | (p.ordinal << 8u);
    }
#else
fn vs(in: VsIn, @builtin(instance_index) cascade: u32) -> ShadowOut {
#endif
#if WHOLE_TREES
    // `Draw::TreesShadow` has no parts to leave out by a `discard`, without
    // which the GPU writes depth several times as fast: a tree casts whole
    // or, narrower than a texel, not at all.
    if 2.0 * p.scale.x < cascades.cascades[cascade].texel.x {
        return ShadowOut(vec4f(2.0, 2.0, 0.5, 1.0), 0.0);
    }
#endif
    // A tunnel's inside casts no shadow: its shell already shades it.
    let own = in.material & 255u;
    if own >= 96u && own <= 98u {
        return ShadowOut(vec4f(2.0, 2.0, 0.5, 1.0), 0.0);
    }
    let sight = -frame.sun_dir.xyz;
    let aside = normalize(cross(sight, frame.cam_up.xyz + vec3f(1e-6, 2e-6, 0.0)));
    let w = widened(in, sight, cascades.cascades[cascade].texel.x, aside);
    var clip = cascades.cascades[cascade].light * vec4f(in.position + landmark_offset(in.material >> 8u) + w.moved, 1.0);
    // Whatever is in front of the map's cube, towards the sun, is drawn
    // on its face: it is in front of everything the map shades.
    clip.z = max(clip.z, 0.0);
    return ShadowOut(clip, w.cover);
}

// `Draw::BuildingsShadow` and `Draw::LandmarkWholeShadow` have only parts
// that are drawn whole.
#if DEPTH_ALONE
@fragment
fn fs() -> @location(0) vec4f {
    return vec4f(1.0);
}
#else
@fragment
fn fs(in: ShadowOut) -> @location(0) vec4f {
#if FADED
    if in.cover >= WHOLE {
        discard;
    }
    return vec4f(1.0 - in.cover);
#else
    if in.cover < WHOLE {
        discard;
    }
    return vec4f(1.0);
#endif
}
#endif
