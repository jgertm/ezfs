//! The loading screen's one bar: how far the start has got to a flight
//! that can begin, from nothing to the first complete picture.
//!
//! A start is three kinds of work, in this order but overlapping:
//!
//! - **Bytes**: the files the start asks for by name, the page's code
//!   among them. Their sizes are known before anything is asked for:
//!   the build writes them into the page (web/stamp.py, `ezfs-start`),
//!   as stored, which is what arrives once the browser has inflated
//!   what Cloudflare compressed. `Content-Length` would be the
//!   compressed size, or none.
//! - **Shaders**: the pipelines the renderer makes before it can draw,
//!   one by one (`render::Renderer::new_observed`).
//! - **The picture**: the tiles, pages and meshes the first frame
//!   waits for, which nothing knows the sizes of before the indexes
//!   say they are wanted: the share of those asked for that have come.
//!
//! Each kind has its share of the bar, `WEIGHTS`, its measured share of
//! a typical start (README, "The loading bar"). The bar is the sum of
//! each share times how much of that kind is done; it never goes back
//! (`Bar`), and reaches the end only with the first complete picture,
//! when the flight can begin.

/// Each kind's share of the bar: they sum to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weights {
    pub bytes: f64,
    pub shaders: f64,
    pub picture: f64,
}

/// Measured on a start at Palo Alto (`//deploy:first_load_test`, on the
/// GPU worker's Chrome, 2026-12-05, the pipelines made aside): to the
/// `assets` mark, from it to `renderer`, and from that to `ready`, where
/// the bar ends, of the whole, 56, 15 and 29 % on a desktop at
/// 10 Mbit/s, 57, 16 and 27 % on a phone at 10 Mbit/s, 68, 5 and 27 % on
/// a phone at 2 Mbit/s. A phone's first visit after the shaders changed
/// spends far longer on them (70 s on an iPhone): the bar then moves by
/// each pipeline made, within their share.
pub const WEIGHTS: Weights = Weights { bytes: 0.60, shaders: 0.12, picture: 0.28 };

/// How much of the picture's share is shown before the picture is
/// complete: what arrives last still has to be made ready to draw.
pub const BEFORE_COMPLETE: f64 = 0.99;

/// Where a start is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Start {
    /// Bytes of the files the start asks for by name that have come, and
    /// of all of them.
    pub bytes: u64,
    pub bytes_wanted: u64,
    /// Pipelines made, and to make.
    pub shaders: u32,
    pub shaders_wanted: u32,
    /// Files of the first picture come, and asked for and not yet come.
    pub files: u32,
    pub files_waiting: u32,
    /// Whether the first picture is complete.
    pub complete: bool,
}

/// A picture that does not complete does not keep the flight hidden for
/// ever: with nothing come and the bar still for `STALL_MS`, or
/// `LONGEST_MS` after the picture's work began, the loading screen goes
/// and the flight is shown as far as it is drawn (`give_up`). Seen on
/// iPhones, where `complete` began and never ended in some sessions.
pub const STALL_MS: f64 = 20_000.0;
pub const LONGEST_MS: f64 = 120_000.0;

/// Whether to show the flight before its picture is complete:
/// `still_ms` since the bar or the files last moved, `picture_ms` since
/// the shaders were made and the picture's work began (none before).
pub fn give_up(still_ms: f64, picture_ms: Option<f64>) -> bool {
    picture_ms.is_some_and(|picture| still_ms >= STALL_MS || picture >= LONGEST_MS)
}

/// What the start is doing, in a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Starting,
    Downloading,
    Compiling,
    Drawing,
    Ready,
}

/// The steps the loading screen counts: download, compile, draw.
pub const STEPS: u32 = 3;

impl Doing {
    /// Which of the `STEPS` it is, from 1: starting is the download's.
    pub fn step(self) -> u32 {
        match self {
            Doing::Starting | Doing::Downloading => 1,
            Doing::Compiling => 2,
            Doing::Drawing | Doing::Ready => 3,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Doing::Starting => "Starting",
            Doing::Downloading => "Downloading",
            Doing::Compiling => "Compiling",
            Doing::Drawing => "Drawing",
            Doing::Ready => "Ready",
        }
    }
}

fn share(done: f64, of: f64) -> f64 {
    if of > 0.0 { (done / of).clamp(0.0, 1.0) } else { 0.0 }
}

impl Start {
    /// The bar, from 0 to 1, with `weights`: 1 only once the picture
    /// is complete.
    pub fn fraction_with(&self, weights: Weights) -> f64 {
        if self.complete {
            return 1.0;
        }
        let bytes = share(self.bytes as f64, self.bytes_wanted as f64);
        let shaders = share(self.shaders as f64, self.shaders_wanted as f64);
        let picture = share(self.files as f64, (self.files + self.files_waiting) as f64) * BEFORE_COMPLETE;
        weights.bytes * bytes + weights.shaders * shaders + weights.picture * picture
    }

    pub fn fraction(&self) -> f64 {
        self.fraction_with(WEIGHTS)
    }

    /// What it is doing: the first kind of work not done.
    pub fn doing(&self) -> Doing {
        if self.complete {
            Doing::Ready
        } else if self.bytes_wanted == 0 && self.bytes == 0 {
            Doing::Starting
        } else if self.bytes < self.bytes_wanted {
            Doing::Downloading
        } else if self.shaders_wanted == 0 || self.shaders < self.shaders_wanted {
            Doing::Compiling
        } else {
            Doing::Drawing
        }
    }
}

/// The bar as shown: never less than it was.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bar {
    pub shown: f64,
}

impl Bar {
    /// Shows `start`: what the bar is now.
    pub fn show(&mut self, start: &Start) -> f64 {
        self.shown = self.shown.max(start.fraction());
        self.shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shares_make_the_whole() {
        let w = WEIGHTS;
        assert!((w.bytes + w.shaders + w.picture - 1.0).abs() < 1e-12);
        assert!([w.bytes, w.shaders, w.picture].iter().all(|&s| s > 0.0));
    }

    /// The page's script fills the bar while the code downloads, with
    /// the bytes' share it is given in the page (`data-bytes`).
    #[test]
    fn the_page_gives_its_script_the_bytes_share() {
        let page = std::fs::read_to_string(std::env::var("PAGE").expect("set by the build")).expect("the page");
        let at = page.find(r#"<div id="loading" data-bytes=""#).expect("the loading screen says the bytes' share");
        let rest = &page[at + r#"<div id="loading" data-bytes=""#.len()..];
        let share: f64 = rest[..rest.find('"').expect("quoted")].parse().expect("a number");
        assert_eq!(share, WEIGHTS.bytes);
    }

    #[test]
    fn bytes_are_their_share_in_proportion() {
        let mut s = Start { bytes_wanted: 20_000_000, ..Start::default() };
        for (bytes, want) in [(0, 0.0), (5_000_000, 0.25), (10_000_000, 0.5), (20_000_000, 1.0)] {
            s.bytes = bytes;
            assert!((s.fraction() - want * WEIGHTS.bytes).abs() < 1e-12, "{bytes} bytes: {}", s.fraction());
        }
        // More than was wanted (a file whose size was not known) is all.
        s.bytes = 30_000_000;
        assert_eq!(s.fraction(), WEIGHTS.bytes);
    }

    #[test]
    fn the_end_is_the_complete_picture_and_nothing_before() {
        let everything = Start { bytes: 9, bytes_wanted: 9, shaders: 66, shaders_wanted: 66, files: 400, files_waiting: 0, complete: false };
        assert!(everything.fraction() < 1.0);
        assert!(everything.fraction() >= 0.99, "{}", everything.fraction());
        assert_eq!(Start { complete: true, ..everything }.fraction(), 1.0);
        assert_eq!(everything.doing(), Doing::Drawing);
        assert_eq!(Start { complete: true, ..everything }.doing(), Doing::Ready);
    }

    #[test]
    fn it_says_what_it_does() {
        let mut s = Start::default();
        assert_eq!(s.doing(), Doing::Starting);
        s.bytes_wanted = 10;
        assert_eq!(s.doing(), Doing::Downloading);
        s.bytes = 10;
        assert_eq!(s.doing(), Doing::Compiling);
        s.shaders_wanted = 66;
        s.shaders = 12;
        assert_eq!(s.doing(), Doing::Compiling);
        s.shaders = 66;
        assert_eq!(s.doing(), Doing::Drawing);
    }

    #[test]
    fn a_picture_that_never_completes_is_shown_in_the_end() {
        // Downloading or compiling, however slowly, is waited for.
        assert!(!give_up(60_000.0, None));
        // The picture: while files come, until the longest.
        assert!(!give_up(1_000.0, Some(60_000.0)));
        assert!(give_up(1_000.0, Some(LONGEST_MS)));
        // Nothing moving for the stall.
        assert!(!give_up(STALL_MS - 1.0, Some(30_000.0)));
        assert!(give_up(STALL_MS, Some(30_000.0)));
    }

    #[test]
    fn the_bar_never_goes_back() {
        // More of the picture asked for than was known: its share falls,
        // and the bar holds.
        let mut bar = Bar::default();
        let mut s = Start { bytes: 10, bytes_wanted: 10, shaders: 66, shaders_wanted: 66, files: 10, files_waiting: 10, ..Start::default() };
        let before = bar.show(&s);
        s.files_waiting = 100;
        assert!(s.fraction() < before);
        assert_eq!(bar.show(&s), before);
        s.files = 110;
        s.files_waiting = 0;
        assert!(bar.show(&s) > before);
    }
}
