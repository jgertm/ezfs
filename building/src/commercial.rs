//! Inferred profiles for ordinary mapped commercial buildings and tall
//! buildings with a known height. The survey opts in standalone buildings
//! whose roof geometry and finishes are unspecified.

use crate::record::Footprint;
use crate::tile::Part;
use crate::{Basis, Kind, Source};

pub fn eligible(f: &Footprint, basis: Basis, height: f64) -> bool {
    let surveyed_tower = matches!(f.kind, Kind::Other | Kind::Flats)
        && height >= 55.0
        && matches!(basis, Basis::Map | Basis::Levels | Basis::Lidar | Basis::Obstacle);
    (f.kind == Kind::Commercial || surveyed_tower)
        && matches!(f.source, Source::Way(_) | Source::Relation(_))
        && !f.part
        && !f.structure
        && !f.roof_known
        && f.roof_height.is_none()
        && f.roof_levels.is_none()
        && !crate::look::given(&f.style)
        && basis != Basis::Override
}

#[derive(Clone, Copy)]
pub(crate) enum Profile {
    GlassTower,
    MasonryTower,
    Office,
    Retail,
}

pub(crate) struct RoofDetail {
    pub inset: [[f32; 2]; 4],
    pub shoulder: f32,
    pub parapet: bool,
}

impl Profile {
    pub(crate) fn of(part: &Part) -> Option<Self> {
        if !part.commercial || !part.walls || part.roof != crate::Roof::Flat {
            return None;
        }
        Some(if part.height >= 55.0 {
            if crate::look::WALLS[part.wall as usize].form == crate::look::Form::Curtain {
                Self::GlassTower
            } else {
                Self::MasonryTower
            }
        } else if part.height >= 15.0 {
            Self::Office
        } else {
            Self::Retail
        })
    }

    /// Window modules share the existing day and night pattern and its
    /// glass fraction. Rescale its horizontal coordinate to change pitch.
    pub(crate) fn bay_scale(self) -> f32 {
        3.0 / match self {
            Self::GlassTower => 2.15,
            Self::MasonryTower => 2.55,
            Self::Office => 3.65,
            Self::Retail => 4.5,
        }
    }

    /// The upper ring, its shoulder or deck height, and whether the outer
    /// face ends at the parapet. Use convex quadrilaterals with room for
    /// the inset. Interpolation keeps the upper ring inside every edge.
    pub(crate) fn roof(self, part: &Part) -> Option<RoofDetail> {
        let [outline] = part.rings.as_slice() else { return None };
        let start = crate::mesh::rectangle(outline)?;
        if !crate::tile::convex(outline) {
            return None;
        }
        let corners: [glam::Vec2; 4] = std::array::from_fn(|i| glam::Vec2::from_array(outline[(start + i) % 4]));
        let short = corners[0].distance(corners[3]).min(corners[1].distance(corners[2]));
        let (min_width, drop) = match self {
            Self::GlassTower => (14.0, 4.5),
            Self::MasonryTower => (12.0, 3.2),
            Self::Office => (10.0, 2.8),
            Self::Retail => (8.0, 0.85),
        };
        if short < min_width || part.height < 3.0 {
            return None;
        }
        let parapet = matches!(self, Self::Retail);
        let upper = if parapet {
            let long = corners[0].distance(corners[1]).min(corners[2].distance(corners[3]));
            let (u, v) = (0.55 / long, 0.55 / short);
            [(u, v), (1.0 - u, v), (1.0 - u, 1.0 - v), (u, 1.0 - v)].map(|(u, v)| {
                corners[0].lerp(corners[1], u).lerp(corners[3].lerp(corners[2], u), v)
            })
        } else {
            let centre = corners.iter().sum::<glam::Vec2>() / 4.0;
            let (target, inset) = match self {
                Self::GlassTower => (centre, 0.4),
                Self::MasonryTower => (centre, 0.2),
                Self::Office => {
                    // Bias the penthouse to one side, continuously in the
                    // outline coordinates so near-square rings cannot flip it.
                    let span = corners.iter().map(|p| (p.y - centre.y).abs()).fold(0.0, f32::max);
                    let weighted = corners.iter().map(|p| (*p - centre) * ((p.y - centre.y) / span)).sum::<glam::Vec2>();
                    (centre + weighted / 8.0, 0.36)
                }
                Self::Retail => unreachable!(),
            };
            corners.map(|p| p.lerp(target, inset))
        };
        let inset = std::array::from_fn(|i| upper[(i + 4 - start) % 4].to_array());
        Some(RoofDetail { inset, shoulder: part.height - drop, parapet })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Roof, look};

    #[test]
    fn inference_defers_to_mapped_building_information() {
        let mut f = Footprint {
            source: Source::Way(1),
            kind: Kind::Commercial,
            roof: Roof::Flat,
            roof_known: false,
            rings: Vec::new(),
            height: None,
            levels: None,
            roof_height: None,
            roof_levels: None,
            part: false,
            structure: false,
            style: Default::default(),
        };
        assert!(eligible(&f, Basis::Map, 8.0));
        assert!(!eligible(&f, Basis::Override, 8.0));
        for mapped in [
            Footprint { part: true, ..f.clone() },
            Footprint { roof_known: true, ..f.clone() },
            Footprint { roof_levels: Some(1.0), ..f.clone() },
            Footprint { source: Source::Microsoft(0, 1), ..f.clone() },
            Footprint {
                style: look::Style { wall_colour: Some([100, 120, 150]), ..Default::default() },
                ..f.clone()
            },
        ] {
            assert!(!eligible(&mapped, Basis::Map, 75.0));
        }
        f.kind = Kind::Other;
        assert!(eligible(&f, Basis::Map, 75.0));
        assert!(!eligible(&f, Basis::Map, 20.0));
        assert!(!eligible(&f, Basis::MicrosoftFloor, 75.0));
    }
}
