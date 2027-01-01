//! The page's fidelity: what share of the canvas's size the scene is
//! drawn at (`Renderer::set_scale`), how fine its detail is (`LADDER`),
//! and the frame rate it holds, chosen from how long frames take, so as
//! to hold a steady rate on whatever device the page is on. README,
//! "Render scale".
//!
//! It is a pure function of what it is told, `step(state, input) ->
//! state`: no clock, no globals. The page tells it the display's ticks,
//! each frame's times as they come back, and when nothing it measures is
//! the scene's (the tab hidden, the canvas resized, the ground still
//! loading); it reads the `Level` and draws at it.
//!
//! **The rates.** The display's own (60, 90, 120 Hz...), estimated from
//! its ticks, and whole fractions of it down to 30 (`rates`). The page
//! keeps the highest of them, up to `SMOOTH`, that a scale of at least `FAVOURED` of the
//! most it may draw holds at full detail; where none does, it holds the
//! lowest, 30 or a little over, at the largest picture that holds it. 30 is the floor, not the aim: a device that holds 60
//! at full size today still does.
//!
//! **Over 60.** A rate over `SMOOTH` is worth neither a smaller picture
//! nor less detail. It is taken only from the most scale and full detail,
//! where the frame would hold it with room (`quicker`). It is held while
//! its frames come as often as it says; else the rate falls, and the
//! picture stays as it is where the lower rate holds it (`slower`). The
//! next try waits `QUICK_HOLD`, and twice as long after each that did not
//! last. So a 90 Hz panel holds 45 over a city, and a 120 Hz one 60.
//! Where the next rate is under `EVEN`, as on a 75 Hz display, a rate over
//! `SMOOTH` is as any other.
//!
//! **Display modes.** Where the program can set the display's rate
//! (`Input::Modes`), the rates are also those of each mode and their
//! whole fractions, and the same rule chooses among all of them: a
//! 90 Hz panel that can be set to 60 holds 60, not 45, where the frame
//! fits 60 and not 90. The program reads the display the level asks
//! for (`State::wanted`) and sets it. Where it cannot set the display,
//! as in a browser or under gamescope on the Steam Deck, the rates are
//! the whole fractions of the display's own.
//!
//! **The cost.** A frame's time is taken as the most of the page's own
//! time (`Sample::cpu`) and the GPU's (`Sample::gpu`, from its
//! timestamps where the browser has them, else the time from the frame's
//! work starting to its being done), the two being drawn at once; where
//! the frames come further apart than both say (`Sample::interval`), the
//! GPU's is taken as that. The GPU's time is modelled as a part that
//! goes with the picture's pixels, the square of the scale, and a part
//! that does not, in the share `State::share`; each step of the scale
//! measures that share again from what it bought, and each rung of the
//! ladder what it saved (`State::bought`). Frames are judged a window at
//! a time (`SPAN` and at least `FEWEST`), by their medians, so that one
//! slow frame (a tile meshed, a garbage collection) moves nothing.
//!
//! **Down.** Where the window's frame is over `HIGH` of its budget, the
//! level is set to what the model says would make it `AIM` of it: the
//! scale where the pixels are the cost, a rung of the detail ladder
//! where they are not (the page's own time over the budget, or the
//! scale's share under `PIXEL_BOUND`, or the scale at its least). The
//! rate falls for the page's own time, or for a GPU's that is over by
//! little (`NEARLY`), only after `PATIENCE` windows in a row: tiles that
//! arrive together take a second or two. Where the
//! median holds and more than `LATE` of the frames do not, a rung. Where
//! no rung of the ladder saved anything, to its last, the detail comes back.
//!
//! A window is a second, and what comes into view can be too much at
//! once. So the scale also falls after `HOT` frames in a row that are
//! each over the budget on the GPU, as far as `FAVOURED` (`hot`).
//!
//! **While it starts** (`Input::Starting`) the picture is not complete, and
//! single frames say little: tiles and tables are made in them. But a scale
//! that is far too much shows from the first second, and the player sees
//! those frames. So where the median of the last `STARTING` frames' GPU
//! times is over `STARTING_OVER` of the budget, the scale falls as for
//! `HOT` frames. A display and a clock that are still changing do not count:
//! the frames are of one level, and against the budget of its rate.
//!
//! **Up.** Where the level has held for `State::hold`, one step back up,
//! if the model says the frame would still be under `AIM` of its budget
//! (or, for the scale, no longer than it is: a frame the page's own time
//! bounds has its picture at the most): the rate first, then the
//! ladder, then the scale.
//!
//! A GPU and a processor slow their clocks when they have less to do, and a frame then measures
//! longer at a low rate than at a high one. By how much is measured as the
//! rate falls (`State::slowed`). So a higher rate, up to `SMOOTH`, is also
//! tried where the frame would hold it with its times that much shorter,
//! at the scale of `FAVOURED`. (A rate over `SMOOTH` is tried with
//! `CLOCKS` alone, and so may not hold: hence its long waits.) What was measured then may not be so any
//! more: once in `RATE_KEPT` it is tried with `CLOCKS`, the most. A rate
//! that falls within `RATE_KEPT` of its rise is not tried again for as
//! long, so that the rate does not swing. Where the page's own time took
//! it down (a burst of tiles), the wait is `RATE_BURST` and doubles.
//!
//! A step up that turns out over `HIGH` is taken back and the hold
//! doubled, up to `LONGEST_HOLD`, so that a level that cannot be kept is not tried
//! again and again; a step that holds halves it. The page goes on
//! adapting for as long as it flies, slowly up and promptly down, as a
//! phone that grows hot after some minutes asks.
//!
//! **Reach.** A GPU that holds the display's rate at the most scale and
//! full detail with room to spare has the ordinary buildings chosen as
//! for a taller picture (`REACH`): the houses, which a coarse tile of
//! blocks leaves out (`building::lod::LOW_LEFT_OUT`) where they are a
//! few pixels across, are drawn further out. Everything else is drawn
//! within a pixel of what it is already, and more of it would not be
//! seen: a reach of 2.8 drew 3.5 times the terrain's triangles near
//! Byron for nothing in the picture (2026-12-10).
//!
//! Two things limit it, and the nearer limit holds. The frame: a step
//! out is taken last, only where the model says the frame would be
//! under `REACH_AIM` of its budget, with what the step was measured to
//! add the last time it was taken (`State::added`, `REACH_HOPE` until
//! then); a frame over `REACH_HIGH` of it takes a step back in at once,
//! before any frame is late, and comes back first of all levers when a
//! frame misses its rate. The cost: the page tells the share of its
//! budget the buildings at each step would take, here and ahead along
//! the track (`Input::Cost`, the page's `reach`). A step out is taken
//! only where that share is under `REACH_ROOM`; a step whose share is
//! over 1 is left at once, to the farthest step under 1. So a sparse
//! place reaches out as far as a city at full detail costs, and no more.
//! After any step in, none is taken out for `REACH_HOLD`, or for
//! `LONGEST_REACH_HOLD` where the reach had come in not long before.
//!
//! Where the buildings' tiles fall behind the flight (`Input::Behind`:
//! a fast aircraft low over a city, a slow network), a step comes back
//! in too, and none is taken out for a hold after: the reach never
//! takes the tiles near the aircraft longer to come. So a device never
//! draws less far than at full detail without it. Only a page whose
//! GPU's time is measured reaches out (`Bounds::reach`): its cost is
//! seen. The limits are summed up in render/README.md, "Reach".

/// The steps the scale moves in, a share of the canvas.
pub const STEP: f32 = 1.0 / 16.0;

/// The least the picture may be, picture pixels to a CSS pixel across,
/// and pixels in all: on a phone the CSS pixel is the size things are
/// seen at, and a picture coarser than half of one is blur.
pub const LEAST_PER_CSS: f64 = 0.5;
pub const LEAST_PIXELS: f64 = 640.0 * 360.0;
/// The most: two picture pixels to a CSS pixel across. A phone of three
/// device pixels to a CSS pixel has more than the eye resolves at the
/// distance it is held, and drawing them all costs 2.25 times as much.
pub const MOST_PER_CSS: f64 = 2.0;
/// Where a page with nothing saved starts: about 1080p, which a GPU
/// that can draw more is raised from in a few seconds. The user's Mac's
/// 3024 by 1726 canvas starts at 10/16.
pub const START_PIXELS: f64 = 1920.0 * 1080.0;

/// Shares of a frame's budget: over `HIGH` the level falls, to where
/// the frame would be `AIM`; it rises a step where the frame would then
/// be under `AIM` still, or no longer than it is. One aim for both, so
/// that a step down rounded to the scale's steps is not followed by a
/// step up into the room the rounding left.
pub const HIGH: f64 = 0.9;
pub const AIM: f64 = 0.8;
/// How much longer a frame is taken to measure at a lower rate than at a
/// higher one, at most, for whether to try the higher: a choice. On a
/// Steam Deck the same picture took the GPU up to 1.6 times as long at 30
/// as at 60 (session records of 2026-12-23 and 24).
pub const CLOCKS: f64 = 1.5;
/// The windows in a row that must miss a rate before the rate falls, where
/// the page's own time is the reason, or the GPU's is under `NEARLY` of the
/// budget.
pub const PATIENCE: u32 = 3;
/// A choice. On a Steam Deck the GPU's time was 0.96 to 1.06 of the budget
/// where the rate fell for one window over San Carlos (2026-12-25).
pub const NEARLY: f64 = 1.1;
/// The share of a window's frames that may be late before a rung of the
/// detail ladder: a choice, three a second at 60.
pub const LATE: f64 = 0.05;
/// How long after a rate fell a higher one is tried, ms: `RATE_HOLD` where
/// the rate had held for `RATE_KEPT` before it fell. Else `RATE_KEPT`, or,
/// where only the page's own time was over, `RATE_BURST` and then twice as
/// long each time.
pub const RATE_HOLD: f64 = 4000.0;
pub const RATE_BURST: f64 = 20_000.0;
pub const RATE_KEPT: f64 = 60_000.0;
/// The rate, Hz, up to which a higher rate is worth a smaller picture: a
/// choice.
pub const SMOOTH: f64 = 60.0;
/// The rate, Hz, under which a rate over `SMOOTH` does not fall to spare the
/// picture: a choice. A 75 Hz display has only 37.5 below. To hold this rate
/// or less, the picture does not go under `FAVOURED` (`SPARED`).
pub const EVEN: f64 = 45.0;
/// How long after a rate over `SMOOTH` fell one is tried again, ms, and the
/// most: twice as long each time where it had not held for `QUICK_HOLD`.
/// Chosen: a try that fails is a few seconds of uneven frames.
pub const QUICK_HOLD: f64 = 120_000.0;
pub const LONGEST_QUICK_HOLD: f64 = 480_000.0;
/// The frames in a row, each with a GPU time of its own over the budget,
/// that lower the scale before the window's end: a choice. One long frame
/// does not.
pub const HOT: u32 = 3;
/// The frames of a start whose median says that the scale is too much
/// (`Input::Starting`), half a second at 60, and over which share of the
/// budget. A GPU that shares its power with a processor at work on tiles
/// runs slower: on a Steam Deck over San Francisco a frame took it 21.4 ms
/// while the picture came and 14.5 after. Of 216 recorded starts there at
/// 1280 by 800, which it holds, the most was 1.29 of the budget. All 21 at
/// 1920 by 1080, which it does not, came to 1.48 or more, in the first 3 s
/// (2026-12-28).
pub const STARTING: usize = 30;
pub const STARTING_OVER: f64 = 1.4;
/// How long after a change such frames count, ms: those begun before it
/// have come back. A choice.
pub const HOT_FROM: f64 = 150.0;
/// A scale that such frames lower within this of its rise waits twice as
/// long for the next, ms: a choice.
pub const HOT_AGAIN: f64 = 10_000.0;
/// The least scale, of the most there may be, at which a rate is kept:
/// below it the page holds a lower rate at a larger picture.
pub const FAVOURED: f64 = 0.75;
/// The least scale, of the most there may be, for the seconds in which a
/// rate over `EVEN` and up to `SMOOTH` would else be lost (`spared`): a
/// choice. A rate of about 60 is worth a soft picture, and 45 is not. Over San
/// Francisco on a dock a Steam Deck was over its budget by a tenth for 12 s,
/// and a rate that fell stayed down for a minute (2026-12-29).
pub const SPARED: f64 = 0.625;
/// Under this share of the GPU's time going with the pixels, a step
/// down is a rung of the ladder, not of the scale.
pub const PIXEL_BOUND: f64 = 0.5;
/// What a rung must save, of the frame, to be kept; and what each rung
/// not yet taken is hoped to, for whether the ladder might keep a rate.
pub const RUNG_BOUGHT: f64 = 0.04;
pub const RUNG_HOPE: f64 = 0.15;
/// The share of the GPU's time taken to go with the pixels until a step
/// of the scale has measured it.
pub const FIRST_SHARE: f64 = 0.85;

/// Time in milliseconds to exclude frames after a level change. Pending frames and target allocation can reflect the previous level.
pub const SETTLE: f64 = 1000.0;
/// How fast the detail and the reach drawn follow the level's (`eased`): the share by which they change in a second.
/// Things come and go by their size in the picture times these. A flight at 100 m/s towards things 1 km off makes them
/// larger by a tenth in a second. So a change of level takes them no faster than the flight itself does, and from far
/// to near.
pub const PACE: f64 = 0.12;

/// The detail or the reach drawn `dt` s after `from`, on its way to `to`.
pub fn eased(from: f64, to: f64, dt: f64) -> f64 {
    let most = (PACE * dt.max(0.0)).exp();
    if from > 0.0 { to.clamp(from / most, from * most) } else { to }
}
/// Frames that come further apart than this share of the rate's
/// budget, on the median, miss it. Only then does the level fall: a rate
/// held is not given up for what its costs say, which a GPU that slows
/// its clock when it has less to do inflates.
pub const MISSED: f64 = 1.08;
/// A window of frames judged: at least `SPAN` ms of them and at least
/// `FEWEST`.
pub const SPAN: f64 = 1000.0;
pub const FEWEST: usize = 5;
/// How long a level must have held before a step up, ms,
/// at first and at most; and how long nothing climbs the ladder after a
/// rung that saved nothing.
pub const HOLD: f64 = 3000.0;
pub const LONGEST_HOLD: f64 = 64_000.0;
pub const RUNG_RETRY: f64 = 30_000.0;
/// A gap between the display's ticks longer than this, ms, is the tab
/// hidden or the page stalled, not a frame: what came before is not
/// compared with what comes after.
pub const GAP: f64 = 500.0;

/// The display rates a tick is taken as, Hz.
pub const DISPLAY_RATES: [f64; 12] = [30.0, 48.0, 50.0, 60.0, 72.0, 75.0, 90.0, 100.0, 120.0, 144.0, 165.0, 240.0];

/// A rung of the detail ladder: an approximation of the same world,
/// drawn more cheaply. Nothing of the flight depends on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rung {
    pub name: &'static str,
    /// The share of the picture's height the detail of the terrain, the
    /// landmarks (the trees among them), the bridges, the buildings and
    /// the shadows' casters is chosen for (`terrain_view::Eye::pixels`):
    /// 0.5 is what a pixel error of twice the threshold allows. The
    /// buildings and the trees that are too few pixels across to draw
    /// fade sooner with it, which is their draw distance.
    pub detail: f64,
}

/// How far out the buildings reach, past the picture's own pixels: the
/// factor the buildings' `Eye::pixels`, and with it their fade, take
/// the picture's height by (`Renderer::set_buildings_detail`). Five
/// equal steps of 1.25^(1/5), 1.05: each adds 9% of the area of houses,
/// a change of fade small enough not to be seen, and its cost can be
/// measured step by step. Steps, and not a continuous factor, so that
/// each has a cost to measure and remember (`State::added`); the page
/// eases from one step to the next.
///
/// The last step, `farthest`, is the most any picture can show: a low
/// building's fade (landmark.wgsl) starts at 12.8 m to a pixel times the
/// reach and ends at 25.6. At 1.25 a house of
/// `building::lod::HOUSE_THICKNESS`, 8 m, is half a pixel across where it
/// starts to fade, and is drawn there only as part of its block. Further
/// out a district is a few rows of pixels in the haze.
pub const REACH: [f64; 6] = [1.0, 1.045_639_552_591_273_2, 1.093_362_073_943_278, 1.143_262_629_818_316, 1.195_440_624_737_546_2, 1.25];

/// The most the reach may be: the last of `REACH`.
pub fn farthest() -> f64 {
    REACH[REACH.len() - 1]
}

/// The share of the cost budget under which a step of the reach out is
/// taken (`Input::Cost`). Over 1 a step is left: between the two, the
/// reach holds, and a flight along the edge of a town does not step in
/// and out.
pub const REACH_ROOM: f64 = 0.8;

/// Shares of a frame's budget for the reach: a step out is taken where
/// the frame would then be under `REACH_AIM` of it; a frame over
/// `REACH_HIGH` takes a step back in. Under `HIGH` and the rate's own
/// `MISSED`: the reach gives way before any frame is late.
pub const REACH_AIM: f64 = 0.7;
pub const REACH_HIGH: f64 = 0.85;
/// How long no step out is taken after one in, ms, and after one that comes
/// within twice that of the last: houses that go should not soon come again.
/// Chosen.
pub const REACH_HOLD: f64 = 60_000.0;
pub const LONGEST_REACH_HOLD: f64 = 120_000.0;
/// What a step out is taken to add to the frame until it is measured.
pub const REACH_HOPE: f64 = 0.2;
/// The least it is taken to add once measured: a step that seemed free
/// at one place is not free at every place.
pub const REACH_LEAST: f64 = 0.05;

/// Available fidelity levels, in order.
pub const LADDER: [Rung; 3] = [Rung { name: "full", detail: 1.0 }, Rung { name: "detail0.7", detail: 0.7 }, Rung { name: "detail0.5", detail: 0.5 }];

/// What the scale may be on a canvas: from `least` to `most`, and where
/// a page with nothing saved starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub least: f32,
    pub most: f32,
    pub start: f32,
    /// The least scale, of the most, at which a rate is kept: `FAVOURED`
    /// unless the address says another (`fidelity=least:S`).
    pub favoured: f64,
    /// The farthest step of `REACH` the page may take: 0 where its cost
    /// cannot be seen or its tiles may not fit (`State` notes).
    pub reach: usize,
}

/// Up to a step.
fn up_to_step(scale: f64) -> f32 {
    ((scale as f32 / STEP - 1e-4).ceil() * STEP).max(STEP)
}

/// Down to a step.
fn down_to_step(scale: f64) -> f32 {
    ((scale as f32 / STEP + 1e-4).floor() * STEP).max(STEP)
}

/// The bounds on a canvas of `pixels`, device pixels, at `ratio` of
/// them to a CSS pixel.
pub fn bounds((width, height): (u32, u32), ratio: f64) -> Bounds {
    let ratio = if ratio.is_finite() && ratio > 0.0 { ratio } else { 1.0 };
    let area = (width.max(1) as f64) * (height.max(1) as f64);
    let most = down_to_step((MOST_PER_CSS / ratio).min(1.0)).min(1.0);
    let least = up_to_step((LEAST_PER_CSS / ratio).max((LEAST_PIXELS / area).sqrt()).min(1.0)).min(most);
    let start = down_to_step((START_PIXELS / area).sqrt()).clamp(least, most);
    Bounds { least, most, start, favoured: FAVOURED, reach: REACH.len() - 1 }
}

/// What the page draws at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub scale: f32,
    /// Of `LADDER`.
    pub rung: usize,
    /// Frames a second the page paces itself to: it gives the GPU a
    /// frame no sooner than a frame of it after the last.
    pub rate: f64,
    /// Of `REACH`: above 0 only at the first rung, the most scale and
    /// the display's rate.
    pub reach: usize,
}

/// Whether a rate, of the `rates` there are, is worth no smaller picture
/// and no less detail: one over `SMOOTH` with one of `EVEN` or more below.
fn quick(rate: f64, rates: &[f64]) -> bool {
    rate > SMOOTH + 0.5 && rates.iter().any(|&r| r < rate - 0.5 && r > EVEN - 0.5)
}

impl Level {
    /// Whether it draws the whole picture at full detail.
    fn whole(&self, bounds: &Bounds) -> bool {
        self.rung == 0 && self.scale >= bounds.most
    }

    pub fn rung(&self) -> &'static Rung {
        &LADDER[self.rung.min(LADDER.len() - 1)]
    }

    /// The factor of `REACH` the buildings are chosen by, past the
    /// rung's detail.
    pub fn reach(&self) -> f64 {
        REACH[self.reach.min(REACH.len() - 1)]
    }
}

/// A frame's times, as they came back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// When its work was done, ms.
    pub now: f64,
    /// Since the work of the frame before it was done, ms.
    pub interval: f64,
    /// The page's own time for it, ms.
    pub cpu: f64,
    /// The GPU's, ms: from its timestamps where they are measured; else
    /// from its work starting (the frame given, or the frame before it
    /// done if later) to its being done; `None` where neither is known.
    pub gpu: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// A tick of the display, ms: the browser's call for a frame.
    Tick(f64),
    /// A frame drawn.
    Frame(Sample),
    /// Nothing measured until now on is comparable with what came
    /// before: the tab hidden or shown, the ground loading, a scene set.
    Interrupt(f64),
    /// As `Interrupt`, at each tick until the picture is first complete,
    /// where the GPU's own time is measured: only a scale that is far too
    /// much falls (`STARTING`).
    Starting(f64),
    /// The tiles that a new level asked for are still on their way, ms:
    /// the window starts again, for their cost is the change's, not the
    /// level's. A scale that is too much for the GPU still falls (`hot`).
    Loading(f64),
    /// The canvas has new bounds.
    Resized(f64, Bounds),
    /// The buildings' tiles have not kept up with the flight for a
    /// while, ms (the page's `fidelity::BEHIND`).
    Behind(f64),
    /// At a time, ms, the share of the cost budget the buildings would
    /// take at each step of `REACH`, the most of here and ahead along
    /// the track: infinite for a step that draws what the air hides
    /// (the page's `reach`).
    Cost(f64, [f64; REACH.len()]),
    /// The display rates the program can set, Hz, 0 for none
    /// (`State::modes`). All 0 where it can set none.
    Modes([f64; MODES]),
}

/// The most display modes the page is told of.
pub const MODES: usize = 8;

/// The medians of a window of frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Load {
    pub cpu: f64,
    pub gpu: f64,
    pub interval: f64,
    /// The share of its frames that came half a budget late or more.
    pub late: f64,
}

impl Load {
    fn frame(&self) -> f64 {
        self.cpu.max(self.gpu)
    }
}

/// Why the level last changed, for the page to show and send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Start,
    Saved,
    Down,
    Ladder,
    Rate,
    Up,
    TakenBack,
    /// A smaller scale at once (`hot`).
    Hot,
    Futile,
    Resized,
    /// A step of the reach out, and one back in.
    Farther,
    Nearer,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub level: Level,
    pub bounds: Bounds,
    /// The display's rate, Hz, as its ticks say; 60 until they do.
    pub display: f64,
    /// The other display rates the program can set, Hz (`Input::Modes`):
    /// none where it cannot set the display.
    pub modes: Vec<f64>,
    /// The share of the GPU's time that goes with the pixels.
    pub share: f64,
    /// What each rung saved of the frame, from the one below, when it
    /// was last taken.
    pub bought: [Option<f64>; LADDER.len()],
    /// What each step of the reach added to the frame, from the one
    /// before, when it was last taken.
    pub added: [Option<f64>; REACH.len()],
    /// The last window's medians, and at what level.
    pub load: Option<Load>,
    /// Whether the level holds: a window judged with nothing to change.
    pub settled: bool,
    /// Where even the least scale and the last rung cannot hold the
    /// lowest rate.
    pub short: bool,
    pub why: Why,
    /// How long a level must hold before a step up, ms.
    pub hold: f64,
    /// How long a lower rate must have held before a higher is tried, ms.
    pub rate_hold: f64,
    /// How much longer frames measure at the lower rate than at the higher
    /// it fell from, as measured then: 1 to `CLOCKS`.
    pub slowed: f64,
    /// When the rate last rose and last fell, ms.
    raised: f64,
    fell: f64,
    /// When the rate last rose over `SMOOTH`, ms, and from which; when it
    /// last fell from there, and how long it then waits.
    quickened: f64,
    held: f64,
    left: f64,
    quick_hold: f64,
    /// The windows in a row that the page's own time missed the rate.
    over: u32,
    /// The frames in a row over the budget on the GPU, what they took, and
    /// the last frame's time there, ms (`hot`).
    hot: u32,
    heat: f64,
    last_gpu: f64,
    /// While the picture is not complete: since when the level is this one,
    /// ms, and the GPU's times at it (`starting`).
    started: Option<(f64, Vec<f64>)>,
    /// When the scale last rose, ms.
    grew: f64,
    /// The last tick, and the gaps between the last ticks.
    tick: Option<f64>,
    ticks: Vec<f64>,
    /// The frames of the window being gathered, and when it began.
    frames: Vec<Sample>,
    /// Frames before this are left out.
    from: f64,
    /// `hot` leaves out frames before this: after an interruption.
    unheated: f64,
    /// When the level last changed.
    changed: f64,
    /// When the detail and the reach drawn are the level's (`eased`).
    drawn: f64,
    /// No rung is climbed before this.
    ladder_from: f64,
    /// The level, and its load, before the last change, until a window
    /// at the new level says what the change did.
    before: Option<(Level, Load, Why)>,
    /// Whether a window after the last change was left out as a stall.
    stalled: bool,
    /// When the buildings last fell behind, ms.
    behind: f64,
    /// The share of the cost budget at each step of the reach, as last
    /// told (`Input::Cost`): none until it is.
    pub cost: [f64; REACH.len()],
    /// When the reach last came in, ms, and how long no step is taken out
    /// after it.
    came_in: f64,
    reach_hold: f64,
}

impl State {
    /// A page's first level: what it saved last time on this device and
    /// canvas, if anything, held within the bounds; else the bounds'
    /// start, at the display's rate.
    pub fn new(now: f64, bounds: Bounds, saved: Option<Level>) -> State {
        let (level, why) = match saved {
            Some(l) => (Level { scale: l.scale.clamp(bounds.least, bounds.most), rung: l.rung.min(LADDER.len() - 1), rate: l.rate.clamp(30.0, 240.0), reach: if l.rung == 0 { l.reach.min(bounds.reach) } else { 0 } }, Why::Saved),
            None => (Level { scale: bounds.start, rung: 0, rate: 60.0, reach: 0 }, Why::Start),
        };
        let level = Level { rate: if level.whole(&bounds) { level.rate } else { level.rate.min(SMOOTH) }, ..level };
        State {
            level,
            bounds,
            display: 60.0,
            modes: Vec::new(),
            share: FIRST_SHARE,
            bought: [None; LADDER.len()],
            added: [None; REACH.len()],
            load: None,
            settled: false,
            short: false,
            why,
            hold: HOLD,
            rate_hold: RATE_HOLD,
            slowed: 1.0,
            raised: f64::NEG_INFINITY,
            fell: f64::NEG_INFINITY,
            quickened: f64::NEG_INFINITY,
            held: 0.0,
            left: f64::NEG_INFINITY,
            quick_hold: QUICK_HOLD,
            over: 0,
            hot: 0,
            heat: 0.0,
            last_gpu: 0.0,
            started: None,
            grew: f64::NEG_INFINITY,
            tick: None,
            ticks: Vec::new(),
            frames: Vec::new(),
            from: now + SETTLE,
            unheated: f64::NEG_INFINITY,
            changed: now,
            drawn: now,
            ladder_from: now,
            before: None,
            stalled: false,
            behind: f64::NEG_INFINITY,
            cost: [0.0; REACH.len()],
            came_in: f64::NEG_INFINITY,
            reach_hold: REACH_HOLD,
        }
    }
}

/// The rates the page may hold on a display of `hz`: it and its whole
/// fractions, down to the first at or under 30 (or `hz` itself, under
/// 30).
pub fn rates(hz: f64) -> Vec<f64> {
    let mut rates = Vec::new();
    for n in 1..=8 {
        let r = hz / n as f64;
        if r < 29.5 && !rates.is_empty() {
            break;
        }
        rates.push(r);
        if r < 31.0 {
            break;
        }
    }
    rates
}

/// The rates the page may hold on a display of `hz` that the program
/// can also set to each of `modes`: the `rates` of each, highest first,
/// the same rate once.
pub fn choices(hz: f64, modes: &[f64]) -> Vec<f64> {
    let mut all: Vec<f64> = Vec::new();
    for r in std::iter::once(hz).chain(modes.iter().copied()).flat_map(rates) {
        if !all.iter().any(|&a| (a - r).abs() < 0.5) {
            all.push(r);
        }
    }
    all.sort_by(|a, b| b.total_cmp(a));
    all
}

/// Whether `rate` is a whole fraction of a display of `hz`, which it
/// can pace evenly.
fn paces(hz: f64, rate: f64) -> bool {
    rates(hz).iter().any(|&r| (r - rate).abs() < 0.5)
}

impl State {
    /// The level's rate, or the nearest to it that the display or a mode the
    /// program can set keeps evenly: one over `SMOOTH` only for a level that
    /// has one, with the whole picture.
    fn kept_rate(&self) -> f64 {
        let over = self.level.rate > SMOOTH + 0.5 && self.level.whole(&self.bounds);
        let rates = choices(self.display, &self.modes);
        let nearest = rates.iter().copied().filter(|&r| over || !quick(r, &rates)).min_by(|a, b| (a - self.level.rate).abs().total_cmp(&(b - self.level.rate).abs()));
        nearest.filter(|r| (r - self.level.rate).abs() >= 0.5).unwrap_or(self.level.rate)
    }

    /// `quick`, of the rates of its display and modes.
    fn quick(&self, rate: f64) -> bool {
        rate > SMOOTH + 0.5 && quick(rate, &choices(self.display, &self.modes))
    }

    /// The display rate the level asks for, Hz: the display's own where
    /// it paces the level's rate; else the highest mode that does
    /// (`Input::Modes`). The program sets it where it is not the
    /// display's.
    pub fn wanted(&self) -> f64 {
        if paces(self.display, self.level.rate) {
            return self.display;
        }
        self.modes.iter().copied().filter(|&m| paces(m, self.level.rate)).max_by(f64::total_cmp).unwrap_or(self.display)
    }
}

/// The display's rate from the gaps between its ticks: the fourth
/// shortest of a quarter (skipped ticks are longer, never shorter),
/// taken as the nearest of the rates displays have.
fn display_rate(ticks: &[f64]) -> Option<f64> {
    if ticks.len() < 16 {
        return None;
    }
    let mut sorted = ticks.to_vec();
    sorted.sort_by(f64::total_cmp);
    let hz = 1000.0 / sorted[sorted.len() / 4].max(1.0);
    let nearest = DISPLAY_RATES.iter().copied().min_by(|a, b| (a - hz).abs().total_cmp(&(b - hz).abs()))?;
    Some(if (nearest - hz).abs() / nearest < 0.08 { nearest } else { hz.round() })
}

fn median(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut v: Vec<f64> = values.filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

/// The scale at which the GPU's part of `load` at `scale` would be
/// `target` ms, the share `share` of it going with the pixels; `None`
/// where no scale would.
fn scale_for(load: &Load, scale: f32, share: f64, target: f64) -> Option<f64> {
    // The page's own time does not go with the scale: it need only fit.
    if load.cpu > HIGH / AIM * target {
        return None;
    }
    let fixed = load.gpu * (1.0 - share);
    let pixels = load.gpu * share;
    if fixed >= target {
        return None;
    }
    if pixels <= 1e-6 {
        return Some(f64::INFINITY);
    }
    Some(scale as f64 * ((target - fixed) / pixels).sqrt())
}

/// The load at `scale`, from the load at `from`.
fn load_at(load: &Load, from: f32, scale: f32, share: f64) -> Load {
    let r = (scale as f64 / from as f64).powi(2);
    Load { gpu: load.gpu * (1.0 - share + share * r), ..*load }
}

/// Takes what the page tells, and says the state after it.
pub fn step(mut s: State, input: Input) -> State {
    match input {
        Input::Tick(now) => {
            if let Some(last) = s.tick {
                let gap = now - last;
                if gap > GAP {
                    return interrupt(s, now);
                }
                s.ticks.push(gap);
                if s.ticks.len() > 64 {
                    s.ticks.remove(0);
                }
                if let Some(hz) = display_rate(&s.ticks) {
                    if hz != s.display {
                        s.display = hz;
                        s.level.rate = s.kept_rate();
                        // Frames of two displays are not one window.
                        s.frames.clear();
                        s.started = None;
                        s.from = s.from.max(now + SETTLE);
                    }
                }
            }
            s.tick = Some(now);
            s
        }
        Input::Interrupt(now) => interrupt(s, now),
        Input::Starting(now) => {
            let started = s.started.take().unwrap_or((now, Vec::new()));
            s = interrupt(s, now);
            s.started = Some(started);
            s
        }
        Input::Loading(now) => {
            s.frames.clear();
            s.from = s.from.max(s.drawn.max(now) + SETTLE);
            s
        }
        Input::Resized(now, bounds) => {
            s.bounds = bounds;
            s.level.scale = s.level.scale.clamp(bounds.least, bounds.most);
            // The reach is found again for the new picture, from in.
            s.level.reach = 0;
            s.level.rate = s.kept_rate();
            s.why = Why::Resized;
            s.before = None;
            interrupt(s, now)
        }
        Input::Frame(sample) => frame(s, sample),
        Input::Modes(modes) => {
            s.modes = modes.iter().copied().filter(|m| m.is_finite() && *m >= 29.5).collect();
            s
        }
        Input::Behind(now) => {
            // As a step that did not hold: not tried again so soon.
            s.behind = now;
            s.hold = (s.hold * 2.0).min(LONGEST_HOLD);
            if s.level.reach == 0 {
                return s;
            }
            let nearer = Level { reach: s.level.reach - 1, ..s.level };
            let load = s.load.unwrap_or(Load { cpu: 0.0, gpu: 0.0, interval: 0.0, late: 0.0 });
            change(s, now, nearer, load, Why::Nearer)
        }
        Input::Cost(now, cost) => {
            s.cost = cost;
            // At full detail there is nothing nearer to go to.
            if s.level.reach == 0 || cost[s.level.reach] <= 1.0 {
                return s;
            }
            // To the farthest step within the budget, at once.
            let within = (0..s.level.reach).rev().find(|&n| cost[n] <= 1.0).unwrap_or(0);
            let nearer = Level { reach: within, ..s.level };
            let load = s.load.unwrap_or(Load { cpu: 0.0, gpu: 0.0, interval: 0.0, late: 0.0 });
            change(s, now, nearer, load, Why::Nearer)
        }
    }
}

fn interrupt(mut s: State, now: f64) -> State {
    s.frames.clear();
    s.started = None;
    s.ticks.clear();
    s.tick = Some(now);
    s.from = s.drawn.max(now) + SETTLE;
    s.unheated = now + SETTLE;
    s
}

/// The scale lowered at once, where the last `HOT` frames were each over
/// the budget on the GPU: more came into view than the scale was set for,
/// and each frame until the window's end would be late.
fn hot(mut s: State, sample: Sample) -> State {
    if s.quick(s.level.rate) {
        return s;
    }
    let gpu = sample.gpu.unwrap_or(0.0);
    // The time of a frame that is not known yet is that of the one before.
    // After an interruption nothing counts for as long as for `frame`.
    let from = s.unheated.max(s.changed + HOT_FROM);
    if gpu == s.last_gpu || sample.now < from {
        return s;
    }
    s.last_gpu = gpu;
    if gpu <= 1000.0 / s.level.rate {
        (s.hot, s.heat) = (0, 0.0);
        return s;
    }
    (s.hot, s.heat) = (s.hot + 1, s.heat + gpu);
    if s.hot < HOT {
        return s;
    }
    let gpu = s.heat / s.hot as f64;
    cut(s, sample.now, gpu)
}

/// The same while the picture is not complete (`Input::Starting`): where the
/// median of `STARTING` frames is over `STARTING_OVER` of the budget.
fn starting(mut s: State, sample: Sample) -> State {
    // The picture has been complete for as long as `hot` waits.
    if sample.now >= s.unheated {
        s.started = None;
    }
    let (rate, quick) = (s.level.rate, s.quick(s.level.rate));
    let (Some((since, times)), Some(gpu)) = (s.started.as_mut(), sample.gpu) else { return s };
    // As in `hot`: a time is told again until the next is known.
    if quick || sample.now < *since + HOT_FROM || times.last() == Some(&gpu) {
        return s;
    }
    times.push(gpu);
    if times.len() > STARTING {
        times.remove(0);
    }
    let middle = median(times.iter().copied()).filter(|_| times.len() == STARTING);
    match middle.filter(|&middle| middle > STARTING_OVER * 1000.0 / rate) {
        Some(middle) => cut(s, sample.now, middle),
        None => s,
    }
}

/// The scale at which frames that take the GPU `gpu` ms would be `AIM` of
/// the budget. Never below the scale of `FAVOURED`, and by a step at least;
/// `down` does the rest. Not at a rate that is not worth it (`quick`).
fn cut(mut s: State, now: f64, gpu: f64) -> State {
    let b = s.bounds;
    let least = up_to_step(b.favoured * b.most as f64).clamp(b.least, b.most);
    if s.level.scale <= least {
        return s;
    }
    let load = Load { gpu, cpu: 0.0, interval: 0.0, late: 0.0 };
    let wanted = scale_for(&load, s.level.scale, s.share, AIM * 1000.0 / s.level.rate).unwrap_or(0.0);
    let scale = down_to_step(wanted).clamp(least, s.level.scale - STEP);
    if now - s.grew < HOT_AGAIN {
        s.hold = (s.hold * 2.0).min(LONGEST_HOLD);
    }
    let level = Level { scale, ..s.level };
    let load = Load { cpu: s.load.map_or(0.0, |l| l.cpu), ..load };
    s = change(s, now, level, load, Why::Hot);
    // The view changed with the scale: what the frames after take does
    // not say what the scale bought.
    s.before = None;
    s
}

fn frame(mut s: State, sample: Sample) -> State {
    s = hot(starting(s, sample), sample);
    if sample.now < s.from {
        return s;
    }
    s.frames.push(sample);
    let span = sample.now - s.frames[0].now;
    if s.frames.len() < FEWEST || span < SPAN {
        return s;
    }
    let frames = std::mem::take(&mut s.frames);
    let cpu = median(frames.iter().map(|f| f.cpu)).unwrap_or(0.0);
    let interval = median(frames.iter().skip(1).map(|f| f.interval)).unwrap_or(0.0);
    let known = median(frames.iter().filter_map(|f| f.gpu));
    let budget = 1000.0 / s.level.rate;
    // Where the GPU's time is not known at all, the frames' coming is
    // all there is: over the budget it is the GPU's; under, the GPU is
    // taken as free, and a step up that was not is taken back.
    let gpu = known.unwrap_or(if interval > 1.1 * budget { interval } else { 0.0 });
    // Frames further apart than the page's and the GPU's own times say,
    // and further than the rate: something is not in either (the
    // browser's own work, a GPU shared), and is taken as the GPU's.
    // A display's tick of waiting is the display's, not a cost.
    let seen = cpu.max(gpu) + 1000.0 / s.display;
    let gpu = if interval > 1.15 * budget && interval > 1.15 * seen { gpu.max(interval) } else { gpu };
    let late = frames.iter().skip(1).filter(|f| f.interval > 1.5 * budget).count() as f64 / (frames.len() - 1).max(1) as f64;
    let load = Load { cpu, gpu, interval, late };
    judge(s, load, sample.now)
}

fn change(mut s: State, now: f64, level: Level, load: Load, why: Why) -> State {
    s.before = Some((s.level, load, why));
    if s.quick(level.rate.max(s.level.rate)) && level.rate != s.level.rate {
        if level.rate > s.level.rate {
            s.quickened = now;
            s.held = s.level.rate;
        } else {
            s.quick_hold = if now - s.quickened < QUICK_HOLD { (s.quick_hold * if s.left.is_finite() { 2.0 } else { 1.0 }).min(LONGEST_QUICK_HOLD) } else { QUICK_HOLD };
            s.left = now;
        }
    } else if level.rate > s.level.rate + 0.5 {
        s.raised = now;
    } else if level.rate < s.level.rate - 0.5 {
        // Tiles that came together say nothing about the next minute: a
        // rate that only the page's time took down is tried sooner.
        let page = holds_at(&Load { cpu: 0.0, ..load }, s.level.scale, s.share, s.bounds.favoured * s.bounds.most as f64, s.level.rate);
        s.rate_hold = match now - s.raised < RATE_KEPT {
            true if page => (s.rate_hold * 2.0).clamp(RATE_BURST, RATE_KEPT),
            true => RATE_KEPT,
            false => RATE_HOLD,
        };
        s.fell = now;
    }
    s.over = 0;
    (s.hot, s.heat) = (0, 0.0);
    s.started = None;
    if level.scale > s.level.scale {
        s.grew = now;
    }
    if level.reach < s.level.reach {
        s.reach_hold = if now - s.came_in < 2.0 * REACH_HOLD { LONGEST_REACH_HOLD } else { REACH_HOLD };
        s.came_in = now;
    }
    let ways = [level.rung().detail / s.level.rung().detail, level.reach() / s.level.reach()];
    s.drawn = s.drawn.max(now) + ways.iter().map(|way| way.ln().abs()).fold(0.0, f64::max) / PACE * 1000.0;
    s.level = level;
    s.why = why;
    s.changed = now;
    s.from = s.drawn + SETTLE;
    s.unheated = f64::NEG_INFINITY;
    s.settled = false;
    s.stalled = false;
    s
}

fn judge(mut s: State, load: Load, now: f64) -> State {
    s.load = Some(load);
    let budget = 1000.0 / s.level.rate;
    let frame = load.frame();
    // Exclude one sample window after a level change if its duration exceeds twice the previous window and twice the budget.
    if let Some((_, before, _)) = s.before {
        if !s.stalled && frame > 2.0 * before.frame() && frame > 2.0 * budget {
            s.stalled = true;
            return s;
        }
    }
    // What the last change did.
    if let Some((was, before, why)) = s.before.take() {
        if was.scale != s.level.scale && was.rung == s.level.rung {
            let r = (s.level.scale as f64 / was.scale as f64).powi(2);
            if (1.0 - r).abs() > 0.08 && before.gpu > 0.0 {
                // gpu_after = gpu_before (1 - share (1 - r))
                // That is the share at the scale before; at this one the
                // pixels' part is r times as much.
                let share = ((1.0 - load.gpu / before.gpu) / (1.0 - r)).clamp(0.0, 1.0);
                s.share = share * r / (1.0 - share + share * r).max(1e-6);
            }
        }
        if s.level.rate < was.rate - 0.5 && before.gpu > 0.0 {
            s.slowed = (load.gpu / load_at(&before, was.scale, s.level.scale, s.share).gpu.max(1e-6)).clamp(1.0, CLOCKS);
        }
        if s.level.rung > was.rung {
            // Of the frame at this scale: the scale may have gone down too.
            let saved = 1.0 - frame / load_at(&before, was.scale, s.level.scale, s.share).frame().max(1e-6);
            s.bought[s.level.rung] = Some(saved);
            // The view changes while the detail eases, and a heavier one hides
            // what a rung saved: only a ladder of which no rung saved
            // anything, to its last, is a loss for nothing. Back up it, and
            // none climbed for a while.
            let nothing = s.level.rung + 1 == LADDER.len() && s.bought[1..].iter().all(|b| b.is_some_and(|b| b < RUNG_BOUGHT));
            if nothing && missed(&load, budget, frame) && spared(&s, &load).is_none() {
                s.ladder_from = now + RUNG_RETRY;
                let back = Level { rung: 0, ..s.level };
                return change(s, now, back, load, Why::Futile);
            }
        }
        if s.level.reach > was.reach && before.frame() > 0.0 {
            s.added[s.level.reach] = Some((frame / before.frame() - 1.0).max(0.0));
        }
        if why == Why::Farther {
            if frame > REACH_HIGH * budget {
                s.hold = (s.hold * 2.0).min(LONGEST_HOLD);
                return change(s, now, was, load, Why::TakenBack);
            }
            s.hold = (s.hold / 2.0).max(HOLD);
        }
        // A rate that rose and does not hold falls as any other (`down`):
        // a rung may keep it.
        let up = why == Why::Up && (s.level.scale > was.scale || s.level.rung < was.rung);
        if up {
            if missed(&load, budget, frame) {
                s.hold = (s.hold * 2.0).min(LONGEST_HOLD);
                return change(s, now, was, load, Why::TakenBack);
            }
            s.hold = (s.hold / 2.0).max(HOLD);
        }
    }
    let rates = choices(s.display, &s.modes);
    let lowest = *rates.last().unwrap_or(&30.0);
    // A rate over `SMOOTH` is held where its frames come as often as it
    // says, whatever they cost: on a Steam Deck they came 16.6 ms apart at
    // 90 with 7.3 ms of the page's and 8.1 of the GPU's (2026-12-27).
    if quick(s.level.rate, &rates) && (load.interval > MISSED * budget || (load.late > LATE && frame > HIGH * budget)) {
        return slower(s, load, now, &rates, lowest);
    }
    // The reach gives way first, and before a frame is late.
    if s.level.reach > 0 && (frame > REACH_HIGH * budget || missed(&load, budget, frame)) {
        let nearer = Level { reach: s.level.reach - 1, ..s.level };
        return change(s, now, nearer, load, Why::Nearer);
    }
    if missed(&load, budget, frame) {
        return down(s, load, now, &rates, lowest);
    }
    s.over = 0;
    // The median holds the rate and many frames do not: a rung, where the
    // GPU's or the page's time is the reason. Never a lower rate, which
    // would make each frame as late.
    if load.late > LATE && frame > HIGH * budget && s.level.rung + 1 < LADDER.len() && now >= s.ladder_from {
        let next = rung_down(&s, &load);
        return change(s, now, next, load, Why::Ladder);
    }
    if let Some(level) = faster(&s, &load, &rates, now) {
        return change(s, now, level, load, Why::Rate);
    }
    if now - s.changed >= s.hold {
        if let Some((level, why)) = up(&s, &load, &rates, now) {
            return change(s, now, level, load, why);
        }
    }
    s.settled = true;
    s.short = false;
    s
}

/// Whether a window missed its rate: its frames further apart than
/// `MISSED` of the budget, and its cost over `HIGH` of it.
fn missed(load: &Load, budget: f64, frame: f64) -> bool {
    load.interval > MISSED * budget && frame > HIGH * budget
}

/// The rate below one over `SMOOTH` that is not held: after `PATIENCE`
/// windows, or at once where the GPU's time is over by more than a little.
/// The picture and its detail stay where the lower rate holds them.
fn slower(mut s: State, load: Load, now: f64, rates: &[f64], lowest: f64) -> State {
    let level = Level { reach: 0, ..s.level };
    let scale = level.scale as f64;
    let little = Load { cpu: 0.0, gpu: load.gpu * HIGH / NEARLY, ..load };
    if s.over + 1 < PATIENCE && holds_at(&little, level.scale, s.share, scale, level.rate) {
        s.over += 1;
        return s;
    }
    let below: Vec<f64> = rates.iter().copied().filter(|&r| r < level.rate - 0.5).collect();
    // The rate it was tried from held a moment ago, whatever share of its
    // budget the frame took.
    let back = |r: f64| now - s.quickened < QUICK_HOLD && (r - s.held).abs() < 0.5 && load.frame() <= 1000.0 / r;
    match below.iter().find(|&&r| back(r) || holds_at(&load, level.scale, s.share, scale, r)) {
        Some(&rate) => change(s, now, Level { rate, ..level }, load, Why::Rate),
        None => {
            // From the lowest rate over `SMOOTH`, or under it, as any other.
            let below: Vec<f64> = below.into_iter().filter(|&r| !quick(r, rates)).collect();
            s.level.reach = 0;
            down(s, load, now, &below, lowest)
        }
    }
}

/// The scale under that of `FAVOURED`, no less than that of `SPARED`, at
/// which the GPU's time would be `AIM` of the budget; `None` where the least
/// does not hold the rate, or the rate is over `SMOOTH` or not over `EVEN`.
fn spared(s: &State, load: &Load) -> Option<f32> {
    let (b, level) = (s.bounds, s.level);
    let least = up_to_step(SPARED * b.most as f64).clamp(b.least, b.most);
    let smooth = level.rate > EVEN + 0.5 && level.rate <= SMOOTH + 0.5;
    let helps = smooth && level.scale > least && holds_at(load, level.scale, s.share, least as f64, level.rate);
    let wanted = scale_for(load, level.scale, s.share, AIM * 1000.0 / level.rate).unwrap_or(0.0);
    helps.then(|| down_to_step(wanted).clamp(least, level.scale - STEP))
}

/// A rung down the ladder. The detail takes seconds to follow and the scale
/// none, so the scale gives way with it, and comes back first (`up`).
fn rung_down(s: &State, load: &Load) -> Level {
    Level { rung: s.level.rung + 1, scale: spared(s, load).unwrap_or(s.level.scale), ..s.level }
}

/// The rate, scale and rung for a frame over its budget.
fn down(s: State, load: Load, now: f64, rates: &[f64], lowest: f64) -> State {
    let (b, level) = (s.bounds, s.level);
    // The highest rate a favoured scale holds at this rung; else the
    // lowest.
    let favoured = b.favoured * b.most as f64;
    // The scale the rate is kept at: that, or less where the scale went
    // down with a rung (`rung_down`).
    let kept = if level.rung > 0 { favoured.min(level.scale as f64) } else { favoured };
    let rate = rates
        .iter()
        .copied()
        .filter(|&r| r <= level.rate + 0.5)
        .find(|&r| holds_at(&load, level.scale, s.share, favoured, r))
        .unwrap_or(lowest);
    // A rate the scale cannot keep the ladder may, where the page's own
    // time or the part of the GPU's that is not the pixels' is the
    // cost: tried before the rate is halved, where what is left of it
    // could bring the GPU's time under the budget. A rung costs some detail
    // for seconds, and the lower rate stays for a minute (`RATE_KEPT`).
    let ladder = level.rung + 1 < LADDER.len() && now >= s.ladder_from;
    if rate < level.rate && ladder && !s.quick(level.rate) {
        let left = (LADDER.len() - 1 - level.rung) as i32;
        let hope = 1.0 - (1.0 - RUNG_HOPE).powi(left);
        let at = load_at(&load, level.scale, (kept as f32).max(b.least), s.share);
        let budget = 1000.0 / level.rate;
        let hoped = at.cpu * (1.0 - hope) <= AIM * budget && at.gpu * (1.0 - hope) <= budget;
        if hoped || spared(&s, &load).is_some() {
            let next = rung_down(&s, &load);
            return change(s, now, next, load, Why::Ladder);
        }
    }
    // No rung is left that could: the scale, before the rate.
    if rate < level.rate {
        if let Some(scale) = spared(&s, &load) {
            return change(s, now, Level { scale, ..level }, load, Why::Down);
        }
    }
    // Only the page's own time is over: it may be tiles that arrive
    // together. Or the GPU's is over by little: a second or two of a few
    // late frames is less than the lower rate, which stays for longer.
    let little = Load { cpu: 0.0, gpu: load.gpu * HIGH / NEARLY, ..load };
    if rate < level.rate && s.over + 1 < PATIENCE && holds_at(&little, level.scale, s.share, kept, level.rate) {
        let mut s = s;
        s.over += 1;
        return s;
    }
    let target = AIM * 1000.0 / rate;
    let wanted = scale_for(&load, level.scale, s.share, target);
    let pixel_bound = s.share >= PIXEL_BOUND && load.cpu <= HIGH / AIM * target;
    let to_scale = |sc: f64| down_to_step(sc).clamp(b.least, b.most);
    let next = match wanted {
        // The pixels are the cost: the scale they say.
        Some(sc) if pixel_bound && sc >= b.least as f64 => {
            let most = if rate < level.rate { b.most } else { (level.scale - STEP).max(b.least) };
            // A rate that the scale of `FAVOURED` holds is not left for a
            // smaller picture.
            let least = if rate < level.rate { b.least } else { (favoured as f32).min(most) };
            Level { scale: to_scale(sc).max(least).min(most), rate, ..level }
        }
        // They are not, or not enough: a rung, where there is one.
        _ if ladder => Level { rung: level.rung + 1, rate, ..level },
        // None: the least the scale may be.
        _ => Level { scale: wanted.map_or(b.least, to_scale), rate, ..level },
    };
    if next == level {
        let mut s = s;
        s.short = level.rate <= lowest + 0.5 && level.scale <= b.least && !ladder;
        s.settled = true;
        return s;
    }
    let why = if next.rate != level.rate {
        Why::Rate
    } else if next.rung != level.rung {
        Why::Ladder
    } else {
        Why::Down
    };
    change(s, now, next, load, why)
}

/// Whether a frame of `load` at `scale` would keep `rate` at the scale
/// `favoured`: under `HIGH` of its budget.
fn holds_at(load: &Load, scale: f32, share: f64, favoured: f64, rate: f64) -> bool {
    let budget = 1000.0 / rate;
    load.cpu <= HIGH * budget && load_at(load, scale, favoured as f32, share).gpu <= HIGH * budget
}

/// A higher rate, where the level's has held for as long as the last that
/// fell asks (`State::rate_hold`): at the largest picture that would hold
/// it as measured; else at the scale of `FAVOURED`, where it would hold it
/// with faster clocks (`State::slowed`).
fn faster(s: &State, load: &Load, rates: &[f64], now: f64) -> Option<Level> {
    let (b, level) = (s.bounds, s.level);
    let &rate = rates.iter().filter(|&&r| r > level.rate + 0.5).last()?;
    if now - s.changed < HOLD {
        return None;
    }
    if quick(rate, rates) {
        return quicker(s, load, rate, now);
    }
    if now - s.fell < s.rate_hold {
        return None;
    }
    let favoured = b.favoured * b.most as f64;
    if let Some(sc) = scale_for(load, level.scale, s.share, AIM * 1000.0 / rate).filter(|&sc| down_to_step(sc) as f64 >= favoured + STEP as f64) {
        return Some(Level { scale: down_to_step(sc).clamp(b.least, b.most), rate, ..level });
    }
    let slowed = if now - s.fell.max(s.raised) >= RATE_KEPT { CLOCKS } else { s.slowed };
    let quick = Load { cpu: load.cpu / slowed, gpu: load.gpu / slowed, ..*load };
    let least = up_to_step(favoured).clamp(b.least, b.most);
    holds_at(&quick, level.scale, s.share, favoured, rate).then_some(Level { scale: least, rate, ..level })
}

/// A rate over `SMOOTH`, where the whole picture at full detail would hold
/// it with room: each of its times under `AIM` of the budget, and the page's
/// with half the GPU's within it, for part of the GPU's work waits for the
/// page's (`up`). A Steam Deck with 7.3 ms and 8.1 did not hold 90.
fn quicker(s: &State, load: &Load, rate: f64, now: f64) -> Option<Level> {
    if !s.level.whole(&s.bounds) || now - s.left < s.quick_hold {
        return None;
    }
    let budget = 1000.0 / rate;
    let quick = Load { cpu: load.cpu / CLOCKS, gpu: load.gpu / CLOCKS, ..*load };
    (quick.frame() <= AIM * budget && quick.cpu + 0.5 * quick.gpu <= budget).then_some(Level { rate, ..s.level })
}

/// One step up, if the frame would still be under `AIM` of its budget:
/// a rung back, the scale up, or a step of the reach.
fn up(s: &State, load: &Load, rates: &[f64], now: f64) -> Option<(Level, Why)> {
    let (b, level) = (s.bounds, s.level);
    let budget = 1000.0 / level.rate;
    // A rung back: what it saved comes back. At the rate
    // that the scale was lowered for, after the scale of `FAVOURED`.
    if level.rung > 0 && (level.rate < SMOOTH - 0.5 || level.scale as f64 >= b.favoured * b.most as f64) {
        let saved = s.bought[level.rung].filter(|b| *b >= RUNG_BOUGHT).unwrap_or(0.25).min(0.5);
        if load.frame() / (1.0 - saved) <= AIM * budget {
            return Some((Level { rung: level.rung - 1, ..level }, Why::Up));
        }
    }
    // The scale up, as far as the model says stays under `AIM`, by a step
    // at least, by four at most.
    if level.scale < b.most && level.reach == 0 {
        // At a rate its clocks slowed for, a larger picture brings them
        // back up: its time goes with less than its pixels. There the
        // picture has the whole budget, for the rate is already given up.
        let low = level.rate < SMOOTH - 0.5;
        let load = &Load { gpu: load.gpu / if low { s.slowed } else { 1.0 }, ..*load };
        // One that a rate had to spare (`spared`) comes back as soon as it
        // holds, up to the scale of `FAVOURED`.
        let small = !low && (level.scale as f64) < b.favoured * b.most as f64;
        let aim = if low || small { HIGH } else { AIM };
        let sc = scale_for(load, level.scale, s.share, aim * budget).unwrap_or(0.0);
        // Where the page's own time bounds the frame, as far as the
        // GPU's stays under it.
        let sc = if load.cpu > aim * budget { scale_for(&Load { cpu: 0.0, ..*load }, level.scale, s.share, load.cpu).unwrap_or(0.0) } else { sc };
        let most = if small { up_to_step(b.favoured * b.most as f64) } else { b.most };
        let scale = down_to_step(sc).min(level.scale + 4.0 * STEP).min(most);
        let after = load_at(load, level.scale, scale, s.share);
        // Check the combined frame budget when part of the GPU work follows the page work.
        let fits = after.cpu + 0.5 * after.gpu <= budget;
        if scale > level.scale && fits && (after.frame() <= aim * budget || after.frame() <= load.frame() * 1.01) {
            return Some((Level { scale, ..level }, Why::Up));
        }
    }
    // Last, a step of the reach out: at the first rung, the most scale
    // and the display's own rate, where the frame would still be under
    // `REACH_AIM` of its budget with what the step adds, and the
    // buildings kept up for a hold; and where the step's cost is under
    // `REACH_ROOM` of the budget, and the reach has not come in for a hold.
    let top = rates.first().is_none_or(|&r| level.rate >= r - 0.5);
    let room = level.reach < b.reach && s.cost[level.reach + 1] <= REACH_ROOM && now - s.came_in >= s.reach_hold;
    if level.rung == 0 && level.scale >= b.most && top && room && now - s.behind >= s.hold {
        let added = s.added[level.reach + 1].map_or(REACH_HOPE, |a| a.max(REACH_LEAST));
        if load.frame() * (1.0 + added) <= REACH_AIM * budget {
            return Some((Level { reach: level.reach + 1, ..level }, Why::Farther));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device: a frame takes the page `cpu` ms, and the GPU `fixed`
    /// plus `pixels` times the picture's share of the most it may draw,
    /// ms; each rung saves `rung_saves` of the page's time and the GPU's
    /// fixed part (what the detail moves: triangles, selection) and 3%
    /// of its pixels' (fewer samples); on a display of `hz`, whose
    /// ticks the page draws at, no sooner than its rate allows and no
    /// faster than the frame.
    #[derive(Clone, Copy)]
    struct Device {
        hz: f64,
        cpu: f64,
        fixed: f64,
        pixels: f64,
        rung_saves: f64,
        timestamps: bool,
        /// Whether the GPU's time is known at all.
        gpu_known: bool,
        /// What each step of the reach adds to the page's time and the
        /// GPU's fixed part.
        reach_adds: f64,
        /// How much longer its frames take at less than the display's
        /// rate, its clocks slowed.
        idles: f64,
        /// Whether they come back up as far as a longer frame needs them.
        governed: bool,
    }

    impl Device {
        fn clocks(&self, level: &Level) -> f64 {
            if level.rate < self.hz - 0.5 { self.idles } else { 1.0 }
        }
        fn gpu(&self, level: &Level, most: f32) -> f64 {
            let rung = (1.0 - self.rung_saves).powi(level.rung as i32) * (1.0 + self.reach_adds).powi(level.reach as i32);
            let quick = self.fixed * rung + self.pixels * (level.scale as f64 / most as f64).powi(2) * 0.97f64.powi(level.rung as i32);
            let slow = quick * self.clocks(level);
            if self.governed { slow.min(quick.max(0.85 * 1000.0 / level.rate)) } else { slow }
        }
        fn cpu(&self, level: &Level) -> f64 {
            self.cpu * (1.0 - self.rung_saves).powi(level.rung as i32) * (1.0 + self.reach_adds).powi(level.reach as i32) * self.clocks(level)
        }
    }

    const MAC: Bounds = Bounds { least: 0.25, most: 1.0, start: 0.625, favoured: FAVOURED, reach: 0 };

    /// Flies `device` for `seconds` from `s`, `stall` adding to one frame
    /// at that time, ms, a pause of the tab from `pause` for a few
    /// seconds; the levels it went through, with when.
    fn fly(mut s: State, device: impl Fn(f64) -> Device, from: f64, seconds: f64, events: &[(f64, &str)]) -> (State, Vec<(f64, Level)>) {
        let mut now = from;
        let mut given: f64 = f64::NEG_INFINITY;
        let mut gpu_free: f64 = from;
        let mut last_done: f64 = from;
        let mut levels = vec![(now, s.level)];
        let mut events: Vec<(f64, &str)> = events.to_vec();
        // The panel's rate where the program set it (`State::wanted`),
        // and a setting on its way: a display takes some time to change.
        let mut panel: Option<f64> = None;
        let mut setting: Option<(f64, f64)> = None;
        while now < from + seconds * 1000.0 {
            let d = device(now);
            if let Some((_, hz)) = setting.filter(|(at, _)| *at <= now) {
                panel = Some(hz);
                setting = None;
            }
            let tick = 1000.0 / panel.unwrap_or(d.hz);
            if let Some(i) = events.iter().position(|e| e.0 <= now) {
                let (_, what) = events.remove(i);
                match what {
                    "pause" => {
                        now += 5000.0;
                        gpu_free = now;
                    }
                    "stall" => {
                        gpu_free = now + 400.0;
                    }
                    _ => unreachable!(),
                }
            }
            s = step(s, Input::Tick(now));
            let budget = 1000.0 / s.level.rate;
            let cpu = d.cpu(&s.level);
            // The page draws when a frame of its rate has passed, the
            // GPU free, and its own work for the last done: a call that
            // comes while it is still at work waits for the next.
            if now - given >= budget - tick / 2.0 && gpu_free <= now + tick && now - given >= cpu - 1e-6 {
                let gpu = d.gpu(&s.level, s.bounds.most);
                let start = gpu_free.max(now + cpu);
                let done = start + gpu;
                gpu_free = done;
                given = now;
                let measured = if d.timestamps { gpu } else { (done - (now + cpu).max(last_done)).max(0.0) };
                s = step(s, Input::Frame(Sample { now: done, interval: done - last_done, cpu, gpu: d.gpu_known.then_some(measured) }));
                last_done = done;
            }
            if levels.last().map(|l| l.1) != Some(s.level) {
                levels.push((now, s.level));
            }
            let wanted = s.wanted();
            if !s.modes.is_empty() && (wanted - panel.unwrap_or(d.hz)).abs() > 0.5 && setting.is_none_or(|(_, hz)| hz != wanted) {
                setting = Some((now + 600.0, wanted));
            }
            now += tick;
        }
        (s, levels)
    }

    fn device(hz: f64, cpu: f64, fixed: f64, pixels: f64) -> Device {
        Device { hz, cpu, fixed, pixels, rung_saves: 0.2, timestamps: true, gpu_known: true, reach_adds: 0.15, idles: 1.0, governed: false }
    }

    fn frame_ms(s: &State, d: &Device) -> f64 {
        d.gpu(&s.level, s.bounds.most).max(d.cpu(&s.level))
    }

    /// No change in the last `quiet` seconds of the flight.
    fn holds(levels: &[(f64, Level)], end: f64, quiet: f64) {
        assert!(levels.iter().all(|(at, _)| *at <= end - quiet * 1000.0), "changed in the last {quiet} s: {levels:?}");
    }

    /// A Steam Deck's 1280 by 720 at one pixel to a CSS pixel, with the
    /// reach.
    const DECK: Bounds = Bounds { least: 0.5, most: 1.0, start: 1.0, favoured: FAVOURED, reach: REACH.len() - 1 };

    fn start(bounds: Bounds) -> State {
        State::new(0.0, bounds, None)
    }

    #[test]
    fn the_bounds_are_in_css_pixels() {
        // The user's Mac: two device pixels to a CSS pixel.
        let b = bounds((3024, 1726), 2.0);
        assert_eq!((b.least, b.most, b.start), (0.25, 1.0, 0.625));
        // A phone of three: never more than two to a CSS pixel, never
        // less than 640 by 360 pixels in all.
        let b = bounds((1170, 2532), 3.0);
        assert_eq!(b.most, 0.625);
        assert!(b.least as f64 * b.least as f64 * 1170.0 * 2532.0 >= LEAST_PIXELS, "{b:?}");
        assert!(b.start <= b.most);
        // A laptop at one: half its canvas at least, the whole at most.
        let b = bounds((1920, 1080), 1.0);
        assert_eq!((b.least, b.most, b.start), (0.5, 1.0, 1.0));
        // The gallery's canvas.
        assert_eq!(bounds((1280, 720), 1.0).most, 1.0);
    }

    #[test]
    fn the_rates_of_displays() {
        assert_eq!(rates(60.0), [60.0, 30.0]);
        assert_eq!(rates(120.0), [120.0, 60.0, 40.0, 30.0]);
        assert_eq!(rates(90.0), [90.0, 45.0, 30.0]);
        assert_eq!(rates(30.0), [30.0]);
        assert_eq!(rates(144.0), [144.0, 72.0, 48.0, 36.0]);
    }

    #[test]
    fn the_rates_with_display_modes() {
        assert_eq!(choices(90.0, &[]), [90.0, 45.0, 30.0]);
        assert_eq!(choices(90.0, &[90.0, 60.0]), [90.0, 60.0, 45.0, 30.0]);
        assert_eq!(choices(60.0, &[90.0]), [90.0, 60.0, 45.0, 30.0]);
        assert_eq!(choices(144.0, &[120.0, 60.0]), [144.0, 120.0, 72.0, 60.0, 48.0, 40.0, 36.0, 30.0]);
        let mut s = start(DECK);
        s.display = 90.0;
        s.level.rate = 60.0;
        // No mode: the display's own, which cannot pace 60 evenly.
        assert_eq!(s.wanted(), 90.0);
        s = step(s, Input::Modes([90.0, 60.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
        assert_eq!(s.modes, [90.0, 60.0]);
        assert_eq!(s.wanted(), 60.0);
        s.level.rate = 45.0;
        assert_eq!(s.wanted(), 90.0);
        s.level.rate = 30.0;
        assert_eq!(s.wanted(), 90.0, "30 is paced by the display as it is");
    }

    /// A Steam Deck OLED's 90 Hz panel, a frame of 16.5 ms at full
    /// size: 45 where the panel is fixed; 60 where the program can set
    /// it to 60, and the panel is then set.
    #[test]
    fn ninety_hz_takes_sixty_where_the_display_can_be_set() {
        let d = device(90.0, 9.0, 2.5, 14.0);
        let (s, levels) = fly(start(DECK), |_| d, 0.0, 60.0, &[]);
        println!("fixed: {levels:?}");
        assert_eq!(s.level.rate, 45.0, "{levels:?}");
        let mut s = start(DECK);
        s = step(s, Input::Modes([90.0, 60.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
        let (s, levels) = fly(s, |_| d, 0.0, 60.0, &[]);
        println!("modes: {levels:?}");
        assert_eq!((s.level.rate, s.display, s.wanted()), (60.0, 60.0, 60.0), "{levels:?}");
        // The rate held: its frames within its budget.
        assert!(frame_ms(&s, &d) <= 1000.0 / 60.0, "{:?}", s.level);
        holds(&levels, 60_000.0, 20.0);
    }

    /// A light frame on a 60 Hz display: full size, 60, at once.
    #[test]
    fn a_light_frame_rises_to_full_size_at_sixty_and_holds() {
        let d = device(60.0, 3.0, 1.0, 7.0);
        let (s, levels) = fly(start(MAC), |_| d, 0.0, 30.0, &[]);
        assert_eq!(s.level, Level { scale: 1.0, rung: 0, rate: 60.0, reach: 0 }, "{levels:?}");
        holds(&levels, 30_000.0, 15.0);
    }

    /// Pixel-bound, as the user's Mac at its canvas: 3.5 times the
    /// 3060's 14 ms at full size. 60 would ask a scale of 0.4, so it
    /// holds 30, at the largest picture that keeps it.
    #[test]
    fn pixel_bound_holds_thirty_at_the_largest_picture_that_keeps_it() {
        let d = device(60.0, 4.0, 4.0, 45.0);
        let (s, levels) = fly(start(MAC), |_| d, 0.0, 40.0, &[]);
        let ms = frame_ms(&s, &d);
        println!("{levels:?}: {ms:.1} ms");
        assert_eq!((s.level.rate, s.level.rung), (30.0, 0));
        assert!(ms <= HIGH * 1000.0 / 30.0, "{:?} at {ms:.1} ms", s.level);
        assert!(ms >= AIM * 1000.0 / 30.0 - 3.0, "{:?} at {ms:.1} ms: headroom left", s.level);
        holds(&levels, 40_000.0, 20.0);
        assert!(levels.len() <= 6, "{levels:?}");
    }

    /// A device just over 60's budget by the page's own time keeps 60 by
    /// the ladder, not by halving its rate.
    #[test]
    fn just_over_sixty_by_its_own_time_keeps_sixty_by_the_ladder() {
        let d = device(60.0, 17.5, 1.0, 5.0);
        let (s, levels) = fly(start(MAC), |_| d, 0.0, 40.0, &[]);
        println!("{levels:?}");
        assert_eq!(s.level.rate, 60.0, "{levels:?}");
        assert!(s.level.rung >= 1);
        assert!(frame_ms(&s, &d) <= HIGH * 1000.0 / 60.0);
        holds(&levels, 40_000.0, 20.0);
    }

    /// A frame that costs over 90% of 60's budget and still comes every
    /// tick keeps its level: the rate is held.
    #[test]
    fn a_rate_held_is_kept_whatever_its_cost_says() {
        let d = device(60.0, 16.0, 1.0, 5.0);
        let (s, levels) = fly(start(MAC), |_| d, 0.0, 40.0, &[]);
        assert_eq!((s.level.rate, s.level.rung), (60.0, 0), "{levels:?}");
    }

    /// A device that holds 60 at a scale over `FAVOURED` keeps 60.
    #[test]
    fn sixty_is_kept_where_a_favoured_scale_holds_it() {
        let d = device(60.0, 4.0, 2.0, 16.0);
        let (s, levels) = fly(start(MAC), |_| d, 0.0, 30.0, &[]);
        println!("{levels:?}");
        assert_eq!(s.level.rate, 60.0);
        assert!(s.level.scale >= 0.75 && frame_ms(&s, &d) <= HIGH * 1000.0 / 60.0, "{:?}", s.level);
        holds(&levels, 30_000.0, 15.0);
    }

    /// CPU-bound: the page's own 40 ms a frame. No scale helps; the
    /// ladder does, and the scale does not come down.
    #[test]
    fn cpu_bound_climbs_the_ladder_not_down_the_scale() {
        let d = device(60.0, 40.0, 2.0, 6.0);
        let (s, levels) = fly(start(MAC), |_| d, 0.0, 60.0, &[]);
        println!("{levels:?}");
        assert!(s.level.rung >= 1, "{:?}", s.level);
        assert_eq!(s.level.rate, 30.0);
        assert!(s.level.scale >= MAC.start, "{levels:?}");
        // The rate held: its frames within its budget.
        assert!(frame_ms(&s, &d) <= 1000.0 / 30.0);
        holds(&levels, 60_000.0, 20.0);
    }

    /// Geometry-bound: the GPU's time hardly goes with the pixels. A step
    /// of the scale shows it; the ladder carries the rest, and the scale
    /// comes back up.
    #[test]
    fn geometry_bound_climbs_the_ladder() {
        let d = device(60.0, 5.0, 38.0, 6.0);
        let (s, levels) = fly(start(Bounds { least: 0.5, most: 1.0, start: 1.0, favoured: FAVOURED, reach: 0 }), |_| d, 0.0, 60.0, &[]);
        println!("{levels:?} share {}", s.share);
        assert!(s.level.rung >= 1, "{:?}", s.level);
        assert!(s.share < PIXEL_BOUND);
        assert!(frame_ms(&s, &d) <= 1000.0 / 30.0, "{:?}", s.level);
        assert!(s.level.scale > 0.5, "{:?}", s.level);
        holds(&levels, 60_000.0, 20.0);
    }

    /// A phone growing hot: its frame grows from 20 to 45 ms over five
    /// minutes. The level follows it down, a step at a time, and never
    /// leaves the frame over its budget for long.
    #[test]
    fn a_thermal_ramp_is_followed_down() {
        let phone = bounds((1170, 2532), 3.0);
        let ramp = |now: f64| {
            let heat = 1.0 + 1.25 * (now / 300_000.0).min(1.0);
            device(60.0, 6.0, 4.0 * heat, 16.0 * heat)
        };
        let s = State::new(0.0, phone, None);
        let (s, levels) = fly(s, ramp, 0.0, 360.0, &[]);
        println!("{levels:?}");
        let d = ramp(360_000.0);
        assert!(frame_ms(&s, &d) <= 1000.0 / s.level.rate, "{:?}: {} ms", s.level, frame_ms(&s, &d));
        assert_eq!(s.level.rate, 30.0);
        // Changes come down, with no more than one taken back between. The
        // detail that kept the higher rate comes back at the lower one.
        let ups = levels.windows(2).filter(|w| w[1].1.scale > w[0].1.scale || (w[1].1.rung < w[0].1.rung && w[1].1.rate > 30.0)).count();
        assert!(ups <= levels.len() / 3, "{levels:?}");
        holds(&levels, 360_000.0, 30.0);
    }

    /// One frame held up 400 ms by a tile's meshing: nothing changes.
    #[test]
    fn a_single_stall_moves_nothing() {
        let d = device(60.0, 3.0, 2.0, 7.0);
        let (s, _) = fly(start(MAC), |_| d, 0.0, 20.0, &[]);
        let before = s.level;
        let (s, levels) = fly(s, |_| d, 20_000.0, 20.0, &[(25_000.0, "stall")]);
        assert_eq!(s.level, before, "{levels:?}");
        assert_eq!(levels.len(), 1, "{levels:?}");
    }

    /// The tab hidden for five seconds: nothing measured across it, and
    /// the level as it was.
    #[test]
    fn a_hidden_tab_moves_nothing() {
        let d = device(60.0, 4.0, 4.0, 45.0);
        let (s, _) = fly(start(MAC), |_| d, 0.0, 40.0, &[]);
        let before = s.level;
        let (s, levels) = fly(s, |_| d, 40_000.0, 30.0, &[(50_000.0, "pause")]);
        assert_eq!(s.level, before, "{levels:?}");
    }

    /// A 120 Hz display: 120 where it holds, else 60, else lower; never
    /// a rate it cannot pace evenly.
    #[test]
    fn a_120_hz_display() {
        let (s, _) = fly(start(MAC), |_| device(120.0, 2.0, 1.0, 4.0), 0.0, 30.0, &[]);
        assert_eq!((s.level.rate, s.level.scale), (120.0, 1.0));
        assert_eq!(s.display, 120.0);
        let (s, levels) = fly(start(MAC), |_| device(120.0, 3.0, 2.0, 11.0), 0.0, 30.0, &[]);
        println!("{levels:?}");
        assert_eq!(s.level.rate, 60.0);
        assert!(s.level.scale >= 0.75);
        let (s, levels) = fly(start(MAC), |_| device(120.0, 4.0, 4.0, 45.0), 0.0, 40.0, &[]);
        println!("{levels:?}");
        assert!(s.level.rate == 30.0 || s.level.rate == 40.0, "{:?}", s.level);
    }

    /// The Steam Deck's own 90 Hz panel on the flight of 2026-12-27, 04:57 to
    /// 05:00 UTC, over the Peninsula: what the whole picture at full detail
    /// took there, as the program's log has it, ms: from when, the page's
    /// time and the GPU's.
    const PENINSULA: [(f64, f64, f64); 8] = [(0.0, 8.1, 12.5), (74.8, 10.7, 19.2), (102.7, 11.4, 19.9), (138.0, 11.3, 18.0), (153.0, 12.6, 17.9), (159.7, 11.3, 16.6), (193.7, 12.4, 17.3), (215.0, 14.4, 33.4)];

    /// Flies it for `seconds`. At 90 the frames came 16.6 ms apart, whatever
    /// the picture's size and detail.
    fn fly_peninsula(mut s: State, seconds: f64) -> Vec<(f64, Level)> {
        let (mut now, mut tick, mut levels) = (0.0, 0.0, vec![(0.0, s.level)]);
        while now < seconds * 1000.0 {
            let (_, cpu, gpu) = *PENINSULA.iter().rev().find(|row| row.0 * 1000.0 <= now).unwrap();
            let gpu = gpu * (0.46 + 0.54 * (s.level.scale as f64).powi(2)) * [1.0, 0.95, 0.9][s.level.rung];
            let least = if s.level.rate > 60.0 { 16.6 } else { 1000.0 / s.level.rate };
            let interval = least.max(cpu).max(gpu);
            now += interval;
            while tick <= now {
                s = step(s, Input::Tick(tick));
                tick += 1000.0 / 90.0;
            }
            s = step(s, Input::Frame(Sample { now, interval, cpu, gpu: Some(gpu) }));
            if levels.last().map(|l| l.1) != Some(s.level) {
                levels.push((now, s.level));
            }
        }
        levels
    }

    /// There it holds 45 with the whole picture at full detail, after one try
    /// at 90 of a few seconds. The controller of that day changed 23 times.
    #[test]
    fn a_90_hz_panel_holds_45_over_the_peninsula() {
        let levels = fly_peninsula(start(DECK), 215.0);
        println!("{levels:?}");
        assert!(levels.iter().all(|(_, l)| l.scale == 1.0 && l.rung == 0), "{levels:?}");
        let tries: Vec<f64> = levels.windows(2).filter(|w| w[0].1.rate == 90.0).map(|w| w[1].0 - w[0].0).collect();
        assert!(tries.len() <= 1 && tries.iter().all(|t| *t <= 5000.0), "{levels:?}");
        assert_eq!(levels.last().unwrap().1.rate, 45.0);
        // The last seconds, where the GPU took 33 ms: a lower level, by the
        // rules for 60 and less.
        let levels = fly_peninsula(start(DECK), 235.0);
        let l = levels.last().unwrap().1;
        assert!(l.rate <= 45.0 && l.rate >= 30.0, "{levels:?}");
    }

    /// A light scene on that panel holds 90, though its clocks are slow at
    /// 45: high over the sea, and with a level saved at 45.
    #[test]
    fn a_90_hz_panel_holds_90_over_the_sea() {
        for idles in [1.0, 1.4] {
            let d = Device { idles, ..device(90.0, 4.5, 2.0, 4.0) };
            for saved in [None, Some(Level { scale: 1.0, rung: 0, rate: 45.0, reach: 0 })] {
                let (s, levels) = fly(State::new(0.0, DECK, saved), |_| d, 0.0, 120.0, &[]);
                println!("{levels:?}");
                assert_eq!((s.level.rate, s.level.scale, s.level.rung), (90.0, 1.0, 0), "{levels:?}");
                let since = levels.iter().find(|(_, l)| l.rate == 90.0).unwrap().0;
                assert!(since < 10_000.0 && levels.iter().all(|(at, l)| *at < since || l.rate == 90.0), "{levels:?}");
            }
        }
    }

    /// A 75 Hz display, with only 37.5 below, holds 75 with a smaller picture.
    /// One that can be set to 60 holds that with the whole picture.
    #[test]
    fn a_75_hz_display_does_not_fall_to_37() {
        let d = device(75.0, 5.0, 2.0, 13.0);
        let (s, levels) = fly(start(DECK), |_| d, 0.0, 120.0, &[]);
        assert!(levels.iter().all(|(_, l)| l.rate > 45.0), "{levels:?}");
        assert!(s.level.rate == 75.0 && (0.75..1.0).contains(&s.level.scale), "{levels:?}");
        let s = step(start(DECK), Input::Modes([75.0, 60.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
        let (s, levels) = fly(s, |_| d, 0.0, 120.0, &[]);
        assert_eq!((s.level.rate, s.level.scale, s.level.rung), (60.0, 1.0, 0), "{levels:?}");
    }

    /// No rate over 60 has a smaller picture or less detail, on a display with
    /// a rate of 45 or more below it, for any load; and what drops out of one does not come back at once.
    #[test]
    fn a_rate_over_60_costs_no_picture_and_does_not_swing() {
        for hz in [90.0, 120.0, 144.0] {
            for period in [5_000.0, 13_000.0, 47_000.0, 170_000.0] {
                let (light, heavy) = (Device { idles: 1.4, ..device(hz, 3.0, 1.0, 3.0) }, Device { idles: 1.4, ..device(hz, 11.0, 5.0, 17.0) });
                let d = |now: f64| if (now / period) as u64 % 2 == 0 { light } else { heavy };
                for bounds in [DECK, MAC] {
                    let (_, levels) = fly(start(bounds), d, 0.0, 1200.0, &[]);
                    assert!(levels.iter().all(|(_, l)| l.rate <= 60.0 || (l.scale == bounds.most && l.rung == 0)), "{hz} {period}: {levels:?}");
                    let over = |l: &Level| l.rate > 60.0;
                    let left: Vec<f64> = levels.windows(2).filter(|w| over(&w[0].1) && !over(&w[1].1)).map(|w| w[1].0).collect();
                    let back: Vec<f64> = levels.windows(2).filter(|w| !over(&w[0].1) && over(&w[1].1)).map(|w| w[1].0).collect();
                    assert!(period < 47_000.0 || !left.is_empty(), "{hz} {period}: it holds the light scene");
                    for at in &left {
                        assert!(back.iter().all(|b| b < at || b - at >= QUICK_HOLD), "{hz} {period}: left {left:?}, back {back:?}");
                    }
                }
            }
        }
    }

    /// A try that fails goes back to the rate that held before it, though the
    /// frame takes nearly all of that rate's budget.
    #[test]
    fn a_failed_try_goes_back_to_where_it_came_from() {
        let d = device(144.0, 8.25, 2.475, 14.025);
        let s = step(start(DECK), Input::Modes([144.0, 120.0, 60.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
        let (_, levels) = fly(s, |_| d, 0.0, 60.0, &[]);
        assert!(levels.iter().all(|(_, l)| l.rate >= 60.0 && l.scale == 1.0), "{levels:?}");
        assert_eq!(levels.last().unwrap().1.rate, 60.0);
    }

    /// Tiles that arrive together for two seconds do not cost 90; the page's
    /// own time over it for longer does.
    #[test]
    fn a_burst_of_tiles_does_not_leave_90() {
        let d = |until: f64| move |now: f64| device(90.0, if (30_000.0..until).contains(&now) { 14.0 } else { 4.0 }, 2.0, 4.0);
        let (_, short) = fly(start(DECK), d(31_500.0), 0.0, 60.0, &[]);
        assert!(short.iter().all(|(at, l)| *at < 10_000.0 || l.rate == 90.0), "{short:?}");
        let (s, long) = fly(start(DECK), d(60_000.0), 0.0, 60.0, &[]);
        assert_eq!((s.level.rate, s.level.scale, s.level.rung), (45.0, 1.0, 0), "{long:?}");
    }

    /// A level saved with a rate over 60 and less than the whole picture
    /// starts at a rate up to 60.
    #[test]
    fn a_saved_rate_over_60_needs_the_whole_picture() {
        let saved = |scale, rung| State::new(0.0, DECK, Some(Level { scale, rung, rate: 90.0, reach: 0 })).level.rate;
        assert_eq!([saved(1.0, 0), saved(0.75, 0), saved(1.0, 1)], [90.0, 60.0, 60.0]);
    }

    /// Without the GPU's timestamps (Firefox) the GPU's time is the
    /// frame's work start to done: the same levels, about.
    #[test]
    fn without_timestamps() {
        for (cpu, fixed, pixels) in [(4.0, 4.0, 45.0), (3.0, 1.0, 7.0), (40.0, 2.0, 6.0)] {
            let timed = Device { timestamps: true, ..device(60.0, cpu, fixed, pixels) };
            let untimed = Device { timestamps: false, ..timed };
            let (a, _) = fly(start(MAC), |_| timed, 0.0, 60.0, &[]);
            let (b, levels) = fly(start(MAC), |_| untimed, 0.0, 60.0, &[]);
            println!("{levels:?}");
            assert_eq!((a.level.rate, a.level.rung), (b.level.rate, b.level.rung), "{cpu} {fixed} {pixels}");
            assert!((a.level.scale - b.level.scale).abs() <= 2.0 * STEP, "{:?} {:?}", a.level, b.level);
            holds(&levels, 60_000.0, 20.0);
        }
    }

    /// No GPU time at all: the frames' coming is enough to come down.
    #[test]
    fn without_any_gpu_time_the_cadence_brings_it_down() {
        let d = Device { gpu_known: false, ..device(60.0, 4.0, 4.0, 45.0) };
        let (s, levels) = fly(start(MAC), |_| d, 0.0, 120.0, &[]);
        println!("{levels:?}");
        assert!(frame_ms(&s, &d) <= 1000.0 / s.level.rate, "{:?}", s.level);
        // Blind, it tries a step up now and then, less and less often:
        // a browser always has the time to work done, and this is the
        // fallback beyond it.
        assert!(s.hold >= 2.0 * HOLD && s.rate_hold == RATE_KEPT, "{} {}", s.hold, s.rate_hold);
        let late_tries = levels.iter().filter(|(at, l)| *at > 60_000.0 && l.rate == 60.0).count();
        assert!(levels.len() <= 14 && late_tries <= 2, "{levels:?}");
    }

    /// A level saved is where the page starts, within the bounds.
    #[test]
    fn the_saved_level_is_the_start() {
        let saved = Level { scale: 0.8125, rung: 1, rate: 30.0, reach: 0 };
        let s = State::new(0.0, MAC, Some(saved));
        assert_eq!((s.level, s.why), (saved, Why::Saved));
        let s = State::new(0.0, Bounds { least: 0.5, most: 0.75, start: 0.75, favoured: FAVOURED, reach: 0 }, Some(saved));
        assert_eq!(s.level.scale, 0.75);
        // And a device that holds it stays there.
        let d = device(60.0, 4.0, 4.0, 45.0);
        let (s, _) = fly(start(MAC), |_| d, 0.0, 40.0, &[]);
        let (t, levels) = fly(State::new(0.0, MAC, Some(s.level)), |_| d, 0.0, 30.0, &[]);
        assert!(levels.len() <= 2, "{levels:?}");
        assert_eq!(t.level.rate, s.level.rate);
    }

    /// A lighter scene after a heavy one: back to 60 and the full size.
    #[test]
    fn it_comes_back() {
        let heavy = device(60.0, 4.0, 4.0, 45.0);
        let (s, _) = fly(start(MAC), |_| heavy, 0.0, 40.0, &[]);
        assert_eq!(s.level.rate, 30.0);
        let light = device(60.0, 3.0, 1.0, 7.0);
        let (s, levels) = fly(s, |_| light, 40_000.0, 60.0, &[]);
        println!("{levels:?}");
        assert_eq!(s.level, Level { scale: 1.0, rung: 0, rate: 60.0, reach: 0 });
    }

    /// The Steam Deck of the session records: at 30 its clocks slow.
    fn deck(cpu: f64, fixed: f64, pixels: f64) -> Device {
        Device { idles: 1.4, rung_saves: 0.1, ..device(60.0, cpu, fixed, pixels) }
    }

    /// Two seconds of tiles that arrive together after take-off (record of
    /// 2026-12-24, 05:30:06 UTC): the rate stays.
    #[test]
    fn a_short_load_of_the_page_does_not_halve_the_rate() {
        let d = |now: f64| if (30_000.0..32_000.0).contains(&now) { deck(27.0, 5.0, 17.0) } else { deck(11.0, 5.0, 17.0) };
        let (_, levels) = fly(start(DECK), d, 0.0, 90.0, &[]);
        println!("{levels:?}");
        assert!(levels.iter().all(|(_, l)| l.rate == 60.0), "{levels:?}");
    }

    /// A load that lasts takes the rate down. After it, the rate comes
    /// back within ten seconds, though each frame measures as too long for
    /// it at the slower clocks.
    #[test]
    fn the_rate_comes_back_though_the_clocks_have_slowed() {
        let light = deck(11.0, 5.0, 17.0);
        let d = |now: f64| if (30_000.0..50_000.0).contains(&now) { deck(27.0, 12.0, 30.0) } else { light };
        let (s, levels) = fly(start(DECK), d, 0.0, 120.0, &[]);
        println!("{levels:?}");
        assert!(levels.iter().any(|(at, l)| (30_000.0..50_000.0).contains(at) && l.rate == 30.0), "{levels:?}");
        let low = Level { rate: 30.0, ..s.level };
        assert!(light.gpu(&low, 1.0) > HIGH * 1000.0 / 60.0, "a frame at 30 does not say that 60 holds");
        assert_eq!(s.level.rate, 60.0, "{levels:?}");
        let back = levels.iter().rev().take_while(|(_, l)| l.rate == 60.0).last().unwrap().0;
        assert!(back <= 50_000.0 + RATE_HOLD + 6000.0, "{levels:?}");
        holds(&levels, 120_000.0, 20.0);
    }

    /// Two bursts of tiles within a minute: the rate comes back after
    /// `RATE_BURST`, and the second time after twice that.
    #[test]
    fn a_burst_of_tiles_costs_the_rate_for_seconds() {
        let d = |now: f64| if (20_000.0..26_000.0).contains(&now) || (45_000.0..51_000.0).contains(&now) { deck(27.0, 5.0, 17.0) } else { deck(11.0, 5.0, 17.0) };
        let (_, levels) = fly(State { raised: 0.0, ..start(DECK) }, d, 0.0, 120.0, &[]);
        println!("{levels:?}");
        let low: Vec<f64> = levels.windows(2).filter(|w| w[0].1.rate != w[1].1.rate).map(|w| w[1].0).collect();
        assert!(matches!(low[..], [a, b, c, d] if b - a < RATE_BURST + 3000.0 && d - c < 2.0 * RATE_BURST + 3000.0), "{levels:?}");
    }

    /// The city comes into view: the scale falls within a few frames, not
    /// after a window. The rate stays.
    #[test]
    fn the_scale_falls_at_once_where_much_comes_into_view() {
        // Each time a little different, as measured times are.
        let d = |now: f64| if now < 30_000.0 { deck(10.0, 3.0, 9.0) } else { deck(10.0, 4.0 + (now % 7.0) * 0.001, 16.5) };
        let (_, levels) = fly(start(DECK), d, 0.0, 60.0, &[]);
        println!("{levels:?}");
        let after: Vec<_> = levels.iter().filter(|(at, _)| *at > 30_000.0).collect();
        assert!(after[0].0 < 30_000.0 + 10.0 * 1000.0 / 60.0 && after[0].1.scale < 1.0, "{levels:?}");
        assert!(after.iter().all(|(_, l)| l.rate == 60.0 && l.scale >= 0.75), "{levels:?}");
    }

    /// The scale rises, the city comes into view, and the tiles that the
    /// larger picture asked for are on their way for five seconds: it
    /// falls within a few frames all the same.
    #[test]
    fn a_scale_that_is_too_much_falls_while_its_tiles_come() {
        let mut s = State::new(0.0, DECK, None);
        let mut fell = None;
        for n in 0..300 {
            let now = n as f64 * 1000.0 / 60.0;
            s = step(s, Input::Tick(now));
            s = step(s, Input::Loading(now));
            // Each time a little different, as measured times are.
            let gpu = if now < 1000.0 { 8.0 } else { 20.0 } + (n % 7) as f64 * 0.01;
            s = step(s, Input::Frame(Sample { now, interval: 16.7, cpu: 11.0, gpu: Some(gpu) }));
            assert!(s.load.is_none(), "no window is judged while they come");
            fell = fell.or((s.level.scale < 1.0).then_some(now));
        }
        assert!(fell.is_some_and(|at| (1000.0..1100.0).contains(&at)), "{fell:?}");
        assert!(s.level.scale >= 0.75 && s.level.rate == 60.0 && s.level.rung == 0, "{:?}", s.level);
    }

    /// San Carlos on the Steam Deck: the GPU's time at the scale of
    /// `FAVOURED` is a little over the budget. The detail goes down as far
    /// as it can before the rate does.
    #[test]
    fn a_gpu_over_by_little_takes_the_detail_and_not_the_rate() {
        let d = |now: f64| if now < 30_000.0 { deck(10.0, 3.0, 9.0) } else { deck(12.0, 9.0, 17.0) };
        let (s, levels) = fly(start(DECK), d, 0.0, 60.0, &[]);
        println!("{levels:?}");
        assert!(levels.iter().all(|(_, l)| l.rate == 60.0), "{levels:?}");
        assert!(s.level.rung > 0, "{levels:?}");
    }

    /// The same with no detail left to save, for two seconds: the rate
    /// stays. For longer and by more than the scale can save, it falls.
    #[test]
    fn a_gpu_over_by_little_for_a_short_time_keeps_the_rate() {
        let d = |until: f64| move |now: f64| Device { rung_saves: 0.0, ..if (30_000.0..until).contains(&now) { deck(10.0, 5.0, 22.0) } else { deck(10.0, 3.0, 9.0) } };
        let (_, short) = fly(start(DECK), d(32_000.0), 0.0, 60.0, &[]);
        assert!(short.iter().all(|(_, l)| l.rate == 60.0), "{short:?}");
        let much = |now: f64| Device { rung_saves: 0.0, ..if now >= 30_000.0 { deck(10.0, 5.0, 30.0) } else { deck(10.0, 3.0, 9.0) } };
        let (_, long) = fly(start(DECK), much, 0.0, 60.0, &[]);
        assert!(long.iter().any(|(_, l)| l.rate == 30.0), "{long:?}");
    }

    /// Palo Alto on the Steam Deck (the flight of 2026-12-27, 02:57 UTC): the
    /// view gets heavier while the detail eases, by nearly as much as the first
    /// rung saves. The detail stays down.
    #[test]
    fn a_view_that_gets_heavier_does_not_take_the_detail_back() {
        let mut s = State { level: Level { scale: 0.75, rung: 0, rate: 60.0, reach: 0 }, ..start(DECK) };
        let (mut now, mut tick, mut rungs) = (0.0, 0.0, vec![0]);
        while now < 25_000.0 {
            // The page's time, the GPU's and between the frames, as measured
            // at the first two; the last is lighter.
            let (cpu, gpu, interval) = [(14.9, 16.4, 20.2), (14.1, 16.0, 19.3), (12.5, 14.0, 16.7)][s.level.rung];
            now += interval;
            while tick <= now {
                s = step(s, Input::Tick(tick));
                tick += 1000.0 / 60.0;
            }
            s = step(s, Input::Frame(Sample { now, interval, cpu, gpu: Some(gpu) }));
            if rungs.last() != Some(&s.level.rung) {
                rungs.push(s.level.rung);
            }
        }
        assert_eq!((rungs, s.level.rate), (vec![0, 1, 2], 60.0), "{:?}", s.why);
    }

    /// Where no rung saves anything, the detail comes back, and is not taken
    /// again at once.
    #[test]
    fn a_ladder_that_saves_nothing_is_left() {
        let d = |now: f64| Device { rung_saves: 0.0, ..if now < 30_000.0 { deck(10.0, 3.0, 9.0) } else { deck(15.5, 5.0, 23.0) } };
        let (_, levels) = fly(start(DECK), d, 0.0, 90.0, &[]);
        println!("{levels:?}");
        let back = levels.windows(2).find(|w| w[1].1.rung < w[0].1.rung).expect("the detail comes back")[1];
        assert_eq!(back.1.rung, 0, "{levels:?}");
        assert!(levels.iter().all(|(at, l)| *at <= back.0 || *at >= back.0 + RUNG_RETRY || l.rung == 0), "{levels:?}");
    }

    /// One long frame, or two, of the GPU, and any number of the page's
    /// alone, are not a reason for a smaller picture.
    #[test]
    fn a_long_frame_does_not_lower_the_scale() {
        let mut s = State::new(0.0, DECK, None);
        for n in 0..1200 {
            let now = n as f64 * 1000.0 / 60.0;
            s = step(s, Input::Tick(now));
            // Each time a little different, as measured times are.
            let gpu = if n % 100 < 2 { 40.0 } else { 9.0 } + (n % 7) as f64 * 0.01;
            let cpu = if n % 100 > 80 { 30.0 } else { 8.0 };
            s = step(s, Input::Frame(Sample { now, interval: 16.7, cpu, gpu: Some(gpu) }));
            assert_eq!(s.level.scale, 1.0, "frame {n}: {:?}", s.why);
        }
    }

    /// San Francisco at night on the Steam Deck: 60 does not hold at the
    /// scale of `SPARED`. At 30 the picture is then the whole one.
    #[test]
    fn the_lower_rate_has_the_whole_picture() {
        let d = Device { governed: true, ..deck(12.0, 18.0, 11.0) };
        let (s, levels) = fly(start(DECK), |_| d, 0.0, 120.0, &[]);
        println!("{levels:?}");
        assert_eq!((s.level.rate, s.level.scale), (30.0, 1.0), "{levels:?}");
        let whole = levels.iter().rev().take_while(|(_, l)| l.rate == 30.0 && l.scale == 1.0).last().unwrap().0;
        assert!(whole <= 60_000.0, "{levels:?}");
    }

    /// The same night with a smaller picture asked for: 60 holds.
    #[test]
    fn a_smaller_picture_asked_for_holds_the_rate() {
        let d = Device { governed: true, ..deck(12.0, 4.0, 24.0) };
        let (s, levels) = fly(start(Bounds { favoured: 0.625, ..DECK }), |_| d, 0.0, 120.0, &[]);
        println!("{levels:?}");
        assert_eq!((s.level.rate, s.level.scale), (60.0, 0.625), "{levels:?}");
    }

    /// San José at night on the Steam Deck: a GPU a little over the budget
    /// keeps the median and is late every tenth frame or so.
    #[test]
    fn many_late_frames_take_a_rung_and_not_the_rate() {
        let begun = State { level: Level { scale: 0.75, rung: 0, rate: 60.0, reach: 0 }, ..start(DECK) };
        let (s, levels) = fly(begun, |_| deck(10.0, 6.0, 20.6), 0.0, 60.0, &[]);
        println!("{levels:?}");
        assert!(levels.iter().all(|(_, l)| l.rate == 60.0) && s.level.rung > 0, "{levels:?}");
    }

    /// The city on a dock at 1920 by 1080: what comes into view costs more
    /// than the first rung saves, and the second holds the rate
    /// (flights of 2026-12-29).
    #[test]
    fn the_last_rung_is_tried_before_the_rate_is_halved() {
        for heavy in [18.1, 18.4, 18.8, 19.4] {
            let begun = State { level: Level { scale: 0.75, rung: 1, rate: 60.0, reach: 0 }, ..start(DECK) };
            // The GPU's time at the first rung and a scale of 0.75.
            let fixed = (heavy - 15.0 * 0.75 * 0.75 * 0.97) / 0.85;
            let d = Device { rung_saves: 0.15, ..deck(7.0, fixed, 15.0) };
            let (s, levels) = fly(begun, |_| d, 0.0, 20.0, &[]);
            println!("{heavy}: {levels:?}");
            assert!(levels.iter().any(|(_, l)| l.rung == 2 && l.rate == 60.0), "{heavy}: {levels:?}");
            assert!(levels.iter().take_while(|(_, l)| l.rung < 2).all(|(_, l)| l.rate == 60.0), "{heavy}: {levels:?} {:?}", s.level);
        }
    }

    /// The same flight whole: the GPU's time at a scale of 0.75 and full
    /// detail, as measured. The rate holds to its end, and the picture is
    /// smaller for the heavy part only.
    #[test]
    fn a_heavy_part_of_a_city_costs_the_picture_and_not_the_rate() {
        let measured = [(0.0, 14.3), (30.0, 14.3), (38.0, 15.5), (42.0, 20.5), (52.0, 20.0), (56.0, 16.5), (70.0, 14.3), (120.0, 14.3)];
        let gpu = |t: f64| measured.windows(2).find(|w| t < w[1].0).map_or(14.3, |w| w[0].1 + (w[1].1 - w[0].1) * (t - w[0].0) / (w[1].0 - w[0].0));
        for pixels in [8.0, 11.0, 14.0] {
            for more in [-0.6, -0.3, 0.0, 0.3, 0.6] {
                let d = |now: f64| Device { rung_saves: 0.15, ..deck(7.0, gpu(now / 1000.0) + more - pixels * 0.75 * 0.75, pixels) };
                let begun = State { level: Level { scale: 0.75, rung: 0, rate: 60.0, reach: 0 }, ..start(DECK) };
                let (s, levels) = fly(begun, d, 0.0, 120.0, &[]);
                println!("{pixels} {more}: {levels:?}");
                assert!(levels.iter().all(|(_, l)| l.rate == 60.0), "{pixels} {more}: {levels:?}");
                assert!(s.level.scale >= 0.75, "{pixels} {more}: {levels:?}");
            }
        }
    }

    /// The picture goes under `FAVOURED` to keep 60, and to keep no other rate
    /// but the lowest. In the hand a Steam Deck's panel has 90, 45 and 30.
    #[test]
    fn a_picture_is_soft_for_60_and_not_for_45() {
        let small = |hz: f64, more: f64| {
            let heavy = move |now: f64| if now >= 30_000.0 { more } else { 1.0 };
            let d = |now: f64| Device { rung_saves: 0.15, ..device(hz, 7.0, 2.0 * heavy(now), 12.0 * heavy(now)) };
            let (_, levels) = fly(start(DECK), d, 0.0, 120.0, &[]);
            println!("{hz} x{more}: {levels:?}");
            let kept = levels.windows(2).filter(|w| w[0].1.rate == w[1].1.rate && w[1].1.scale < w[0].1.scale);
            kept.map(|w| w[1].1).filter(|l| (l.scale as f64) < FAVOURED && l.rate > 30.5).map(|l| l.rate).collect::<Vec<_>>()
        };
        for more in (10..40).map(|m| m as f64 / 10.0) {
            for hz in [90.0, 120.0, 144.0] {
                let rates = small(hz, more);
                assert!(rates.iter().all(|r| (EVEN + 0.5..SMOOTH + 0.5).contains(r)), "{hz} x{more}: {rates:?}");
            }
        }
        assert!((10..40).any(|m| small(60.0, m as f64 / 10.0).contains(&60.0)));
    }

    /// The rate does not go up, down, up and down again within a minute,
    /// whatever the load does.
    #[test]
    fn the_rate_does_not_swing() {
        for period in [7_000.0, 13_000.0, 20_000.0, 31_000.0, 47_000.0] {
            for heavy in [deck(11.0, 8.0, 24.0), deck(20.0, 5.0, 17.0), device(60.0, 11.0, 5.0, 28.0)] {
                let light = deck(11.0, 5.0, 17.0);
                let d = |now: f64| if (now / period) as u64 % 2 == 0 { light } else { heavy };
                let (_, levels) = fly(start(DECK), d, 0.0, 600.0, &[]);
                let falls: Vec<f64> = levels.windows(2).filter(|w| w[1].1.rate < w[0].1.rate).map(|w| w[1].0).collect();
                assert!(falls.windows(3).all(|f| f[2] - f[0] >= RATE_KEPT), "{period}: {falls:?}");
            }
        }
    }

    /// Where the higher rate does not hold with the faster clocks either,
    /// it is tried less and less often.
    #[test]
    fn a_rate_that_does_not_hold_is_tried_seldom() {
        let d = Device { rung_saves: 0.0, ..device(60.0, 11.0, 13.0, 15.5) };
        let (s, levels) = fly(start(DECK), |_| d, 0.0, 300.0, &[]);
        println!("{levels:?}");
        let tries = levels.windows(2).filter(|w| w[1].1.rate > w[0].1.rate).count();
        assert!(tries <= 5, "{tries}: {levels:?}");
        assert_eq!(s.rate_hold, RATE_KEPT);
        let at_30: f64 = levels.windows(2).filter(|w| w[0].1.rate == 30.0).map(|w| w[1].0 - w[0].0).sum();
        assert!(at_30 >= 0.75 * 300_000.0, "{at_30}: {levels:?}");
    }

    /// No hunting: on a device just over 60's budget at full size, a
    /// few changes and then none.
    #[test]
    fn it_does_not_hunt_at_the_edge() {
        for pixels in [13.0, 14.0, 15.0, 16.0, 17.0] {
            let d = device(60.0, 3.0, 1.5, pixels);
            let (_, levels) = fly(start(Bounds { least: 0.5, most: 1.0, start: 1.0, favoured: FAVOURED, reach: 0 }), |_| d, 0.0, 120.0, &[]);
            assert!(levels.len() <= 6, "{pixels}: {levels:?}");
            holds(&levels, 120_000.0, 60.0);
        }
    }

    /// Where nothing can hold 30: the least of everything, and said.
    #[test]
    fn where_thirty_cannot_be_held_it_says_so() {
        let d = Device { rung_saves: 0.05, ..device(60.0, 50.0, 30.0, 60.0) };
        let (s, _) = fly(start(MAC), |_| d, 0.0, 120.0, &[]);
        assert_eq!(s.level.rate, 30.0);
        assert!(s.short, "{:?}", s);
    }

    /// A device with room to spare at full size and 60 reaches out, a
    /// step at a time, as far as keeps its frame under `REACH_AIM`, and
    /// holds there.
    #[test]
    fn room_to_spare_reaches_out_and_holds() {
        let d = device(60.0, 3.0, 4.0, 3.0);
        let (s, levels) = fly(start(DECK), |_| d, 0.0, 90.0, &[]);
        println!("{levels:?}");
        // 7 ms, then 7.6, 8.3, 9.1 and 10.0 by the model: the fifth
        // step, hoped to add 20%, would be over 0.7 of 16.7 ms.
        assert_eq!((s.level.scale, s.level.rung, s.level.rate, s.level.reach), (1.0, 0, 60.0, 4), "{levels:?}");
        assert!(frame_ms(&s, &d) <= REACH_AIM * 1000.0 / 60.0);
        holds(&levels, 90_000.0, 40.0);
        assert!(levels.iter().all(|(_, l)| l.rung == 0 && l.reach() >= 1.0), "{levels:?}");
    }

    /// Where a step out costs more than hoped, it is taken back at once
    /// and not tried again: what it added is known.
    #[test]
    fn a_step_out_that_costs_too_much_is_taken_back_once() {
        let d = Device { reach_adds: 0.8, ..device(60.0, 3.0, 7.0, 2.0) };
        let (s, levels) = fly(start(DECK), |_| d, 0.0, 120.0, &[]);
        println!("{levels:?}");
        assert_eq!(s.level.reach, 0, "{levels:?}");
        let out = levels.iter().filter(|(_, l)| l.reach > 0).count();
        assert!(out <= 1, "stepped out {out} times: {levels:?}");
        assert!(levels.iter().all(|(_, l)| l.rate == 60.0 && l.rung == 0 && l.scale == 1.0), "{levels:?}");
    }

    /// A scene that grows heavier under a device reached out: the reach
    /// comes in before any frame is late, and the rate, the scale and
    /// the detail stay where they were.
    #[test]
    fn the_reach_gives_way_before_a_frame_is_late() {
        let light = device(60.0, 3.0, 4.0, 3.0);
        let heavy = device(60.0, 3.0, 7.0, 3.0);
        let (s, _) = fly(start(DECK), |_| light, 0.0, 90.0, &[]);
        assert_eq!(s.level.reach, 4);
        let (s, levels) = fly(s, |_| heavy, 90_000.0, 60.0, &[]);
        println!("{levels:?}");
        assert!(s.level.reach < 4, "{levels:?}");
        assert!(levels.iter().all(|(_, l)| l.rate == 60.0 && l.rung == 0 && l.scale == 1.0), "{levels:?}");
        // Each level it held was under the budget: no frame late.
        for (_, level) in &levels {
            let ms = heavy.gpu(level, 1.0).max(heavy.cpu(level));
            assert!(ms <= 1000.0 / 60.0, "{level:?} at {ms:.1} ms");
        }
    }

    /// A device that holds 60 at full size without the reach is never
    /// drawn with less detail, a smaller picture or a lower rate than
    /// that, whatever the reach does.
    #[test]
    fn the_reach_never_takes_detail_below_full() {
        for (fixed, pixels) in [(2.0, 3.0), (4.0, 4.0), (6.0, 5.0), (8.0, 4.0)] {
            let d = device(60.0, 3.0, fixed, pixels);
            let (_, levels) = fly(start(DECK), |_| d, 0.0, 120.0, &[]);
            assert!(levels.iter().skip(1).all(|(_, l)| l.rung == 0 && l.scale == 1.0 && l.rate == 60.0), "{fixed} {pixels}: {levels:?}");
        }
    }

    /// Without the reach in its bounds (a memory budget, or the GPU's
    /// time not measured) a page never reaches out.
    #[test]
    fn bounds_without_the_reach_keep_it_in() {
        let d = device(60.0, 2.0, 1.0, 2.0);
        let (s, levels) = fly(start(Bounds { reach: 0, ..DECK }), |_| d, 0.0, 60.0, &[]);
        assert!(levels.iter().all(|(_, l)| l.reach == 0), "{levels:?}");
        assert_eq!(s.level.reach, 0);
    }

    /// Buildings that fall behind the flight bring the reach in a step,
    /// and keep it from going out again while they do.
    #[test]
    fn buildings_behind_bring_the_reach_in() {
        let d = device(60.0, 3.0, 4.0, 3.0);
        let (s, _) = fly(start(DECK), |_| d, 0.0, 90.0, &[]);
        assert_eq!(s.level.reach, 4);
        // Behind every 4 s for 40 s, as the page says it.
        let mut s = s;
        let mut levels = Vec::new();
        for n in 0..10 {
            let at = 90_000.0 + n as f64 * 4000.0;
            s = step(s, Input::Behind(at));
            let (after, l) = fly(s, |_| d, at, 4.0, &[]);
            s = after;
            levels.extend(l);
        }
        println!("{levels:?}");
        assert_eq!(s.level.reach, 0, "{levels:?}");
        // And out again once they keep up, after the longest hold.
        let (s, levels) = fly(s, |_| d, 130_000.0, 200.0, &[]);
        assert_eq!(s.level.reach, 4, "{levels:?}");
    }

    /// Flies `device` as `fly` does, told each second the cost of each
    /// step of the reach that `cost` says for the time, ms.
    fn fly_costed(mut s: State, device: Device, from: f64, seconds: f64, cost: impl Fn(f64) -> [f64; REACH.len()]) -> (State, Vec<(f64, Level)>) {
        let mut levels = vec![(from, s.level)];
        for n in 0..seconds as usize {
            let at = from + n as f64 * 1000.0;
            s = step(s, Input::Cost(at, cost(at)));
            if levels.last().map(|l| l.1) != Some(s.level) {
                levels.push((at, s.level));
            }
            let (after, l) = fly(s, |_| device, at, 1.0, &[]);
            s = after;
            levels.extend(l.into_iter().skip(1));
        }
        (s, levels)
    }

    /// The shares of the budget at each step over sparse country, a
    /// town, and a city: a place's cost goes as the square of the reach.
    fn shares(at_one: f64) -> [f64; REACH.len()] {
        REACH.map(|r| at_one * r * r)
    }

    /// A light device flies from sparse country (a tenth of a city's
    /// cost at full detail) into a city (all of it) and out again: it
    /// reaches as far as the frame allows in the country, comes in to
    /// full detail before the city at once and in one change, takes no
    /// step out over it, and goes out again after.
    #[test]
    fn the_reach_follows_the_cost_from_sparse_to_dense_and_back() {
        let d = device(60.0, 2.0, 2.0, 2.0);
        let track = |at: f64| if (60_000.0..120_000.0).contains(&at) { shares(1.0) } else { shares(0.1) };
        let (s, levels) = fly_costed(start(DECK), d, 0.0, 180.0, track);
        println!("{levels:?}");
        let at = |t: f64| levels.iter().rev().find(|(when, _)| *when <= t).map(|(_, l)| l.reach).unwrap();
        assert_eq!(at(59_000.0), REACH.len() - 1, "the country's reach");
        assert_eq!(at(60_000.0), 0, "the city's");
        let in_city: Vec<_> = levels.iter().filter(|(when, _)| (60_000.0..120_000.0).contains(when)).collect();
        assert_eq!(in_city.len(), 1, "one change over the city: {in_city:?}");
        assert_eq!(s.level.reach, REACH.len() - 1, "out again after");
        assert!(levels.iter().all(|(_, l)| l.rung == 0 && l.scale == 1.0 && l.rate == 60.0), "{levels:?}");
    }

    /// A city costlier than the budget at full detail changes nothing:
    /// the level holds as without the reach.
    #[test]
    fn a_city_over_the_budget_leaves_full_detail_alone() {
        let d = device(60.0, 2.0, 2.0, 2.0);
        let (s, levels) = fly_costed(start(DECK), d, 0.0, 60.0, |_| shares(1.7));
        assert!(levels.iter().all(|(_, l)| l.reach == 0), "{levels:?}");
        assert!(levels.iter().all(|(_, l)| l.rung == 0 && l.scale == 1.0 && l.rate == 60.0), "{levels:?}");
        assert!(s.settled, "{s:?}");
    }

    /// Along the edge of a town, the cost of the next step out going
    /// over and under the budget: the reach does not step in and out
    /// with it. Between `REACH_ROOM` and 1 it holds; and after a step in it
    /// holds for long.
    #[test]
    fn the_reach_does_not_swing_along_the_edge_of_a_town() {
        let d = device(60.0, 2.0, 2.0, 2.0);
        // Step 2 costs 0.9 of the budget, a hold the reach keeps, then
        // swings between 0.7 and 1.1 every 2 s.
        let edge = |at: f64| {
            let two = if at < 40_000.0 { 0.9 } else if (at / 2000.0) as u64 % 2 == 0 { 0.7 } else { 1.1 };
            let mut c = shares(0.3);
            c[2] = two;
            for n in 3..REACH.len() {
                c[n] = 2.0;
            }
            c
        };
        let (s, levels) = fly_costed(start(DECK), d, 0.0, 160.0, edge);
        println!("{levels:?}");
        let before: Vec<_> = levels.iter().filter(|(when, _)| *when < 40_000.0).map(|(_, l)| l.reach).collect();
        assert_eq!(*before.iter().max().unwrap(), 1, "out no further than the step under the room: {before:?}");
        let ins: Vec<f64> = levels.windows(2).filter(|w| w[1].0 >= 40_000.0 && w[1].1.reach < w[0].1.reach).map(|w| w[1].0).collect();
        assert!(ins.len() <= 2, "{} steps in over 120 s of swinging cost: {levels:?}", ins.len());
        let gaps: Vec<f64> = ins.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.windows(2).all(|g| g[1] >= g[0]), "the steps in come further apart: {ins:?}");
        assert!(s.level.reach <= 2);
    }

    /// Steps past what the air lets be seen are told as infinite: the
    /// reach stops short of them however light the frame.
    #[test]
    fn the_reach_stops_where_the_air_hides_the_houses() {
        let d = device(60.0, 2.0, 2.0, 2.0);
        let hazy = |_| {
            let mut c = shares(0.05);
            c[3..].fill(f64::INFINITY);
            c
        };
        let (s, levels) = fly_costed(start(DECK), d, 0.0, 90.0, hazy);
        assert_eq!(s.level.reach, 2, "{levels:?}");
        assert!(levels.iter().all(|(_, l)| l.reach <= 2), "{levels:?}");
    }
}
