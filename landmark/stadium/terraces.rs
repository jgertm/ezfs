//! Independent grandstands beside a field or track. Each surveyed tier is a
//! plane across a whole structural side, clipped to its mapped footprint.
use super::{Builder, soccer::Soccer};
use building::shape;
use glam::DVec2;
use landmark_format::mesh::material;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Terraces {
    panels: Vec<Panel>,
    pitch: Vec<DVec2>,
    screen: Option<(DVec2, DVec2, f64, f64)>,
    screen_columns: Vec<super::Column>,
    field_plane: f64,
    soccer: Option<Soccer>,
    track: Option<[Vec<DVec2>; 2]>,
}
#[derive(Deserialize)]
struct Panel {
    ring: Vec<DVec2>,
    // Height in the local plane at (east, north) is offset + gradient · xy.
    gradient: DVec2,
    offset: f64,
    floor: Option<f64>,
    finish: Finish,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Finish {
    Aluminum,
    Blue,
    Roof,
    Concrete,
}
impl Panel {
    fn draw(&self, out: &mut Builder, tolerance: f64) -> Result<(), String> {
        let ring = self.ring.iter().map(|p| p.to_array()).collect::<Vec<_>>();
        let Some(mut simple) = shape::simplify(&ring, tolerance.min(2.)) else {
            return Ok(());
        };
        if shape::signed_area2(&simple) < 0. {
            simple.reverse()
        }
        let rim = simple
            .iter()
            .map(|&p| {
                let xy = DVec2::from_array(p);
                xy.extend(self.offset + self.gradient.dot(xy))
            })
            .collect::<Vec<_>>();
        let mat = match self.finish {
            Finish::Aluminum => material::BENCH_SEATING,
            Finish::Blue => material::BLUE_SEATING,
            Finish::Roof => material::CANOPY_METAL,
            Finish::Concrete => material::FORMED_CONCRETE,
        };
        let lo = self.ring.iter().copied().reduce(DVec2::min).unwrap();
        let hi = self.ring.iter().copied().reduce(DVec2::max).unwrap();
        let size = (hi - lo).min_element() * 0.5;
        for t in shape::triangulate(&[simple])?.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| rim[i as usize]);
            out.skin([a, b, c, c], mat, [size, size]);
        }
        if let Some(base) = self.floor {
            for (&a, &b) in rim.iter().zip(rim.iter().cycle().skip(1)) {
                out.panel(
                    [a.truncate().extend(base), b.truncate().extend(base), a, b],
                    material::FORMED_CONCRETE,
                );
            }
        }
        Ok(())
    }
}
impl Terraces {
    fn distant(&self, out: &mut Builder, outer: &[DVec2], z: f64, tol: f64) -> Result<(), String> {
        out.surface(outer, None, z, material::FILL)?;
        for panel in &self.panels {
            panel.draw(out, tol)?
        }
        Ok(())
    }
    pub(super) fn draw(&self, out: &mut Builder, tol: f64) -> Result<(), String> {
        if let Some((a, b, lo, hi)) = self.screen
            && hi - lo > tol
        {
            for (a, b) in [(a, b), (b, a)] {
                out.panel(
                    [a.extend(lo), b.extend(lo), a.extend(hi), b.extend(hi)],
                    material::ROOFING,
                );
            }
        }
        out.columns(&self.screen_columns, tol)?;
        let z = self.field_plane;
        // Simplify the track and its infield together. At distances where the
        // two boundaries would coincide, only the grass oval remains.
        let simplified = self.track.as_ref().map(|rings| {
            rings.each_ref().map(|ring| {
                let xy = ring.iter().map(|p| p.to_array()).collect::<Vec<_>>();
                shape::simplify(&xy, tol)
                    .unwrap_or(xy)
                    .into_iter()
                    .map(DVec2::from_array)
                    .collect::<Vec<_>>()
            })
        });
        let opening = if let Some([outer, inner]) = &simplified {
            if tol >= 10. {
                return self.distant(out, outer, z, tol);
            }
            out.surface(outer, Some(inner), z, material::TERRACOTTA)?;
            inner
        } else {
            &self.pitch
        };
        if let Some(s) = &self.soccer {
            s.draw(out, opening, z, tol)?
        } else {
            out.football(&self.pitch, z, tol, true)?
        }
        for panel in &self.panels {
            panel.draw(out, tol)?
        }
        Ok(())
    }
}
