//! The light aircraft that stand on aprons, and their paints.

use landmark_format::mesh::material::{AIRLINER_GREY as GREY, AIRLINER_NAVY as NAVY, AIRLINER_RED as RED, AIRLINER_TEAL as TEAL, AIRLINER_WHITE as WHITE};
use parked::Livery;

pub struct Kind {
    /// The playable aircraft that it is.
    pub id: &'static str,
    pub name: &'static str,
    /// Its share of all: a choice. The first two are the most common
    /// light aircraft, and all the shares add up to one.
    pub share: f64,
    pub liveries: [Livery; 3],
}

/// An invented paint: the body, the tail with the stripes, and the belly. The
/// stripes have one colour: the thinner ones are parts of a pixel wide, and
/// in another colour they would flicker.
const fn livery(base: u8, accent: u8, belly: u8) -> Livery {
    Livery { base, accent, trim: accent, belly, lit: false }
}

pub const KINDS: [Kind; 3] = [
    Kind { id: "c172sp", name: "172S", share: 0.45, liveries: [livery(WHITE, NAVY, WHITE), livery(WHITE, RED, WHITE), livery(WHITE, TEAL, GREY)] },
    Kind { id: "pa28", name: "PA-28", share: 0.35, liveries: [livery(WHITE, RED, WHITE), livery(WHITE, NAVY, WHITE), livery(GREY, NAVY, GREY)] },
    Kind { id: "sr22", name: "SR22", share: 0.2, liveries: [livery(WHITE, GREY, WHITE), livery(WHITE, NAVY, WHITE), livery(WHITE, RED, GREY)] },
];
