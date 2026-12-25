//! The exterior seen on the ridge, at every delivered level.
use landmark::plan::Plan;

#[test]
fn mapped_shell_matches_the_published_size_class() {
    let dome = delivered::landmark("Mount Tamalpais West Peak");
    let plan = Plan::at(geodesy::from_ecef(dome.centre.into()));
    // Exterior diameter of an S57-73 shell from Canada W8485-226456/A,
    // Annex B. The map's roof outline has metre-scale digitising uncertainty.
    let published = 56.5 * 0.3048;
    for level in &dome.levels {
        let mesh = delivered::mesh(level);
        let points = mesh
            .vertices
            .iter()
            .filter(|v| v.material == 67)
            .map(|v| plan.of(mesh.origin + v.position.as_dvec3()));
        let (lo, hi) = points
            .map(|p| p.x)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                (lo.min(x), hi.max(x))
            });
        assert!(
            (hi - lo - published).abs() < 2.,
            "shell diameter {}",
            hi - lo
        );
    }
}
