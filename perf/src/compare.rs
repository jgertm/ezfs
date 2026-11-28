//! Two devices' benchmarks side by side: how many times longer one took
//! than the other over each scene, and over all of them. What
//! `bazelisk run //perf:ratio -- perf/a.json perf/b.json` prints.

use crate::{Distribution, Measured, Report, Size};

/// What is compared: the GPU's time from timestamp queries, or the
/// throughput, which every browser has (`Measured`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    Gpu,
    Throughput,
    /// The page's own time for a frame: what two builds of the page
    /// differ in.
    Cpu,
}

impl Measure {
    pub fn of(self, measured: &Measured) -> Option<Distribution> {
        match self {
            Measure::Gpu => measured.gpu_ms,
            Measure::Throughput => Some(measured.throughput_ms),
            Measure::Cpu => Some(measured.cpu_ms),
        }
    }
}

/// One scene, drawn at the same size on both devices.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub scene: String,
    /// What each report calls the size.
    pub sizes: (Size, Size),
    pub width: u32,
    pub height: u32,
    /// The medians, ms, on the first device and on the second.
    pub first: Distribution,
    pub second: Distribution,
}

impl Row {
    /// How many times longer the second device took: its median over the
    /// first's.
    pub fn ratio(&self) -> f64 {
        self.second.median / self.first.median
    }
}

/// The scenes both reports drew at the same size, each once, in the
/// first report's order, with the measure on both. A scene drawn at a
/// size the other report has not, or not measured on one of them, is
/// left out: there is nothing to set it against.
pub fn rows(first: &Report, second: &Report, measure: Measure) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for a in &first.runs {
        let size = (a.result.counts.width, a.result.counts.height);
        let same = |b: &&crate::Run| b.scene == a.scene && (b.result.counts.width, b.result.counts.height) == size;
        let Some(b) = second.runs.iter().find(same) else { continue };
        if rows.iter().any(|row| row.scene == a.scene && (row.width, row.height) == size) {
            continue;
        }
        let (Some(x), Some(y)) = (measure.of(&a.result), measure.of(&b.result)) else { continue };
        if x.median > 0.0 && y.median > 0.0 {
            rows.push(Row { scene: a.scene.clone(), sizes: (a.size, b.size), width: size.0, height: size.1, first: x, second: y });
        }
    }
    rows
}

/// The geometric mean of the rows' ratios: what one scene's time is
/// multiplied by, typically, from the first device to the second,
/// whichever scenes are slow. None if there is no row.
pub fn geometric_mean(rows: &[Row]) -> Option<f64> {
    if rows.is_empty() {
        return None;
    }
    Some((rows.iter().map(|row| row.ratio().ln()).sum::<f64>() / rows.len() as f64).exp())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{counts, report, run};

    #[test]
    fn scenes_are_set_against_the_same_scene_at_the_same_size() {
        let at = |scene: &str, size, pixels, ms| run(scene, size, counts(1000, 10, pixels, Some(1.0)), ms);
        let first = report(
            None,
            vec![
                at("a", Size::Picture, 100, Some(2.0)),
                at("b", Size::Picture, 100, Some(1.0)),
                at("a", Size::Screen, 400, Some(8.0)),
                at("c", Size::Picture, 100, Some(1.0)),
                at("d", Size::Picture, 100, None),
            ],
        );
        let second = report(
            None,
            vec![
                at("b", Size::Picture, 100, Some(4.0)),
                at("a", Size::Picture, 100, Some(1.0)),
                // Another window: not the same size as the first's.
                at("a", Size::Screen, 300, Some(3.0)),
                at("d", Size::Picture, 100, Some(1.0)),
            ],
        );
        let rows = rows(&first, &second, Measure::Gpu);
        let found: Vec<(&str, u32, f64)> = rows.iter().map(|r| (r.scene.as_str(), r.width, r.ratio())).collect();
        assert_eq!(found, [("a", 100, 0.5), ("b", 100, 4.0)]);
        // Half as long over one and four times as long over the other:
        // the square root of two times as long, typically.
        assert!((geometric_mean(&rows).unwrap() - 2f64.sqrt()).abs() < 1e-12);
        assert_eq!(geometric_mean(&[]), None);
    }

    #[test]
    fn the_throughput_stands_in_where_there_are_no_timestamps() {
        let untimed = report(None, vec![run("a", Size::Picture, counts(1, 1, 1, None), None)]);
        assert!(rows(&untimed, &untimed, Measure::Gpu).is_empty());
        let rows = rows(&untimed, &untimed, Measure::Throughput);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].ratio(), 1.0);
    }
}
