//! The wings, the tail and the fin: a few sections of each, measured on all
//! that is part of it, and a skin over them.

use glam::{Vec2, Vec3};
use landmark_format::mesh::{FaceVertex, Faces, Section};

use crate::{
    sky,
    surface::{Builder, Painted, Slice},
};

/// Which way a surface goes out: a wing to the left (1) or the right (-1), or
/// a fin up.
#[derive(Clone, Copy, Debug)]
pub enum Way {
    Side(f32),
    Up,
}

impl Way {
    /// The axis that it goes out along, and that across its thickness.
    fn axes(self) -> [usize; 2] {
        match self { Way::Side(_) => [1, 2], Way::Up => [2, 1] }
    }

    fn sense(self) -> f32 {
        match self { Way::Side(side) => side, Way::Up => 1.0 }
    }

    fn place(self, out: f32, x: f32, thick: f32) -> Vec3 {
        match self { Way::Side(side) => Vec3::new(x, side * out, thick), Way::Up => Vec3::new(x, thick, out) }
    }
}

/// A section across a surface.
#[derive(Clone, Copy, Debug)]
pub struct Chord {
    pub out: f32,
    /// The leading and the trailing edge: how far forward, and how high.
    pub lead: Vec2,
    pub trail: Vec2,
}

impl Chord {
    /// Where the leading edge (0) or the trailing one (1) is.
    fn edge(&self, way: Way, which: usize) -> Vec3 {
        let at = [self.lead, self.trail][which];
        way.place(self.out, at.x, at.y)
    }
}

/// How far a place is from a line's piece.
pub fn off(from: Vec3, to: Vec3, at: Vec3) -> f32 {
    let along = to - from;
    let t = ((at - from).dot(along) / along.length_squared().max(1e-12)).clamp(0.0, 1.0);
    at.distance(from + along * t)
}

/// Those `held` and the fewest others that the edges stay within `tolerance`
/// of.
fn fewer(all: &[Chord], mut held: Vec<usize>, way: Way, tolerance: f32) -> Vec<Chord> {
    loop {
        let worst = held.windows(2).flat_map(|pair| {
            let (a, b) = (&all[pair[0]], &all[pair[1]]);
            (pair[0] + 1..pair[1]).map(move |n| {
                (off(a.edge(way, 0), b.edge(way, 0), all[n].edge(way, 0)).max(off(a.edge(way, 1), b.edge(way, 1), all[n].edge(way, 1))), n)
            })
        }).max_by(|a, b| a.0.total_cmp(&b.0));
        match worst {
            Some((off, n)) if off > tolerance => {
                held.push(n);
                held.sort_unstable();
            }
            _ => return held.into_iter().map(|n| all[n]).collect(),
        }
    }
}

pub struct Foil {
    /// How the names of its nodes begin.
    names: &'static [&'static str],
    faces: Vec<Painted>,
    way: Way,
    pub chords: Vec<Chord>,
}

/// The sections that a surface is measured at.
const SECTIONS: usize = 160;

impl Foil {
    pub fn of(names: &'static [&'static str], faces: Vec<Painted>, way: Way) -> Foil {
        let axis = way.axes()[0];
        let (from, to) = faces.iter().flat_map(|(f, _)| f.at).map(|p| p[axis] * way.sense()).fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
        let from = if matches!(way, Way::Side(_)) { from.max(0.0) } else { from };
        let foil = Foil { names, faces, way, chords: Vec::new() };
        let chords = laps::parallel::map_range(SECTIONS, |n| {
            // The tip's own section, but for a millimetre.
            let t = n as f32 / (SECTIONS - 1) as f32;
            foil.chord(from + 0.001 + (to - from - 0.002) * t)
        });
        Foil { chords: chords.into_iter().flatten().collect(), ..foil }
    }

    fn slice(&self, out: f32) -> Slice {
        let [axis, thick] = self.way.axes();
        Slice::of(self.faces.iter(), axis, out * self.way.sense(), [0, thick])
    }

    fn chord(&self, out: f32) -> Option<Chord> {
        let slice = self.slice(out);
        let [low, high] = slice.bounds();
        let length = high.x - low.x;
        let edge = |x: f32| slice.column(x).map(|[a, b]| Vec2::new(x, (a.0 + b.0) / 2.0));
        (!slice.is_empty() && length > 1e-3).then_some(())?;
        let (lead, trail) = (edge(high.x - 0.004 * length)?, edge(low.x + 0.004 * length)?);
        Some(Chord { out, lead: Vec2::new(high.x, lead.y), trail: Vec2::new(low.x, trail.y) })
    }

    /// The sections with their edges carried across notches narrower than
    /// about three times `tolerance` or a thirtieth of its height: a fin has
    /// one under the rudder, where a section would open a slit through it.
    fn closed(&self, tolerance: f32) -> Vec<Chord> {
        let all = &self.chords;
        if !matches!(self.way, Way::Up) {
            return all.clone();
        }
        let tolerance = tolerance.max((all[all.len() - 1].out - all[0].out) / 100.0);
        let ends = all[0].out..all[all.len() - 1].out - 3.0 * tolerance;
        let near = |n: usize| all.iter().filter(move |c| (c.out - all[n].out).abs() <= 1.5 * tolerance);
        let wide: Vec<[f32; 2]> = (0..all.len()).map(|n| [near(n).map(|c| c.lead.x).fold(f32::NEG_INFINITY, f32::max), near(n).map(|c| c.trail.x).fold(f32::INFINITY, f32::min)]).collect();
        all.iter().map(|c| {
            if !ends.contains(&c.out) {
                return *c;
            }
            let about = || all.iter().zip(&wide).filter(|(o, _)| (o.out - c.out).abs() <= 1.5 * tolerance).map(|(_, w)| w);
            let (lead, trail) = (about().map(|w| w[0]).fold(f32::INFINITY, f32::min), about().map(|w| w[1]).fold(f32::NEG_INFINITY, f32::max));
            Chord { lead: Vec2::new(lead, c.lead.y), trail: Vec2::new(trail, c.trail.y), ..*c }
        }).collect()
    }

    /// The fewest of the sections that the edges stay within `tolerance` of;
    /// with `paint`, also those where the paint changes.
    pub fn picked(&self, tolerance: f32, paint: bool) -> Vec<Chord> {
        let all = &self.closed(tolerance);
        let last = all.len() - 1;
        let mut held = vec![0, last];
        if paint {
            let finish = |n: usize| {
                let c = &all[n];
                self.slice(c.out).column(c.lead.x + 0.5 * (c.trail.x - c.lead.x)).map(|[a, b]| (a.1, b.1))
            };
            let finishes = laps::parallel::map_range(all.len(), finish);
            // Not a mark or a gap narrower than what the level shows.
            let narrow = 2.0 * tolerance;
            let mut from = 0;
            for n in 1..=last {
                if finishes[n] != finishes[from] {
                    if all[n].out - all[from].out > narrow && from > 0 {
                        held.push(from);
                    }
                    from = n;
                }
            }
            if from > 0 && all[last].out - all[from].out > narrow {
                held.push(from);
            }
        }
        held.sort_unstable();
        held.dedup();
        fewer(all, held, self.way, tolerance)
    }

    /// The skin over some sections. `shares` are the places along the chord
    /// between its edges.
    pub fn faces(&self, chords: &[Chord], shares: &[f32]) -> Faces {
        self.within(chords, shares, 0.0)
    }

    /// The same, `deep` under the surface at the places between its edges.
    fn within(&self, chords: &[Chord], shares: &[f32], deep: f32) -> Faces {
        let reach = (chords[chords.len() - 1].out - chords[0].out) / 2.0;
        let mut out = Builder::default();
        // From the leading edge to the trailing one, over and then under.
        let measured: Vec<[Vec<Vec2>; 2]> = chords.iter().map(|c| {
            let slice = self.slice(c.out);
            [0, 1].map(|side| {
                let between = shares.iter().map(|&share| {
                    let x = c.lead.x + share * (c.trail.x - c.lead.x);
                    let straight = c.lead.y + share * (c.trail.y - c.lead.y);
                    Vec2::new(x, slice.column(x).map_or(straight, |ends| ends[side].0 + deep.min((ends[0].0 - ends[1].0) / 3.0) * (side as f32 * 2.0 - 1.0)))
                });
                [c.lead].into_iter().chain(between).chain([c.trail]).collect()
            })
        }).collect();
        let vertex = |out: &mut Builder, piece: usize, n: usize, side: usize, k: usize, finish: u8| {
            let row = &measured[n][side];
            let slope = (row[(k + 1).min(row.len() - 1)] - row[k.saturating_sub(1)]).normalize_or_zero();
            // Square to the outline, out of it.
            let square = if side == 0 { Vec2::new(slope.y, -slope.x) } else { Vec2::new(-slope.y, slope.x) };
            // And to the line of like places from root to tip: a winglet's
            // is steep, and the wing it stands on is flat to its foot.
            let at = |n: usize| self.way.place(chords[n].out, measured[n][side][k].x, measured[n][side][k].y);
            let flat = self.way.place(0.0, square.x, square.y).normalize_or(Vec3::Z);
            let along = |piece: usize| (at(piece + 1) - at(piece)).normalize_or_zero();
            let (own, other) = (along(piece), along(if piece == n { n.saturating_sub(1) } else { n.min(chords.len() - 2) }));
            let out_way = if own.dot(other) > crate::CREASE { (own + other).normalize_or_zero() } else { own };
            let across = self.way.place(0.0, slope.x, slope.y).cross(out_way).normalize_or(flat);
            let normal = across * if across.dot(flat) < 0.0 { -1.0 } else { 1.0 };
            let all = measured[n].iter().flatten();
            let [low, high] = all.fold([Vec2::INFINITY, Vec2::NEG_INFINITY], |[a, b], &p| [a.min(p), b.max(p)]);
            let (middle, half) = ((low + high) / 2.0, ((high - low) / 2.0).max(Vec2::splat(1e-3)));
            let section = out.section(Section { right: self.way.place(0.0, 0.0, half.y), up: Vec3::X * half.x, reach });
            let uv = (row[k] - middle) / half;
            let light = match self.way { Way::Side(_) => sky(normal.z), Way::Up => sky(0.0) };
            out.vertex(FaceVertex { position: self.way.place(chords[n].out, row[k].x, row[k].y), uv: [uv.y, uv.x], section, normal, material: finish, light, texture: [0.0; 2] })
        };
        let count = shares.len() + 1;
        let most = crate::rod::common(&self.faces);
        // Over a wing to the left, from the root to the tip and from the
        // leading edge back is anticlockwise from above.
        let turned = |side: usize| (side == 0) == matches!(self.way, Way::Side(s) if s > 0.0);
        for n in 0..chords.len() - 1 {
            let within = [0.2, 0.5, 0.8].map(|t| self.slice(chords[n].out + t * (chords[n + 1].out - chords[n].out)));
            for side in 0..2 {
                for k in 0..count {
                    let ends = [0.0].iter().chain(shares).chain(&[1.0]).copied().collect::<Vec<f32>>();
                    // The finish of most of the piece, or of the whole surface where
                    // the piece is in a gap.
                    let mut found = [0u8; 256];
                    for slice in &within {
                        let [low, high] = slice.bounds();
                        for t in [0.2, 0.5, 0.8] {
                            let x = high.x + (ends[k] + t * (ends[k + 1] - ends[k])) * (low.x - high.x);
                            slice.column(x).into_iter().for_each(|c| found[usize::from(c[side].1)] += 1);
                        }
                    }
                    let finish = (0..=255u8).max_by_key(|f| found[usize::from(*f)]).filter(|f| found[usize::from(*f)] > 0).unwrap_or(most);
                    let [a, b, c, d] = [(n, k), (n, k + 1), (n + 1, k + 1), (n + 1, k)].map(|(at, k)| vertex(&mut out, n, at, side, k, finish));
                    for t in [[a, b, c], [a, c, d]] {
                        out.triangle(if turned(side) { [t[0], t[2], t[1]] } else { t });
                    }
                }
            }
        }
        // The tip's end.
        let n = chords.len() - 1;
        for k in 0..count {
            let finish = self.slice(chords[n].out).column((chords[n].lead.x + chords[n].trail.x) / 2.0).map_or(crate::finish::GREY, |c| c[0].1);
            let [a, b, c, d] = [(0, k), (0, k + 1), (1, k + 1), (1, k)].map(|(side, k)| vertex(&mut out, n - 1, n, side, k, finish));
            for t in [[a, b, c], [a, c, d]] {
                out.triangle(if turned(1) { [t[0], t[2], t[1]] } else { t });
            }
        }
        out.faces
    }
}

/// From where to where along the chord a core goes, and the places between,
/// close enough together that it is near under the surface: chosen.
const CORE: [f32; 2] = [0.004, 0.9];
const ACROSS: [f32; 3] = [0.05, 0.3, 0.7];
/// How far up a fin its core begins, a share: under that are the notches
/// about the tailplane and the rudder's foot. Chosen.
const FOOT: f32 = 0.2;
/// How far beside a gap its surface is looked at, of the chord: chosen.
const BESIDE: f32 = 0.06;
/// How steep a surface is where its core ends, a slope: at a winglet's foot.
const STEEP: f32 = 0.5;

impl Foil {
    /// A closed body `deep` under the surface, which is seen in its place
    /// through the gaps between the panels and about the flaps, the ailerons
    /// and the rudder.
    pub fn core(&self, deep: f32) -> Option<Faces> {
        let all = self.closed(deep);
        let steep = all.windows(2).position(|p| ((p[1].lead.y - p[0].lead.y) / (p[1].out - p[0].out)).abs() > STEEP && p[1].out > (all[0].out + all[all.len() - 1].out) / 2.0).unwrap_or(all.len());
        let last = all[steep.min(all.len()) - 1].out - 4.0 * deep;
        let first = if matches!(self.way, Way::Up) { all[0].out + FOOT * (last - all[0].out) } else { all[0].out };
        let chords: Vec<Chord> = all.iter().filter(|c| (first..=last).contains(&c.out)).map(|c| Chord { lead: c.lead.lerp(c.trail, CORE[0]), trail: c.lead.lerp(c.trail, CORE[1]), ..*c }).collect();
        (chords.len() > 1).then(|| self.within(&fewer(&chords, vec![0, chords.len() - 1], self.way, 3.0 * deep), &ACROSS, deep))
    }

    /// Whether a node is of it, and a place on its side.
    pub fn has(&self, node: &str, at: Vec3) -> bool {
        self.names.iter().any(|name| node.starts_with(name)) && self.side().is_none_or(|side| at.y * side >= 0.0)
    }

    /// The finish of the surface at a place, if it is the same a little ahead
    /// and a little behind: the round nose of a flap shows in the gap ahead of
    /// it, and has another.
    pub fn finish(&self, at: Vec3) -> Option<u8> {
        let [axis, thick] = self.way.axes();
        let slice = self.slice(at[axis] * self.way.sense());
        let [low, high] = slice.bounds();
        let near = |way: f32| slice.column(at.x + way * BESIDE * (high.x - low.x)).map(|[a, b]| if at[thick] > (a.0 + b.0) / 2.0 { a.1 } else { b.1 });
        near(1.0).filter(|&finish| near(-1.0) == Some(finish))
    }

    /// How far back along the chord a place in the surface is, as a share, and
    /// which way the surface that it is on faces. None beside it.
    pub fn about(&self, at: Vec3) -> Option<(f32, Vec3)> {
        let [axis, thick] = self.way.axes();
        let out = at[axis] * self.way.sense();
        let n = self.chords.partition_point(|c| c.out <= out).clamp(1, self.chords.len() - 1);
        let [a, b] = [&self.chords[n - 1], &self.chords[n]];
        let [lead, trail] = [0, 1].map(|which| a.edge(self.way, which).lerp(b.edge(self.way, which), ((out - a.out) / (b.out - a.out)).clamp(0.0, 1.0)));
        let share = (lead.x - at.x) / (lead.x - trail.x);
        let on = lead.lerp(trail, share);
        let up = (lead - trail).cross(b.edge(self.way, 0) - a.edge(self.way, 0)).normalize_or_zero();
        let up = if up[thick] < 0.0 { -up } else { up };
        let off = (at - on).dot(up);
        let within = |[high, low]: [(f32, u8); 2]| at[thick] < high.0 + 0.001 && at[thick] > low.0 - 0.001;
        ((0.0..=1.0).contains(&share) && [0.0, 0.03, -0.03].iter().any(|beside| self.slice(out + beside).column(at.x).is_some_and(within))).then_some((share, if off < 0.0 { -up } else { up }))
    }

    /// The side that it is on: None for a fin.
    pub fn side(&self) -> Option<f32> {
        match self.way { Way::Side(side) => Some(side), Way::Up => None }
    }
}
