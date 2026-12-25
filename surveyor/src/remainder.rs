//! What of a building's outline its parts leave uncovered.
//!
//! OpenStreetMap's Simple 3D Buildings asks for parts that fill their
//! outline (https://wiki.openstreetmap.org/wiki/Simple_3D_Buildings).
//! Often they do not: a map has a part for the tower and none for the
//! wing beside it. The rest of the outline is a building too, and shares
//! no ground with the parts.

use building::shape;
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};

/// An outline and its courtyards, in a plane, m (`shape::Plane`).
pub type Rings = Vec<Vec<[f64; 2]>>;

/// What is thinner than this is the difference between two mappers'
/// lines, or an eave, and not a wing, m. ESTIMATE: a covered walk is
/// wider.
const THIN: f64 = 2.0;
/// The least ground of a piece, m²: a small room. ESTIMATE.
const LEAST: f64 = 20.0;
/// Corners closer than this to the line between their neighbours are the
/// arithmetic's, m.
const STRAIGHT: f64 = 0.05;

/// The pieces of `outline` outside every one of `parts`.
pub fn pieces(outline: &Rings, parts: &[Rings]) -> Vec<Rings> {
    let covered: Rings = parts.iter().flatten().cloned().collect();
    let left = outline.overlay(&covered, OverlayRule::Difference, FillRule::NonZero);
    // Thin strips go where the shape is drawn in by half their width and
    // let out again; what is let out past a sharp corner goes with the
    // second cut.
    let by = |offset: f64| OutlineStyle::new(offset).line_join(LineJoin::Miter(0.3));
    let thick = left.outline(&by(-THIN / 2.0)).outline(&by(THIN / 2.0));
    thick
        .overlay(&left, OverlayRule::Intersect, FillRule::NonZero)
        .into_iter()
        .filter_map(|piece| {
            let mut rings = piece.iter().map(|r| shape::simplify(r, STRAIGHT));
            let outer = rings.next()??;
            Some(std::iter::once(outer).chain(rings.flatten()).collect::<Rings>())
        })
        .filter(|piece| shape::area(piece) >= LEAST)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rectangle(x: [f64; 2], y: [f64; 2]) -> Vec<[f64; 2]> {
        vec![[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]]
    }

    #[test]
    fn a_wing_without_a_part_is_left() {
        let outline = vec![rectangle([0.0, 60.0], [0.0, 20.0])];
        let left = pieces(&outline, &[vec![rectangle([0.0, 20.0], [0.0, 20.0])]]);
        assert_eq!(left.len(), 1);
        assert!((shape::area(&left[0]) - 800.0).abs() < 1.0, "{left:?}");
        assert_eq!(left[0][0].len(), 4);
    }

    #[test]
    fn a_strip_beside_the_parts_is_not() {
        let outline = vec![rectangle([0.0, 60.0], [0.0, 20.0])];
        assert!(pieces(&outline, &[vec![rectangle([0.5, 59.0], [1.0, 19.5])]]).is_empty());
    }

    #[test]
    fn a_courtyard_stays_open() {
        let mut court = rectangle([20.0, 40.0], [20.0, 40.0]);
        court.reverse();
        let outline = vec![rectangle([0.0, 60.0], [0.0, 60.0]), court];
        let left = pieces(&outline, &[vec![rectangle([0.0, 60.0], [45.0, 60.0])]]);
        assert_eq!(left.len(), 1);
        assert!((shape::area(&left[0]) - (60.0 * 45.0 - 400.0)).abs() < 1.0, "{left:?}");
    }
}
