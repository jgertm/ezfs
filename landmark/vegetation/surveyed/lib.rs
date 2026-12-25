//! Trees measured from a survey, and the ground on which they replace the
//! estimated trees of the region. `surveyor/src/crowns.rs` writes them and
//! `landmark/vegetation/regional.rs` places them in the regional tiles.
use serde::{Deserialize, Serialize};

/// Metres in a degree of latitude, mean of the WGS 84 meridian.
const DEGREE: f64 = 111_132.954;

/// What a tree is. Each kind is one crown shape of the regional trees
/// (`write_levels`, landmark/vegetation/main.rs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Palm,
    Redwood,
    Eucalyptus,
    Conifer,
    LiveOak,
    Broadleaf,
    /// A clump of columns, or of pads.
    Cactus,
    /// A rosette of blades: agaves, yuccas and aloes.
    Agave,
}

/// How the kind of a tree is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// The map names it.
    Mapped,
    /// The survey shows it: the crown's shape and place leave one kind.
    Measured,
    /// A rule of the area gives the most likely kind.
    Estimated,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tree {
    /// The middle of the crown, degrees.
    pub lat: f64,
    pub lon: f64,
    /// The top above the ground, m.
    pub height: f64,
    /// The radius of a circle with the crown's area, m.
    pub radius: f64,
    pub kind: Kind,
    pub basis: Basis,
}

/// A part of the ground, degrees of latitude and longitude.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// A closed ring.
    Ring(Vec<[f64; 2]>),
    /// All within `half` metres of a line.
    Strip { line: Vec<[f64; 2]>, half: f64 },
}

impl Shape {
    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        let east = DEGREE * lat.to_radians().cos();
        let at = |p: &[f64; 2]| [(p[1] - lon) * east, (p[0] - lat) * DEGREE];
        match self {
            Shape::Ring(ring) => ring.iter().zip(ring.iter().cycle().skip(1)).fold(false, |inside, (a, b)| {
                let (a, b) = (at(a), at(b));
                inside ^ ((a[1] > 0.) != (b[1] > 0.) && 0. < a[0] - a[1] * (b[0] - a[0]) / (b[1] - a[1]))
            }),
            Shape::Strip { line, half } => line.windows(2).any(|w| {
                let (a, b) = (at(&w[0]), at(&w[1]));
                let d = [b[0] - a[0], b[1] - a[1]];
                let t = (-(a[0] * d[0] + a[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-9)).clamp(0., 1.);
                (a[0] + t * d[0]).hypot(a[1] + t * d[1]) <= *half
            }),
        }
    }
}

/// The ground that a survey of trees covers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    pub include: Vec<Shape>,
    pub exclude: Vec<Shape>,
}

impl Mask {
    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        let any = |shapes: &[Shape]| shapes.iter().any(|s| s.contains(lat, lon));
        any(&self.include) && !any(&self.exclude)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trees {
    pub name: String,
    pub attribution: Vec<String>,
    /// No estimated tree stands here.
    pub mask: Mask,
    pub trees: Vec<Tree>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mask_holds_its_ground_and_not_what_it_leaves_out() {
        let square = |lat: f64, lon: f64, half: f64| Shape::Ring([(-1., -1.), (-1., 1.), (1., 1.), (1., -1.)].map(|(a, b)| [lat + a * half, lon + b * half]).to_vec());
        let mask = Mask {
            include: vec![square(37., -122., 0.01), Shape::Strip { line: vec![[37.02, -122.01], [37.02, -121.99]], half: 20. }],
            exclude: vec![square(37., -122., 0.001)],
        };
        assert!(mask.contains(37.005, -122.005));
        assert!(!mask.contains(37., -122.));
        assert!(!mask.contains(37.011, -122.));
        let metre = 1. / DEGREE;
        assert!(mask.contains(37.02 + 19. * metre, -122.));
        assert!(!mask.contains(37.02 + 21. * metre, -122.));
    }
}
