//! How a map looks, as plain data: `draw` takes the pause menu's map and a
//! cockpit display's from the same code. A further display needs a further
//! `Style`, and no drawing of its own.

/// What points up on the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Up {
    Heading,
    North,
}

/// How the view lies on the map: what is up, and where the aircraft is, in
/// widths across and heights down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placing {
    pub up: Up,
    pub across: f32,
    pub down: f32,
}

/// What is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layers {
    pub ground: bool,
    pub roads: bool,
    pub airspace: bool,
    /// The runways alone, to scale: for a map whose names are `Steady`.
    pub runways: bool,
    pub route: bool,
    pub north: bool,
    pub airports: bool,
    pub checkpoints: bool,
    pub towns: bool,
    /// The airspace's ceilings and floors.
    pub limits: bool,
    pub aircraft: bool,
}

/// How far things are, on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ranges {
    None,
    /// A dashed ring at a round number of miles, with its figure.
    Ring,
    /// A compass rose about the aircraft, whose radius, in widths of the map,
    /// is the range; a ring at half of it, with its figure; the heading, the
    /// selected heading and the track on it.
    Rose { radius: f32 },
}

/// What airports and towns look like, and where their names go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Names {
    /// The symbols of a VFR chart, each name in the first free position
    /// beside its own.
    Placed,
    /// A small ring or dot, the name always right of it; one that could touch another at some
    /// heading is left out at all of them. So none comes, goes or jumps as
    /// the map turns.
    Steady,
}

/// The aircraft's symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aircraft {
    /// Filled, on a dark edge.
    Solid,
    /// Three strokes.
    Lines,
}

/// How the ground is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Relief {
    /// How many of its cells the text size has, and the least cell, pixels.
    pub cells: f32,
    pub least: f32,
    /// How much steeper than it is the land is lit.
    pub steeper: f32,
    /// The part of a colour that light does not change, and the part it does.
    pub shade: [f32; 2],
    /// Sampled beyond the map's edges, so that maps side by side join.
    pub joins: bool,
}

/// How a map looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub palette: Palette,
    pub placing: Placing,
    pub layers: Layers,
    pub ranges: Ranges,
    pub names: Names,
    pub aircraft: Aircraft,
    pub relief: Relief,
    /// Times the width of the ground's, the roads' and the airspace's lines.
    pub weight: f32,
    /// From one letter to the next, and how wide one is, in cap heights: the
    /// lettering's.
    pub letters: [f32; 2],
    /// A town is named from this many people for each mile across the map.
    pub town: f64,
    /// Whether a long bridge has a chart's ticks at its ends.
    pub bridges: bool,
    /// A map wider than this, nautical miles, has no trunk roads and no
    /// airspace of class D.
    pub detail_nm: f64,
    /// The colours by night of what lies over the sheet (`over`), which is
    /// itself drawn darker then.
    pub night: Palette,
}

/// The colours of the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Land from the lowest to the highest band (`BANDS`).
    pub land: [[f32; 3]; 4],
    pub water: [f32; 3],
    pub built: [f32; 3],
    /// Where the ground is not known.
    pub unknown: [f32; 3],
    /// The lines between the bands, round the built-up land, and along the shore.
    pub contour: [f32; 4],
    pub edge: [f32; 4],
    pub shore: [f32; 4],
    /// Class B and D, and C and E: a chart's blue and magenta.
    pub blue: [f32; 4],
    pub magenta: [f32; 4],
    /// The checkpoints: quieter than the airports and the airspace.
    pub checkpoint: [f32; 4],
    pub road: [f32; 4],
    pub trunk: [f32; 4],
    pub ink: [f32; 4],
    pub dim: [f32; 4],
    pub aircraft: [f32; 4],
    pub halo: [f32; 4],
    /// The route, its active leg, and the selected heading.
    pub route: [f32; 4],
    pub active: [f32; 4],
    pub selected: [f32; 4],
}

pub const GOLD: [f32; 4] = [1.0, 0.73, 0.34, 1.0];

impl Palette {
    /// A chart's own colours, darkened to the menus' panels.
    pub const CHART: Palette = Palette {
        land: [[0.115, 0.145, 0.115], [0.165, 0.175, 0.13], [0.225, 0.205, 0.155], [0.30, 0.27, 0.22]],
        water: [0.03, 0.075, 0.14],
        built: [0.33, 0.29, 0.10],
        unknown: [0.03, 0.04, 0.05],
        contour: [0.02, 0.03, 0.02, 0.55],
        edge: [0.62, 0.55, 0.20, 0.9],
        shore: [0.30, 0.50, 0.78, 0.9],
        blue: [0.40, 0.64, 1.0, 0.9],
        magenta: [0.93, 0.42, 0.80, 0.9],
        checkpoint: [0.72, 0.46, 0.66, 0.8],
        road: [0.85, 0.85, 0.80, 0.85],
        trunk: [0.65, 0.65, 0.60, 0.75],
        ink: [0.91, 0.94, 0.97, 1.0],
        dim: [0.58, 0.67, 0.75, 1.0],
        aircraft: GOLD,
        halo: [0.02, 0.03, 0.045, 0.9],
        route: [0.91, 0.94, 0.97, 1.0],
        active: GOLD,
        selected: GOLD,
    };

    /// A paper chart on a bright display: pale land and water under dark
    /// lettering, as the photographs of the PC-21's left display have it
    /// (app/src/instruments.md). The values are read off them by eye.
    const PAPER: Palette = Palette {
        land: [[0.93, 0.93, 0.86], [0.84, 0.89, 0.74], [0.89, 0.84, 0.66], [0.83, 0.73, 0.58]],
        water: [0.62, 0.84, 0.90],
        built: [0.95, 0.85, 0.55],
        unknown: [0.80, 0.80, 0.78],
        contour: [0.66, 0.60, 0.44, 1.0],
        edge: [0.80, 0.64, 0.36, 1.0],
        shore: [0.16, 0.42, 0.66, 1.0],
        blue: [0.38, 0.46, 0.78, 1.0],
        magenta: [0.84, 0.34, 0.38, 1.0],
        checkpoint: [0.45, 0.20, 0.42, 1.0],
        road: [0.70, 0.36, 0.26, 1.0],
        trunk: [0.72, 0.56, 0.46, 1.0],
        ink: [0.04, 0.05, 0.07, 1.0],
        dim: [0.24, 0.26, 0.29, 1.0],
        aircraft: [0.04, 0.05, 0.07, 1.0],
        halo: [0.97, 0.97, 0.93, 0.95],
        route: [1.0, 1.0, 1.0, 1.0],
        active: [1.0, 0.90, 0.10, 1.0],
        selected: [0.75, 0.05, 0.62, 1.0],
    };

    /// Pale lettering on dark, over the same chart dimmed: a guess.
    const PAPER_BY_NIGHT: Palette = Palette {
        blue: [0.45, 0.60, 1.0, 1.0],
        magenta: [0.95, 0.45, 0.50, 1.0],
        ink: [0.82, 0.85, 0.78, 1.0],
        dim: [0.62, 0.65, 0.62, 1.0],
        aircraft: [0.91, 0.93, 0.89, 1.0],
        halo: [0.03, 0.04, 0.05, 0.9],
        route: [0.91, 0.93, 0.89, 1.0],
        selected: [0.95, 0.25, 0.82, 1.0],
        ..Palette::PAPER
    };
}

impl Style {
    /// The pause menu's map: a VFR chart on a dark panel.
    pub const MENU: Style = Style {
        palette: Palette::CHART,
        placing: Placing { up: Up::Heading, across: 0.5, down: 0.62 },
        layers: Layers { ground: true, roads: true, airspace: true, runways: false, route: false, north: true, airports: true, checkpoints: true, towns: true, limits: true, aircraft: true },
        ranges: Ranges::Ring,
        names: Names::Placed,
        aircraft: Aircraft::Solid,
        relief: Relief { cells: 3.0, least: 4.0, steeper: 3.0, shade: [0.3, 0.7], joins: false },
        weight: 1.0,
        // Departure Mono's.
        letters: [7.0 / 8.0; 2],
        town: 600.0,
        bridges: true,
        detail_nm: f64::INFINITY,
        night: Palette::CHART,
    };

    /// The PC-21's left display: a paper chart under a compass rose, the
    /// aircraft in the middle. What is seen on the real one and what is a
    /// guess: app/src/instruments.md.
    pub const PC21: Style = Style {
        palette: Palette::PAPER,
        placing: Placing { up: Up::Heading, across: 0.5, down: 0.5 },
        layers: Layers { ground: true, roads: true, airspace: true, runways: true, route: true, north: false, airports: true, checkpoints: false, towns: true, limits: false, aircraft: true },
        ranges: Ranges::Rose { radius: 0.4 },
        names: Names::Steady,
        aircraft: Aircraft::Lines,
        relief: Relief { cells: 8.0 / 3.0, least: 0.0, steeper: 5.0, shade: [0.72, 0.28], joins: true },
        weight: 0.6,
        // The instruments' display lettering's (`render::ui::Font::Display`).
        letters: [0.93, 0.68],
        town: 1500.0,
        bridges: false,
        detail_nm: 60.0,
        night: Palette::PAPER_BY_NIGHT,
    };

    /// What turns and moves with the ground, north up: a display that flies
    /// keeps it, and turns it, where it draws the rest anew.
    pub fn sheet(&self) -> Style {
        let Layers { ground, roads, airspace, runways, .. } = self.layers;
        Style { layers: Layers { ground, roads, airspace, runways, ..Layers::default() }, ranges: Ranges::None, placing: Placing { up: Up::North, ..self.placing }, ..*self }
    }

    /// The rest: what lies over the sheet, by day or by night.
    pub fn over(&self, night: bool) -> Style {
        Style { palette: if night { self.night } else { self.palette }, layers: Layers { ground: false, roads: false, airspace: false, runways: false, ..self.layers }, ..*self }
    }

    /// How wide the map is, nautical miles, whose rose is of `range`.
    pub fn width_nm(&self, range: f64) -> f64 {
        match self.ranges {
            Ranges::Rose { radius } => range / radius as f64,
            _ => range,
        }
    }
}
