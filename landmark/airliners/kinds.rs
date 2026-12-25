//! The types that a stand can hold. A narrow one is a playable aircraft
//! (`landmark/parked`), measured on its model. No wide one is playable: the
//! tables here give its sizes, m. A length is from the tip of the nose, back
//! along the fuselage; a height is above the ground.
//!
//! The numbers a drawing gives are the makers':
//!
//! - Boeing 787-9: D6-58333, revision Q, 2.2.2 and 2.3.2.
//!   <https://www.boeing.com/content/dam/boeing/v2/airports/acaps/787_ACAP_Rev_Q.pdf>
//! - Boeing 777-300ER: D6-58329-2, revision G, 2.2.2 and 2.3.2.
//!   <https://www.boeing.com/content/dam/boeing/v2/airports/acaps/777-200LR-300ER-F_Rev_G.pdf>
//!
//! A door's place and its sill are from the same documents, the sill the
//! middle of its range: 787, 2.7.1 and 2.3.2; 777, 2.7.1 and 2.3.2.
//!
//! The rest (a wing's edges, the fin, the stabilizer, a nacelle's length)
//! is measured on the same drawings, to about 0.3 m.

/// A section of a wing, a stabilizer or a fin: how far out or up it is,
/// its leading and trailing edge, and its height (a fin's is 0).
#[derive(Clone, Copy)]
pub struct Chord {
    pub out: f32,
    pub lead: f32,
    pub trail: f32,
    pub height: f32,
}

const fn chord(out: f32, lead: f32, trail: f32, height: f32) -> Chord {
    Chord { out, lead, trail, height }
}

pub struct Kind {
    pub name: &'static str,
    pub length: f32,
    pub span: f32,
    /// The fuselage: its length, width, depth and the height of its belly.
    pub body: f32,
    pub width: f32,
    pub depth: f32,
    pub belly: f32,
    /// The doors on the left that a jet bridge serves: how far back the
    /// middle of each is, and the height of its sill.
    pub doors: &'static [[f32; 2]],
    pub nose_gear: f32,
    pub main_gear: f32,
    /// Between the main legs.
    pub track: f32,
    /// The axles of a main leg.
    pub axles: usize,
    pub wheel: f32,
    /// An engine: its inlet, its distance from the middle, its diameter
    /// and length, and the height of its bottom.
    pub inlet: f32,
    pub engine_out: f32,
    pub engine: f32,
    pub nacelle: f32,
    pub engine_clear: f32,
    /// The cabin's windows, from and to, and how far apart.
    pub cabin: [f32; 2],
    pub pitch: f32,
    /// From the fuselage's side to the tip.
    pub wing: [Chord; 4],
    pub stabilizer: [Chord; 2],
    /// `out` is the height.
    pub fin: [Chord; 2],
}

impl Kind {
    /// What it covers of the ground: the fuselage, the wings and the
    /// stabilizer. Places are back from the nose and left.
    fn outline(&self) -> Vec<Vec<[f32; 2]>> {
        let (half, cone) = (self.width / 2.0, 1.2 * self.width);
        let mut out = vec![vec![[0.0, 0.0], [cone, half], [self.cabin[1], half], [self.length, 0.0], [self.cabin[1], -half], [cone, -half]]];
        for side in [1.0, -1.0] {
            for sections in [&self.wing[..], &self.stabilizer[..]] {
                out.extend(sections.windows(2).map(|p| vec![[p[0].lead, side * p[0].out], [p[0].trail, side * p[0].out], [p[1].trail, side * p[1].out], [p[1].lead, side * p[1].out]]));
            }
        }
        out
    }
}

/// What the stands and the jet bridges know of a type, m. `back` is from
/// the tip of the nose.
#[derive(Clone, Debug)]
pub struct Type {
    pub name: &'static str,
    pub length: f32,
    pub span: f32,
    pub width: f32,
    /// How far back each door for a jet bridge is, and its sill.
    pub doors: Vec<[f32; 2]>,
    pub nose_gear: f32,
    pub main_gear: f32,
    pub track: f32,
    /// What it covers of the ground, as convex outlines: back and left.
    pub outline: Vec<Vec<[f32; 2]>>,
}

impl Type {
    pub fn tabled(kind: &Kind) -> Type {
        let Kind { name, length, span, width, nose_gear, main_gear, track, .. } = *kind;
        Type { name, length, span, width, doors: kind.doors.to_vec(), nose_gear, main_gear, track, outline: kind.outline() }
    }

    pub fn measured(name: &'static str, size: &parked::Size) -> Type {
        let back = |x: f32| size.nose - x;
        Type {
            name,
            length: size.length,
            span: size.span,
            width: size.width,
            doors: size.door.iter().map(|&[x, sill]| [back(x), sill]).collect(),
            nose_gear: back(size.nose_gear),
            main_gear: size.nose,
            track: size.track,
            outline: size.outline.iter().map(|part| part.iter().map(|&[x, left]| [back(x), left]).collect()).collect(),
        }
    }

    /// The code letter of the aerodrome reference code: ICAO Annex 14,
    /// volume I, table 1-1.
    pub fn code(&self) -> char {
        match self.span {
            s if s < 15.0 => 'A',
            s if s < 24.0 => 'B',
            s if s < 36.0 => 'C',
            s if s < 52.0 => 'D',
            s if s < 65.0 => 'E',
            _ => 'F',
        }
    }

    /// The clearance of a stand about it: ICAO Annex 14, volume I, 3.13.7.
    pub fn clearance(&self) -> f64 {
        match self.code() {
            'A' | 'B' => 3.0,
            'C' => 4.5,
            _ => 7.5,
        }
    }
}

/// The playable aircraft that stand at the gates, by the name of their model.
pub const NARROW: [(&str, &str); 2] = [("b738", "737-800"), ("crj7", "CRJ-700")];

/// Where each is in the list of types: the narrow ones, then the wide.
pub const B738: usize = 0;
pub const CRJ7: usize = 1;
pub const B789: usize = 2;
pub const B77W: usize = 3;

pub const WIDE: [Kind; 2] = [
    Kind {
        name: "787-9",
        length: 62.81,
        span: 60.12,
        body: 62.00,
        width: 5.77,
        depth: 5.94,
        belly: 1.8,
        doors: &[[6.30, 4.52], [18.36, 4.61]],
        nose_gear: 5.41,
        main_gear: 31.24,
        track: 9.80,
        axles: 2,
        wheel: 1.37,
        inlet: 20.80,
        engine_out: 9.91,
        engine: 3.7,
        nacelle: 5.9,
        engine_clear: 0.73,
        cabin: [8.5, 50.0],
        pitch: 0.61,
        wing: [chord(2.4, 21.2, 34.3, 2.9), chord(8.6, 25.5, 34.6, 3.7), chord(26.0, 37.8, 41.2, 6.5), chord(30.06, 42.2, 43.36, 7.6)],
        stabilizer: [chord(1.2, 53.9, 61.2, 7.0), chord(9.905, 61.1, 62.81, 7.6)],
        fin: [chord(7.2, 49.8, 60.2, 0.0), chord(17.02, 58.6, 61.4, 0.0)],
    },
    Kind {
        name: "777-300ER",
        length: 73.86,
        span: 64.80,
        body: 73.08,
        width: 6.20,
        depth: 6.20,
        belly: 2.42,
        doors: &[[6.74, 4.97], [17.07, 5.06]],
        nose_gear: 5.89,
        main_gear: 37.11,
        track: 10.97,
        axles: 3,
        wheel: 1.32,
        inlet: 25.78,
        engine_out: 9.61,
        engine: 3.96,
        nacelle: 7.0,
        engine_clear: 0.86,
        cabin: [9.0, 60.0],
        pitch: 0.53,
        wing: [chord(2.6, 26.5, 39.1, 3.6), chord(9.5, 31.8, 39.9, 4.4), chord(28.5, 46.2, 48.2, 6.9), chord(32.40, 49.0, 49.6, 7.4)],
        stabilizer: [chord(1.4, 64.3, 72.0, 7.4), chord(10.765, 71.9, 73.86, 8.1)],
        fin: [chord(8.2, 61.5, 71.6, 0.0), chord(18.5, 69.5, 73.1, 0.0)],
    },
];
