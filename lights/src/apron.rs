//! What the masts of floodlights over an airport's apron light, worked
//! out once for the whole apron: the light at the ground, on a grid. The
//! renderer keeps it as a table and lights with it the pavement, what
//! stands on it and the aircraft (`render::floodlight`), at the same cost
//! for one mast as for fifty.

use glam::{DVec2, DVec3, Vec3};

use crate::{Colour, Fixture, Set, fixture::roadway, ground_axes};

/// The cells across a field and along it: a large airport's aprons are
/// longer than they are wide, and a cell is to be small against a mast.
pub const ACROSS: usize = 256;
pub const ALONG: usize = 512;

/// How far from a mast its light is counted, in heights of the mast, and
/// where it begins to fade to nothing there. A level surface at the first
/// gets a three-hundredth of what one under the mast gets.
const REACH: f64 = 6.0;
const FADE: f64 = 4.0;

/// The light of an apron's masts.
#[derive(Clone, Debug, PartialEq)]
pub struct Apron {
    /// A corner, on the ground, ECEF, and the level axes from it: the
    /// second the way the masts are strung out.
    pub corner: DVec3,
    pub across: DVec3,
    pub along: DVec3,
    pub up: DVec3,
    /// How far it goes across and along, m.
    pub size: DVec2,
    /// How high the lamps are above the ground, m: the mean.
    pub height: f64,
    /// The white of the lamps, linear sRGB of luminance 1.
    pub colour: Vec3,
    /// `ALONG` rows of `ACROSS` cells from the corner, their values at
    /// their middles, lx: on level ground; the parts across and along of
    /// the light that comes from the side, as a wall that
    /// faces it gets it; and what of that light comes from ways that
    /// cancel in those parts.
    pub cells: Vec<[f32; 4]>,
}

impl Apron {
    /// The light of the floodlights among `set`: none without any.
    pub fn of(set: &Set) -> Option<Apron> {
        let masts: Vec<(DVec3, f64, f64, f32)> = set
            .lights
            .iter()
            .filter_map(|l| match l.fixture {
                Fixture::Floodlight { lumens, kelvin } => Some((DVec3::from_array(l.at), f64::from(l.mount), f64::from(lumens), kelvin)),
                _ => None,
            })
            .collect();
        let count = masts.len() as f64;
        let &(first, _, _, kelvin) = masts.first()?;
        let [north, _, up] = ground_axes(first, 0.0);
        let east = north.cross(up);
        // The masts' main axis: the greater of their covariance's.
        let flat: Vec<DVec2> = masts.iter().map(|m| DVec2::new((m.0 - first).dot(east), (m.0 - first).dot(north))).collect();
        let middle = flat.iter().sum::<DVec2>() / count;
        let [xx, xy, yy] = flat.iter().map(|p| *p - middle).fold([0.0; 3], |[xx, xy, yy], d| [xx + d.x * d.x, xy + d.x * d.y, yy + d.y * d.y]);
        let (s, c) = (0.5 * (2.0 * xy).atan2(xx - yy)).sin_cos();
        let (along, across) = (east * c + north * s, east * s - north * c);
        let place = |at: DVec3| DVec3::new((at - first).dot(across), (at - first).dot(along), (at - first).dot(up));
        let height = masts.iter().map(|m| m.1).sum::<f64>() / count;
        let ground = masts.iter().map(|m| place(m.0).z - m.1).sum::<f64>() / count;
        let (low, high) = masts.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(low, high), m| {
            let (at, reach) = (place(m.0).truncate(), DVec2::splat(m.1 * REACH));
            (low.min(at - reach), high.max(at + reach))
        });
        let size = high - low;
        let cells = DVec2::new(ACROSS as f64, ALONG as f64);
        let cell = size / cells;
        // Each mast's light on the cells in its reach.
        let mut sums = vec![[0.0f64; 4]; ACROSS * ALONG];
        for &(at, mount, lumens, _) in &masts {
            let mast = place(at).truncate() - low;
            let reach = mount * REACH;
            let from = ((mast - reach) / cell).floor().max(DVec2::ZERO);
            let to = ((mast + reach) / cell).ceil().min(cells);
            for row in from.y as usize..to.y as usize {
                for column in from.x as usize..to.x as usize {
                    let toward = mast - (DVec2::new(column as f64, row as f64) + 0.5) * cell;
                    let off = toward.length();
                    let d2 = off * off + mount * mount;
                    let fade = ((REACH - off / mount) / (REACH - FADE)).clamp(0.0, 1.0);
                    // What a surface that faces the mast gets, and its
                    // parts on level ground and on a wall.
                    let light = roadway(lumens, off.atan2(mount)) / d2 * fade * fade * (3.0 - 2.0 * fade);
                    let side = light * off / d2.sqrt();
                    let way = toward.normalize_or_zero() * side;
                    let sum = &mut sums[row * ACROSS + column];
                    for (sum, by) in sum.iter_mut().zip([light * mount / d2.sqrt(), way.x, way.y, side]) {
                        *sum += by;
                    }
                }
            }
        }
        let cells = sums.into_iter().map(|[level, x, y, side]| [level as f32, x as f32, y as f32, (side - x.hypot(y)).max(0.0) as f32]).collect();
        Some(Apron { corner: first + across * low.x + along * low.y + up * ground, across, along, up, size, height, colour: Colour::White { kelvin }.rgb(), cells })
    }

    /// The light on level ground at a place, ECEF, lx, as the renderer
    /// reads it: between the cells' middles.
    pub fn level(&self, at: DVec3) -> f64 {
        let p = at - self.corner;
        let last = DVec2::new((ACROSS - 1) as f64, (ALONG - 1) as f64);
        let c = DVec2::new(p.dot(self.across), p.dot(self.along)) / self.size * (last + 1.0) - 0.5;
        if c.cmplt(DVec2::ZERO).any() || c.cmpgt(last).any() {
            return 0.0;
        }
        let (f, i) = (c.fract(), c.floor().as_uvec2());
        let cell = |x: u32, y: u32| f64::from(self.cells[((i.y + y) as usize).min(ALONG - 1) * ACROSS + ((i.x + x) as usize).min(ACROSS - 1)][0]);
        (cell(0, 0) * (1.0 - f.x) + cell(1, 0) * f.x) * (1.0 - f.y) + (cell(0, 1) * (1.0 - f.x) + cell(1, 1) * f.x) * f.y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Light;

    /// What one mast lights holds its lumens, but for those that fall
    /// beyond its reach.
    #[test]
    fn a_masts_light_falls_on_the_ground() {
        let at = DVec3::new(-2_700_000.0, -4_290_000.0, 3_860_000.0);
        let mast = Light { what: "floodlight".into(), at: at.to_array(), ground: false, mount: 25.0, facing: 0.0, fixture: Fixture::Floodlight { lumens: 200_000.0, kelvin: 4000.0 }, phase: 0.0 };
        let set = Set { format: crate::FORMAT, name: String::new(), attribution: Vec::new(), sources: Vec::new(), lights: vec![mast] };
        let apron = Apron::of(&set).unwrap();
        let area = apron.size.x * apron.size.y / (ACROSS * ALONG) as f64;
        let lumens: f64 = apron.cells.iter().map(|c| f64::from(c[0]) * area).sum();
        assert!((0.9..1.0).contains(&(lumens / 200_000.0)), "{lumens} lm");
        // Straight below: the intensity over the height squared.
        let below = apron.level(at);
        assert!((below / (roadway(200_000.0, 0.0) / 625.0) - 1.0).abs() < 0.01, "{below} lx");
        assert_eq!(Apron::of(&Set { lights: Vec::new(), ..set }), None);
    }
}
