//! Horseshoe vortices: the velocity they induce, which is how one part
//! of a wing feels the lift of every other part, and how the tail feels
//! the wing.
//!
//! Each strip of a lifting surface carries one horseshoe: a bound vortex
//! along the strip's quarter chord from `a` to `b`, and two trailing
//! vortices that leave its ends and run downstream for ever. With the
//! strip's circulation G (m^2/s), the lift on the strip is rho V G per
//! unit span, and the velocity all the horseshoes induce at a strip
//! tilts its local flow: that tilt is the induced drag, the loss of lift
//! towards the tips and the downwash at the tail. This is Prandtl's
//! lifting line in the numerical form of Phillips and Snyder ("Modern
//! adaptation of Prandtl's classic lifting-line theory", Journal of
//! Aircraft 37(4), 2000), whose equation for the induced velocity this
//! is. It holds for wings of moderate to high aspect ratio and little
//! sweep; a slender delta needs a lifting-surface method instead.

use glam::DVec3;

/// One horseshoe: the ends of its bound vortex, the direction its
/// trailing vortices leave in (a unit vector, downstream), and the radius
/// inside which its velocity field is smoothed.
#[derive(Clone, Copy, Debug)]
pub struct Horseshoe {
    pub a: DVec3,
    pub b: DVec3,
    pub downstream: DVec3,
    /// A point vortex's velocity grows without bound towards its line;
    /// a real one has a core. Inside this radius, m, the velocity falls
    /// to zero instead.
    pub core: f64,
}

const FOUR_PI: f64 = 4.0 * std::f64::consts::PI;

/// Velocity at `p` induced by a trailing vortex that starts at a point
/// `r` away from it (`r` is from the start to `p`) and runs downstream to
/// infinity, per unit circulation, for circulation directed downstream.
fn trailing(r: DVec3, downstream: DVec3, core2: f64) -> DVec3 {
    let length = r.length();
    let along = downstream.dot(r);
    let cross = downstream.cross(r);
    // Distance from the vortex line, squared.
    let h2 = cross.length_squared();
    // cross / (length (length - along)) is singular on the line
    // downstream of the start. With h2 = (length - along)(length + along)
    // it is cross (length + along) / (length h2), and the core takes the
    // singularity out of h2.
    cross * ((length + along) / (length * (h2 + core2)).max(f64::MIN_POSITIVE))
}

/// Velocity at `p` per unit circulation of the horseshoe, m/s per m^2/s.
/// With `skip_bound`, without the bound vortex: for a point on it.
pub fn induced(h: &Horseshoe, p: DVec3, skip_bound: bool) -> DVec3 {
    let (ra, rb) = (p - h.a, p - h.b);
    let core2 = h.core * h.core;
    // The circulation runs in along the leg at `a`, across, and out
    // along the leg at `b`.
    let legs = trailing(rb, h.downstream, core2) - trailing(ra, h.downstream, core2);
    if skip_bound {
        return legs / FOUR_PI;
    }
    let (la, lb) = (ra.length(), rb.length());
    let cross = ra.cross(rb);
    // Distance from the bound vortex's line, squared, for its core.
    let h2 = cross.length_squared() / (h.b - h.a).length_squared();
    let denominator = la * lb * (la * lb + ra.dot(rb));
    let bound = if denominator.abs() > 1e-12 {
        cross * ((la + lb) / denominator * h2 / (h2 + core2))
    } else {
        DVec3::ZERO
    };
    (legs + bound) / FOUR_PI
}

/// The horseshoe's mirror image in a plane: the plane's unit normal `n`
/// and a point's height above it given by `n . x + offset`. The image
/// carries the opposite circulation, which the caller applies; swapping
/// the ends does that here, so the image's induced velocity is added as
/// it comes.
pub fn image(h: &Horseshoe, n: DVec3, offset: f64) -> Horseshoe {
    let mirror = |x: DVec3| x - 2.0 * (n.dot(x) + offset) * n;
    Horseshoe {
        a: mirror(h.b),
        b: mirror(h.a),
        downstream: h.downstream - 2.0 * n.dot(h.downstream) * n,
        core: h.core,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wing(half_span: f64) -> Horseshoe {
        Horseshoe {
            a: DVec3::new(0.0, -half_span, 0.0),
            b: DVec3::new(0.0, half_span, 0.0),
            downstream: DVec3::NEG_X,
            core: 0.0,
        }
    }

    #[test]
    fn downwash_at_the_middle_of_the_bound_vortex() {
        // Two semi-infinite vortices a distance s either side: 1 / (4 pi s)
        // each, downwards (+z) for circulation that lifts (-z).
        let w = induced(&wing(2.0), DVec3::ZERO, true);
        assert!((w - DVec3::Z * (2.0 / (FOUR_PI * 2.0))).length() < 1e-15, "{w}");
    }

    #[test]
    fn far_downstream_the_downwash_doubles() {
        // Behind the wing the trailing vortices look infinite both ways.
        let w = induced(&wing(2.0), DVec3::new(-1e6, 0.0, 0.0), false);
        assert!((w.z - 4.0 / (FOUR_PI * 2.0)).abs() < 1e-9, "{w}");
        // Far upstream nothing is felt.
        assert!(induced(&wing(2.0), DVec3::new(1e6, 0.0, 0.0), false).length() < 1e-9);
    }

    #[test]
    fn bound_vortex_matches_biot_savart() {
        // Straight segment of length 2s seen from a distance d on its
        // perpendicular bisector: 2 s / (4 pi d sqrt(d^2 + s^2)). Ahead of
        // the wing the bound vortex pushes air up; the legs are far away
        // in angle and add their own, known, part.
        let (s, d) = (2.0f64, 0.5f64);
        let p = DVec3::new(0.0, 0.0, -d);
        let both = induced(&wing(s), p, false);
        let legs = induced(&wing(s), p, true);
        let bound = both - legs;
        let expected = 2.0 * s / (FOUR_PI * d * (d * d + s * s).sqrt());
        // Above the vortex the flow goes aft (-x): it circles the +y axis.
        assert!((bound - DVec3::NEG_X * expected).length() < 1e-12, "{bound}");
    }

    #[test]
    fn the_core_keeps_the_velocity_finite() {
        let h = Horseshoe { core: 0.1, ..wing(2.0) };
        // On a trailing vortex, and on the bound vortex's extension.
        for p in [DVec3::new(-3.0, 2.0, 0.0), DVec3::new(-3.0, 2.0, 1e-9), DVec3::new(0.0, 1.0, 1e-9)] {
            let w = induced(&h, p, false);
            assert!(w.is_finite() && w.length() < 10.0, "{p}: {w}");
        }
        // Away from the vortices the core changes nothing to speak of.
        let p = DVec3::new(-1.0, 0.3, 1.5);
        assert!((induced(&h, p, false) - induced(&wing(2.0), p, false)).length() < 1e-3);
    }

    #[test]
    fn a_mirror_image_cancels_the_flow_through_the_mirror() {
        // A wing one unit above the ground (z = 1 in body axes: down).
        let h = wing(2.0);
        let (n, offset) = (DVec3::NEG_Z, 1.0);
        let mirrored = image(&h, n, offset);
        for p in [DVec3::new(0.3, 0.5, 1.0), DVec3::new(-4.0, -1.0, 1.0), DVec3::new(1.0, 3.0, 1.0)] {
            let through = (induced(&h, p, false) + induced(&mirrored, p, false)).dot(n);
            assert!(through.abs() < 1e-12, "{p}: {through}");
        }
        // And at the wing it is an upwash: less downwash near the ground.
        assert!(induced(&mirrored, DVec3::ZERO, false).z < 0.0);
    }
}
