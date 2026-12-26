//! What a load does to the pilot's eyes. A pull drains the blood from the
//! head: colour goes, then the view narrows, then it is black. A push fills
//! it, and the view reddens. The pilot stays conscious and the controls work.
//!
//! The retina has a reserve that lasts for some seconds, so a short peak does
//! nothing. The model is that of the FAA's Civil Aerospace Medical Institute
//! made simple (Copeland and Whinnery, "Cerebral Blood Flow Based Computer
//! Modeling of Gz-Induced Effects", DOT/FAA/AM-23/6, 2023): a reserve that
//! drains while the load is over what the heart can supply, and a reflex that
//! raises the pressure.
//!
//! `Eyes` is the state, stepped with the flight; `Sight` is what it does to the
//! picture. session/tests/eyes.rs holds both to the published figures.

use serde::{Deserialize, Serialize};
use sim::atmosphere::G0;
use sim::{Aircraft, State};

/// The load, g, that a relaxed pilot's eyes bear before the reflex, and how
/// much more takes the whole supply away: between the two a part of the reserve
/// is used, and stays so. So chosen, with the reflex, that a load held for 15 s
/// dims the view from 4.1 g and blacks it out from 4.7 g, the means of 1000
/// people (Cochran, Gard and Norsworthy, 1954, in FAA AC 91-61, table 1), and
/// that a slow rise does so at 5.6 g (Burton, in table I of AM-23/6).
const BEARS: f64 = 2.5;
const SPAN: f64 = 0.9;

/// What the reflex adds, g, and its time constant, s: it is whole in 14 to
/// 20 s, and begins over 1.4 g (AM-23/6, equation 3).
const REFLEX: f64 = 2.0;
const REFLEX_TIME: f64 = 6.0;
const REFLEX_FROM: f64 = 1.4;

/// How long the reserve lasts without any supply, s: 3 to 5 ("The Possibility
/// of G-Induced Loss of Consciousness (G-LOC) during Aerobatics in a Light
/// Aircraft", Bureau of Air Safety Investigation, Canberra, 872-1017, 1988). It
/// is full again in `REFILLS` s, an estimate.
const LASTS: f64 = 5.0;
const REFILLS: f64 = 3.0;

/// A push reddens the view from -2 g on, and -5 g for 5 s is the most that
/// people bear (AC 91-61, paragraph 7c). The rest is an estimate: each g past
/// `REDDENS` fills a fifth of the way in a second, up to `REDDENS_MOST` g.
const REDDENS: f64 = -2.0;
const REDDENS_TIME: f64 = 5.0;
const REDDENS_MOST: f64 = 3.0;

/// The pilot's eyes. All of it is 0 at rest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Eyes {
    /// How far the reflex has come, 0 to 1.
    reflex: f64,
    /// How much of the reserve is used, 0 to 1.
    used: f64,
    /// How much blood a push has brought, 0 to 1.
    red: f64,
}

/// What the pilot's eyes do to the picture, each 0 for nothing to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Sight {
    /// The colour that is gone.
    pub grey: f64,
    /// How far the view has narrowed.
    pub tunnel: f64,
    /// How dark its middle is.
    pub dark: f64,
    pub red: f64,
}

/// The load at the pilot's head along the spine, g: that of the centre of
/// gravity, and what the aircraft's rotation adds ahead of it and above.
pub fn load(ac: &Aircraft, s: &State) -> f64 {
    let r = ac.description.pilot.eye - ac.cg;
    let round = s.omega.cross(s.omega.cross(r)).z - s.pitching * r.x;
    s.load_factor - round / G0
}

impl Eyes {
    /// The eyes `dt` s later, under a load of `g` along the spine, of a pilot
    /// who bears `help` g more than a relaxed one.
    pub fn after(self, g: f64, help: f64, dt: f64) -> Eyes {
        let over = ((g - BEARS - help - REFLEX * self.reflex) / SPAN).clamp(0.0, 1.0);
        let up = if g > REFLEX_FROM { 1.0 } else { 0.0 };
        Eyes {
            reflex: self.reflex + (up - self.reflex) * (1.0 - (-dt / REFLEX_TIME).exp()),
            used: if over > self.used { (self.used + over * dt / LASTS).min(over) } else { (self.used - dt / REFILLS).max(over) },
            red: (self.red + (REDDENS - g).clamp(-REDDENS_MOST, REDDENS_MOST) * dt / REDDENS_TIME).clamp(0.0, 1.0),
        }
    }

    /// The eyes after a step of the flight to `s`. A wreck's pilot has none.
    pub fn flown(self, ac: &Aircraft, s: &State, dt: f64) -> Eyes {
        if s.crashed { Eyes::default() } else { self.after(load(ac, s), ac.description.pilot.bears, dt) }
    }

    /// The eyes of the pilot of `ac` after `seconds` of a steady load.
    pub fn held(ac: &Aircraft, g: f64, seconds: f64) -> Eyes {
        let steps = (seconds / sim::DT).round() as usize;
        (0..steps).fold(Eyes::default(), |eyes, _| eyes.after(g, ac.description.pilot.bears, sim::DT))
    }

    /// What they see: the colour goes first, then the edge of the view, then its
    /// middle. The first part of the reserve goes unnoticed, so a gust or a
    /// touchdown is over before it shows.
    pub fn sight(&self) -> Sight {
        Sight { grey: ramp(0.3, 0.7, self.used), tunnel: ramp(0.5, 0.9, self.used), dark: ramp(0.75, 1.0, self.used), red: ramp(0.2, 1.0, self.red) }
    }
}

impl Sight {
    /// How much of it a camera outside the aircraft shows in Air Combat, where
    /// a hard turn must cost something in each view. A choice.
    const OUTSIDE: f64 = 0.5;

    /// The weaker form for a camera outside: the middle stays clear.
    pub fn outside(self) -> Sight {
        let part = |x: f64| x * Sight::OUTSIDE;
        Sight { grey: part(self.grey), tunnel: part(self.tunnel), dark: 0.0, red: part(self.red) }
    }

    pub fn is_clear(&self) -> bool {
        *self == Sight::default()
    }
}

fn ramp(from: f64, to: f64, x: f64) -> f64 {
    let x = ((x - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
