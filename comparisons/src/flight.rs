//! A flight in a report: its video and how long each of its frames took,
//! of main and of the change, for flight.js to show together.

use std::fmt::Write;

use base64::Engine;
use serde_json::{Value, json};

use crate::{Amount, Outcome, percent, section, selector};

/// The part by which the times of two flights may differ and be the same.
/// The Deck gives other times for the same flight (README.md, "A flight").
const MEAN: f64 = 0.02;
const SLOW: f64 = 0.05;

/// The ways to look at two videos, by the values that report.css knows.
const MODES: [(&str, &str); 3] = [("side", "Side by side"), ("slider", "Slider"), ("blink", "Blink")];

/// How a name of a flight's times ends, after the name of its video
/// without `.mp4`.
pub const TIMES: &str = ".frames.json";

/// The files of one flight.
#[derive(Clone, Copy)]
pub struct Files<'a> {
    pub video: &'a [u8],
    pub times: &'a [u8],
}

struct Flight<'a> {
    file: &'a [u8],
    reel: video::Reel<'a>,
    times: Value,
    /// From each frame to the next, ms, in the order of the flight.
    intervals: Vec<f64>,
    numbers: Numbers,
}

/// What the table says of a flight, ms.
#[derive(Clone, Copy)]
struct Numbers {
    mean: f64,
    median: f64,
    p95: f64,
    p99: f64,
    slowest: f64,
    gpu: f64,
    cpu: f64,
}

/// The value that the part `at` of `values` is not above.
pub fn quantile(values: &[f64], at: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted.get(((at * sorted.len() as f64).ceil() as usize).saturating_sub(1)).copied().unwrap_or(f64::NAN)
}

impl<'a> Flight<'a> {
    fn read(files: Files<'a>) -> Result<Flight<'a>, String> {
        let reel = video::read(files.video).ok_or("not a video of the simulator")?;
        let times: Value = serde_json::from_slice(files.times).map_err(|e| format!("the times: {e}"))?;
        let list = |key: &str| -> Result<Vec<f64>, String> {
            let list: Vec<f64> = times[key].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
            if list.len() != reel.frames.len() { Err(format!("{} of {key} for {} frames", list.len(), reel.frames.len())) } else { Ok(list) }
        };
        let intervals = list("interval_ms")?;
        let numbers = Numbers {
            mean: intervals.iter().sum::<f64>() / intervals.len() as f64,
            median: quantile(&intervals, 0.5),
            p95: quantile(&intervals, 0.95),
            p99: quantile(&intervals, 0.99),
            slowest: quantile(&intervals, 1.0),
            gpu: quantile(&list("gpu_ms")?, 0.5),
            cpu: quantile(&list("cpu_ms")?, 0.5),
        };
        Ok(Flight { file: files.video, reel, intervals, numbers, times })
    }

    /// What flight.js needs beside the file.
    fn about(&self) -> Value {
        let at = |part: &[u8]| part.as_ptr() as usize - self.file.as_ptr() as usize;
        let profile: String = self.reel.settings[1..4].iter().fold("avc1.".into(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        });
        json!({
            "codec": profile,
            "size": [self.reel.size.0, self.reel.size.1],
            "rate": self.reel.rate,
            "group": video::Reel::GROUP,
            "settings": [at(self.reel.settings), self.reel.settings.len()],
            "start": at(self.reel.frames[0]),
            "sizes": self.reel.frames.iter().map(|f| f.len()).collect::<Vec<_>>(),
            "intervals": self.intervals,
        })
    }

    fn fps(&self) -> f64 {
        1000.0 / self.numbers.mean
    }
}

/// How many frames of two videos differ, and by how much on average.
fn pixels(a: &video::Reel, b: &video::Reel) -> Result<Amount, String> {
    let (frames, longest) = (a.frames.len().min(b.frames.len()), a.frames.len().max(b.frames.len()));
    let other = |n: usize| a.fingerprints[n] != b.fingerprints[n];
    let groups: Vec<_> = a.groups().into_iter().map(|g| g.start..g.end.min(frames)).filter(|g| g.clone().any(other)).collect();
    if a.size != b.size {
        return Ok(Amount::FULL);
    }
    let far = laps::parallel::map(&groups, |_, group| -> Result<f64, String> {
        let [a, b] = [a.pixels(group.clone())?, b.pixels(group.clone())?];
        let of = |(a, b): (&Vec<u8>, &Vec<u8>)| crate::mean_difference(a.as_chunks().0, b.as_chunks().0);
        Ok(group.clone().zip(a.iter().zip(&b)).filter(|(n, _)| other(*n)).map(|(_, pair)| of(pair)).sum())
    });
    let missing = (longest - frames) as f64;
    let far = far.into_iter().sum::<Result<f64, String>>()? + missing;
    let changed = (0..frames).filter(|n| other(*n)).count() as f64 + missing;
    Ok(Amount { part: changed / longest as f64, difference: far / longest as f64 })
}

fn signed(part: f64) -> String {
    format!("{:+.1} %", part * 100.0)
}

/// A row for each number, a column for each flight, and how far they are
/// apart.
fn table(flights: &[(&str, &Flight)]) -> String {
    let row = |name: &str, unit: &str, of: &dyn Fn(&Flight) -> f64| {
        let values: Vec<f64> = flights.iter().map(|(_, f)| of(f)).collect();
        let cells: String = values.iter().map(|v| format!("<td>{v:.1} {unit}</td>")).collect();
        let change = if let [a, b] = values[..] { format!("<td>{}</td>", signed(b / a - 1.0)) } else { String::new() };
        format!("<tr><th>{name}</th>{cells}{change}</tr>")
    };
    let rows = [
        row("Frame rate", "fps", &|f| f.fps()),
        row("Frame time, median", "ms", &|f| f.numbers.median),
        row("Frame time, 95 % are below", "ms", &|f| f.numbers.p95),
        row("Frame time, 99 % are below", "ms", &|f| f.numbers.p99),
        row("Slowest frame", "ms", &|f| f.numbers.slowest),
        row("GPU, median", "ms", &|f| f.numbers.gpu),
        row("Simulator's thread, median", "ms", &|f| f.numbers.cpu),
    ]
    .concat();
    let names: String = flights.iter().map(|(name, _)| format!("<th>{name}</th>")).collect();
    format!(r#"<table class="numbers"><tr><td></td>{names}{}</tr>{rows}</table>"#, if flights.len() > 1 { "<th>Difference</th>" } else { "" })
}

/// The time of each frame as a line for each flight. The thumb of the
/// slider over it is where the videos are.
fn chart(flights: &[(&str, &Flight)]) -> String {
    const HIGH: f64 = 180.0;
    let frames = flights.iter().map(|(_, f)| f.intervals.len()).max().unwrap_or(1);
    let top = flights.iter().map(|(_, f)| f.numbers.slowest).fold(20.0, f64::max) * 1.1;
    let y = |ms: f64| HIGH * (1.0 - ms / top);
    let limits: String = [60.0, 30.0, 15.0]
        .iter()
        .filter(|fps| 1000.0 / **fps < top)
        .map(|fps| format!(r#"<line class="limit" x1="0" x2="1000" y1="{0:.1}" y2="{0:.1}"/><text x="4" y="{1:.1}">{2:.1} ms, {fps} fps</text>"#, y(1000.0 / fps), y(1000.0 / fps) - 4.0, 1000.0 / fps))
        .collect();
    let line = |n: usize, f: &Flight| {
        let points: String = f.intervals.iter().enumerate().map(|(n, ms)| format!("{:.1},{:.1} ", n as f64 * 1000.0 / (frames - 1).max(1) as f64, y(*ms))).collect();
        // A flight alone is the change.
        format!(r#"<polyline class="line{}" points="{}"/>"#, if flights.len() > 1 { n } else { 1 }, points.trim_end())
    };
    let lines: String = flights.iter().enumerate().map(|(n, (_, f))| line(n, f)).collect();
    let keys: String = flights
        .iter()
        .enumerate()
        .map(|(n, (name, _))| format!(r#"<span><i class="line{}"></i>{} <output></output></span>"#, if flights.len() > 1 { n } else { 1 }, if name.is_empty() { "Frame time" } else { name }))
        .collect();
    format!(
        r#"<p class="keys">{keys}<span class="at"></span></p><div class="chart"><svg viewBox="0 0 1000 {HIGH}" role="img" aria-label="The time of each frame"><line class="axis" x1="0" x2="1000" y1="{HIGH}" y2="{HIGH}"/>{limits}{lines}</svg><input class="seek" type="range" min="0" max="{}" value="0" aria-label="The frame that the videos show"></div>"#,
        frames - 1
    )
}

fn show(flights: &[(&str, &Flight)]) -> String {
    let pair = flights.len() > 1;
    let figures: String = flights
        .iter()
        .zip(["before", "after"])
        .map(|((name, f), class)| format!(r#"<figure class="{class}"><figcaption>{name}</figcaption><canvas width="{}" height="{}"></canvas></figure>"#, f.reel.size.0, f.reel.size.1))
        .collect();
    let line = r#"<input class="line" type="range" min="0" max="100" step="0.1" value="50" aria-label="main on the left, this change on the right" oninput="this.parentNode.style.setProperty('--x', this.value + '%')">"#;
    let data: String =
        flights.iter().map(|(_, f)| format!(r#"<data value="{}" data-about="{}"></data>"#, base64::engine::general_purpose::STANDARD.encode(f.file), crate::escape(&f.about().to_string()))).collect();
    let speeds: String = [("1", "1×"), ("0.25", "¼×"), ("0.1", "⅒×")].iter().map(|(value, name)| format!(r#"<option value="{value}">{name}</option>"#)).collect();
    let gpu = flights.last().map(|(_, f)| f.times["gpu"].as_str().unwrap_or("")).unwrap_or("");
    format!(
        r#"<form class="{}flight" autocomplete="off">{}<div class="pair">{figures}{}</div><div class="controls"><button type="button" name="play">Play</button><button type="button" name="back" aria-label="A frame back">‹</button><button type="button" name="on" aria-label="A frame on">›</button><label>Speed <select name="speed">{speeds}</select></label><label><input type="checkbox" name="timed" checked>At the frame rate of the Deck</label></div>{}{}<p><small>{}</small></p>{data}</form>"#,
        if pair { "diff " } else { "" },
        if pair { selector(&MODES) } else { String::new() },
        if pair { line } else { "" },
        chart(flights),
        table(flights),
        crate::escape(gpu),
    )
}

/// A flight that only one side has.
pub fn whole(files: Files) -> Result<String, String> {
    Ok(show(&[("", &Flight::read(files)?)]))
}

pub fn changed(name: &str, before: Files, after: Files) -> Result<Outcome, String> {
    let [a, b] = [Flight::read(before)?, Flight::read(after)?];
    let amount = pixels(&a.reel, &b.reel)?;
    let faster = b.fps() / a.fps() - 1.0;
    let far = |of: fn(&Numbers) -> f64, limit: f64| (of(&b.numbers) / of(&a.numbers) - 1.0).abs() > limit;
    if amount.part == 0.0 && !far(|n| n.mean, MEAN) && !far(|n| n.p99, SLOW) {
        return Ok(Outcome::Same);
    }
    let seen = if amount.part == 0.0 { "the same pictures".into() } else { format!("difference {}, {} of the frames", percent(amount.difference), percent(amount.part)) };
    let what = format!("{:.1} fps on main, now {:.1} ({}); {seen}", a.fps(), b.fps(), signed(faster));
    let rate = json!({"before": a.fps(), "after": b.fps(), "slow_before": a.numbers.p99, "slow_after": b.numbers.p99});
    Ok(Outcome::Changed { amount, html: section(name, &what, &show(&[("main", &a), ("This change", &b)])), flight: Some(rate) })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Cursor;

    /// A flight of 40 frames of `ms` each, the frames from `from` on with
    /// another colour.
    pub fn flight(ms: f64, from: usize) -> (Vec<u8>, Vec<u8>) {
        let mut video = video::Video::new(Cursor::new(Vec::new()), (64, 48), 60).unwrap();
        for n in 0..40 {
            video.frame(64, [if n < from { 60 } else { 160 }, 90, 90, 255].repeat(64 * 48)).unwrap();
        }
        let times: Vec<f64> = (0..40).map(|n| if n == 30 { ms * 2.0 } else { ms }).collect();
        (video.finish().unwrap().into_inner(), json!({"gpu": "a GPU", "interval_ms": times, "gpu_ms": times, "cpu_ms": times}).to_string().into_bytes())
    }

    fn compared(a: &(Vec<u8>, Vec<u8>), b: &(Vec<u8>, Vec<u8>)) -> Outcome {
        changed("a.mp4", Files { video: &a.0, times: &a.1 }, Files { video: &b.0, times: &b.1 }).unwrap()
    }

    #[test]
    fn a_flight_is_the_same_within_the_noise_of_its_times() {
        let main = flight(20.0, 40);
        assert_eq!(compared(&main, &flight(20.2, 40)), Outcome::Same);
        let Outcome::Changed { amount, html, flight: Some(rate) } = compared(&main, &flight(25.0, 40)) else { panic!("slower is a change") };
        assert_eq!(amount, Amount { part: 0.0, difference: 0.0 });
        assert!(html.contains("48.8 fps on main, now 39.0 (-20.0 %); the same pictures"), "{}", &html[..300]);
        assert!(html.contains("<th>Frame time, median</th><td>20.0 ms</td><td>25.0 ms</td><td>+25.0 %</td>"));
        assert_eq!(rate["slow_after"], 50.0);
    }

    #[test]
    fn other_pictures_are_a_change_at_any_speed() {
        let Outcome::Changed { amount, .. } = compared(&flight(20.0, 40), &flight(20.0, 10)) else { panic!("30 frames changed") };
        assert_eq!(amount.part, 0.75);
        // 100 levels of one of three channels, in three quarters of the frames.
        assert!((amount.difference - 0.75 * 100.0 / 255.0 / 3.0).abs() < 0.02, "{amount:?}");
    }

    #[test]
    fn quantiles_are_values_of_the_list() {
        let values: Vec<f64> = (1..=100).rev().map(f64::from).collect();
        assert_eq!([0.5, 0.95, 0.99, 1.0].map(|at| quantile(&values, at)), [50.0, 95.0, 99.0, 100.0]);
    }
}
