//! The airliners' sizes, m. A length is from the tip of the nose, back
//! along the fuselage; a height is above the ground.
//!
//! The numbers a drawing gives are the makers':
//!
//! - Embraer 175: APM-2259, revision 22, 2.2.2 and 2.6, extended wingtip.
//!   <https://www.embraer.com/media/g2tdpwcc/e175-apm_apm_175-1.pdf>
//! - Boeing 737-800 with winglets: D6-58325-7, revision C, 2.2.6 and 2.3.3.
//!   <https://www.boeing.com/content/dam/boeing/v2/airports/acaps/737NG_REV_C.pdf>
//! - Boeing 787-9: D6-58333, revision Q, 2.2.2 and 2.3.2.
//!   <https://www.boeing.com/content/dam/boeing/v2/airports/acaps/787_ACAP_Rev_Q.pdf>
//! - Boeing 777-300ER: D6-58329-2, revision G, 2.2.2 and 2.3.2.
//!   <https://www.boeing.com/content/dam/boeing/v2/airports/acaps/777-200LR-300ER-F_Rev_G.pdf>
//!
//! A door's place and its sill are from the same documents, the sill the
//! middle of its range: Embraer figure 2.1 and table 2.2; 737, 2.7.1 and
//! 2.3.3; 787, 2.7.1 and 2.3.2; 777, 2.7.1 and 2.3.2.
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
    /// Of the fin's top.
    pub height: f32,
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

pub const E175: usize = 0;
pub const B737: usize = 1;
pub const B787: usize = 2;
pub const B777: usize = 3;

pub const KINDS: [Kind; 4] = [
    Kind {
        name: "E175",
        length: 31.68,
        span: 28.65,
        height: 9.86,
        body: 31.68,
        width: 3.01,
        depth: 3.35,
        belly: 1.45,
        doors: &[[5.16, 2.58]],
        nose_gear: 4.13,
        main_gear: 15.53,
        track: 5.20,
        axles: 1,
        wheel: 0.97,
        inlet: 10.58,
        engine_out: 4.0,
        engine: 1.6,
        nacelle: 3.1,
        engine_clear: 0.5,
        cabin: [6.0, 22.5],
        pitch: 0.79,
        wing: [chord(1.2, 11.7, 16.1, 1.9), chord(4.3, 13.4, 15.9, 2.25), chord(12.9, 18.0, 19.3, 3.1), chord(14.325, 19.3, 19.9, 4.88)],
        stabilizer: [chord(0.6, 26.9, 31.0, 4.0), chord(5.0, 29.5, 31.2, 4.5)],
        fin: [chord(4.4, 26.1, 30.6, 0.0), chord(9.86, 29.7, 31.1, 0.0)],
    },
    Kind {
        name: "737-800",
        length: 39.47,
        span: 35.79,
        height: 12.55,
        body: 38.02,
        width: 3.76,
        depth: 4.01,
        belly: 1.48,
        doors: &[[5.03, 2.67]],
        nose_gear: 4.09,
        main_gear: 19.69,
        track: 5.72,
        axles: 1,
        wheel: 1.13,
        inlet: 13.36,
        engine_out: 4.83,
        engine: 2.1,
        nacelle: 4.4,
        engine_clear: 0.55,
        cabin: [6.0, 31.0],
        pitch: 0.51,
        wing: [chord(1.5, 15.0, 21.5, 2.1), chord(5.4, 17.1, 21.4, 2.6), chord(16.9, 23.3, 25.0, 4.2), chord(17.895, 25.0, 26.01, 6.6)],
        stabilizer: [chord(0.8, 33.8, 38.4, 5.2), chord(7.175, 37.9, 39.47, 5.6)],
        fin: [chord(5.2, 32.6, 38.0, 0.0), chord(12.55, 37.2, 38.7, 0.0)],
    },
    Kind {
        name: "787-9",
        length: 62.81,
        span: 60.12,
        height: 17.02,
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
        height: 18.5,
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
