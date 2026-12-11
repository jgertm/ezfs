//! Samples what a frame costs: the simulator on the no-op GPU device
//! (`headless`), one on each thread of the pool, set to each view in
//! turn until its picture is complete. Its counts (`data-stats`, a
//! `perf::Counts`) are the frame's work: they are the same on every
//! machine.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::region::Cell;

/// A level of the fidelity sampled: the share of the canvas the picture
/// is drawn at, the detail rung's share (`render::scale::LADDER`), and the
/// reach of the buildings (`render::scale::REACH`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Level {
    pub scale: f64,
    pub detail: f64,
    pub reach: f64,
}

impl Level {
    pub fn parse(text: &str) -> Result<Level, String> {
        let v: Vec<f64> = text.split(':').map(|p| p.parse::<f64>().map_err(|_| format!("{text}: scale:detail:reach"))).collect::<Result<_, _>>()?;
        match v[..] {
            [scale, detail, reach] if scale > 0.0 && scale <= 1.0 && detail > 0.0 && reach >= 1.0 => Ok(Level { scale, detail, reach }),
            _ => Err(format!("{text}: scale:detail:reach, as 1:1:1")),
        }
    }

    pub fn name(&self) -> String {
        format!("{}:{}:{}", self.scale, self.detail, self.reach)
    }

    /// The address's settings for it.
    fn query(&self) -> String {
        let scale = if self.scale >= 1.0 { "off".to_string() } else { format!("{}", self.scale) };
        format!("scale={scale}&detail={}&reach={}", self.detail, self.reach)
    }
}

/// A view: where the camera is and what it looks at.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct View {
    pub lat: f64,
    pub lon: f64,
    /// Height above the ground, m.
    pub agl: f64,
    pub heading: f64,
    pub pitch: f64,
    pub date: String,
    pub utc: String,
    pub level: Level,
}

impl View {
    /// The address of the view, as the page and the native program read it.
    pub fn query(&self) -> String {
        format!(
            "?paused&still&hide-aircraft&camera=cockpit&lat={:.5}&lon={:.5}&agl={}&heading={}&pitch={}&date={}&time={}&{}&clouds=&marine=none&wind=0,0&sound=off",
            self.lat, self.lon, self.agl, self.heading, self.pitch, self.date, self.utc, self.level.query()
        )
    }
}

/// What a view cost.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cost {
    pub heading: f64,
    pub query: String,
    /// The measures: see `measures`.
    pub m: BTreeMap<String, f64>,
    /// Frames until the picture was complete, and the time they took, s.
    pub frames: usize,
    pub seconds: f64,
    /// Whether the picture was complete; an incomplete one is a lower bound.
    pub complete: bool,
}

/// The ground of a cell, `n` by `n` points from the south-west, rows
/// from the south: height above mean sea level, m, and water, 0 to 1.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Ground {
    pub n: usize,
    pub height: Vec<f32>,
    pub water: Vec<f32>,
}

/// One line of the data file: a cell, a height, a time of day and a level,
/// with the cost of each heading.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sample {
    #[serde(flatten)]
    pub cell: Cell,
    pub agl: f64,
    /// The name of the local solar time: `noon`, `night` or the hour.
    pub time: String,
    pub date: String,
    pub utc: String,
    pub level: Level,
    /// `coarse`, or `fine` for the second pass.
    pub pass: String,
    pub views: Vec<Cost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<Ground>,
}

impl Sample {
    /// The most of a measure over the headings, and the heading that has it.
    pub fn worst(&self, measure: &str) -> Option<(f64, &Cost)> {
        self.views.iter().filter_map(|v| Some((*v.m.get(measure)?, v))).max_by(|a, b| a.0.total_cmp(&b.0))
    }
}

/// The measures of a frame's counts, by name:
///
/// - `triangles`, `draws`: all passes; `memory_mib`; `refused`, tiles
///   wanted but not drawn; `tiles`, terrain tiles drawn.
/// - `pass/<pass>/triangles`, `pass/<pass>/draws`, `pass/<pass>/pixels`.
/// - `draw/<pass>/<draw>/triangles`, and `draw/<pass>/<draw>/count`, how
///   many draws of that kind (one a kind a pass).
/// - `buildings/triangles`: the ordinary buildings, all levels.
pub fn measures(counts: &Value, tiles: Option<f64>) -> BTreeMap<String, f64> {
    let mut m = BTreeMap::new();
    let f = |v: &Value| v.as_f64().unwrap_or(0.0);
    let (mut triangles, mut draws) = (0.0, 0.0);
    for pass in counts["passes"].as_array().into_iter().flatten() {
        let name = pass["name"].as_str().unwrap_or("?");
        triangles += f(&pass["triangles"]);
        draws += f(&pass["draw_calls"]);
        *m.entry(format!("pass/{name}/triangles")).or_insert(0.0) += f(&pass["triangles"]);
        *m.entry(format!("pass/{name}/draws")).or_insert(0.0) += f(&pass["draw_calls"]);
        *m.entry(format!("pass/{name}/pixels")).or_insert(0.0) += f(&pass["pixels"]) * f(&pass["samples"]).max(1.0);
    }
    for draw in counts["draws"].as_array().into_iter().flatten() {
        let (name, pass) = (draw["name"].as_str().unwrap_or("?"), draw["pass"].as_str().unwrap_or("?"));
        *m.entry(format!("draw/{pass}/{name}/triangles")).or_insert(0.0) += f(&draw["triangles"]);
        *m.entry(format!("draw/{pass}/{name}/count")).or_insert(0.0) += 1.0;
    }
    m.insert("triangles".into(), triangles);
    m.insert("draws".into(), draws);
    m.insert("memory_mib".into(), f(&counts["memory_mib"]));
    m.insert("refused".into(), f(&counts["refused_tiles"]));
    m.insert("buildings/triangles".into(), counts["buildings"].as_object().map_or(0.0, |o| o.values().map(f).sum()));
    if let Some(tiles) = tiles {
        m.insert("tiles".into(), tiles);
    }
    m
}

/// The frames a view may take to be complete.
pub const MOST_FRAMES: usize = 6000;

thread_local! {
    /// This thread's simulator, and the size it was started at.
    static SIM: RefCell<Option<headless::Sim>> = const { RefCell::new(None) };
}

/// The cost of a view, on this thread's simulator.
pub fn cost(view: &View, size: (u32, u32)) -> Result<Cost, String> {
    SIM.with(|cell| {
        let mut held = cell.borrow_mut();
        let began = Instant::now();
        let query = view.query();
        match held.as_mut() {
            Some(sim) => sim.set_scene(&query)?,
            None => *held = Some(headless::try_start(&query, size)?),
        }
        let sim = held.as_mut().expect("started");
        let mut frames = 0;
        while sim.body("data-stats").is_none() && frames < MOST_FRAMES {
            sim.fly();
            frames += 1;
        }
        let stats = sim.body("data-stats");
        let counts: Value = stats.as_deref().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
        let tiles = sim.text("tiles").and_then(|t| t.parse::<f64>().ok());
        Ok(Cost { heading: view.heading, query, m: measures(&counts, tiles), frames, seconds: began.elapsed().as_secs_f64(), complete: stats.is_some() })
    })
}

/// The ground of a cell from this thread's simulator, as its tiles know it.
pub fn ground(cell: &Cell, n: usize) -> Option<Ground> {
    SIM.with(|held| {
        let held = held.borrow();
        let sim = held.as_ref()?;
        let mut g = Ground { n, height: Vec::with_capacity(n * n), water: Vec::with_capacity(n * n) };
        for j in 0..n {
            for i in 0..n {
                let lat = cell.cell.south + (j as f64 + 0.5) / n as f64 * (cell.cell.north - cell.cell.south);
                let lon = cell.cell.west + (i as f64 + 0.5) / n as f64 * (cell.cell.east - cell.cell.west);
                let (height, water) = sim.ground(lat, lon).unwrap_or((0.0, 0.0));
                g.height.push(height as f32);
                g.water.push(water as f32);
            }
        }
        Some(g)
    })
}
