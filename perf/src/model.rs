//! Predicts a device's GPU time from counts.
//!
//! The model is the simplest that the counts support:
//!
//! ```text
//! gpu_ms = per_triangle * triangles
//!        + per_fragment_operation * fragment_operations
//!        + per_draw_call * draw_calls
//!        + fixed
//! ```
//!
//! Triangles stand for the work of the vertex stage and of setting
//! triangles up, fragment operations (`Counts::fragment_operations`) for
//! the work of shading, draw calls for what each one costs the GPU in
//! state changes, and the rest is fixed. It is fitted to one device's
//! `Report` by least squares, with no coefficient allowed below zero:
//! more work never predicts less time, however the measurements
//! scattered.
//!
//! What it is fitted to is the time between the timestamps at the start
//! and the end of each pass, summed over a frame's passes. That leaves
//! out the browser's compositor and the page's own code, so a prediction
//! under a frame's 16.7 ms is necessary for 60 frames a second, not
//! sufficient.

use serde::{Deserialize, Serialize};

use crate::{Counts, Report, Size};

/// How many terms the model has.
const TERMS: usize = 4;

/// The terms' values for one frame, in the order of the model's
/// coefficients. None where the shading was not measured.
fn terms(counts: &Counts) -> Option<[f64; TERMS]> {
    Some([
        counts.triangles() as f64,
        counts.fragment_operations()?,
        counts.draw_calls() as f64,
        1.0,
    ])
}

/// A device's GPU time as a function of counts.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    /// ms per triangle.
    pub per_triangle: f64,
    /// ms per shader operation run.
    pub per_fragment_operation: f64,
    /// ms per draw call.
    pub per_draw_call: f64,
    /// ms per frame whatever is drawn.
    pub fixed: f64,
    /// How many measurements it was fitted to.
    pub samples: u32,
    /// The root mean square of what it misses them by, ms.
    pub rms_error: f64,
}

impl Model {
    fn coefficients(&self) -> [f64; TERMS] {
        [self.per_triangle, self.per_fragment_operation, self.per_draw_call, self.fixed]
    }

    /// The GPU time of a frame with these counts, ms. None where the
    /// shading was not measured.
    pub fn predict(&self, counts: &Counts) -> Option<f64> {
        let terms = terms(counts)?;
        Some(terms.iter().zip(self.coefficients()).map(|(x, c)| x * c).sum())
    }
}

/// Solves the square system `a x = b` by Gaussian elimination with
/// partial pivoting. None if the system is singular, to within rounding.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for column in 0..n {
        let pivot = (column..n).max_by(|&i, &j| a[i][column].abs().total_cmp(&a[j][column].abs()))?;
        // The columns are scaled to a largest value of 1 before they get
        // here, so this is small against everything that matters.
        if a[pivot][column].abs() < 1e-9 {
            return None;
        }
        a.swap(column, pivot);
        b.swap(column, pivot);
        for row in column + 1..n {
            let factor = a[row][column] / a[column][column];
            for k in column..n {
                a[row][k] -= factor * a[column][k];
            }
            b[row] -= factor * b[column];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let known: f64 = (row + 1..n).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - known) / a[row][row];
    }
    Some(x)
}

/// The sum of squared differences between what `coefficients` predict
/// for each sample and what was measured.
fn squared_error(samples: &[([f64; TERMS], f64)], coefficients: &[f64; TERMS]) -> f64 {
    samples
        .iter()
        .map(|(x, y)| {
            let predicted: f64 = x.iter().zip(coefficients).map(|(x, c)| x * c).sum();
            (predicted - y).powi(2)
        })
        .sum()
}

/// The coefficients, none below zero, that come closest to the samples
/// in the least-squares sense. Each sample is a frame's terms and its
/// measured time.
///
/// With a constraint on every coefficient, the best fit is the
/// unconstrained fit of some subset of the terms with the others at
/// zero (Lawson and Hanson, "Solving Least Squares Problems", 1974,
/// chapter 23). There are only sixteen subsets, so all are tried.
fn fit_samples(samples: &[([f64; TERMS], f64)]) -> [f64; TERMS] {
    // Terms differ by many orders of magnitude; scale each to at most 1.
    let scale: [f64; TERMS] = std::array::from_fn(|k| {
        let largest = samples.iter().map(|(x, _)| x[k].abs()).fold(0.0, f64::max);
        if largest > 0.0 { largest } else { 1.0 }
    });
    let mut best = [0.0; TERMS];
    let mut best_error = squared_error(samples, &best);
    // Fewer terms first, and more only for a strictly better fit.
    let mut subsets: Vec<u32> = (1..1 << TERMS).collect();
    subsets.sort_by_key(|subset| subset.count_ones());
    for subset in subsets {
        let used: Vec<usize> = (0..TERMS).filter(|k| subset & (1 << k) != 0).collect();
        // The normal equations of the fit over the terms in use.
        let dot = |f: &dyn Fn(&([f64; TERMS], f64)) -> f64| samples.iter().map(f).sum::<f64>();
        let a = used
            .iter()
            .map(|&i| used.iter().map(|&j| dot(&|(x, _)| x[i] / scale[i] * x[j] / scale[j])).collect())
            .collect();
        let b = used.iter().map(|&i| dot(&|(x, y)| x[i] / scale[i] * y)).collect();
        let Some(solution) = solve(a, b) else {
            continue;
        };
        if solution.iter().any(|c| *c < 0.0 || !c.is_finite()) {
            continue;
        }
        let mut coefficients = [0.0; TERMS];
        for (&k, c) in used.iter().zip(solution) {
            coefficients[k] = c / scale[k];
        }
        let error = squared_error(samples, &coefficients);
        if error < best_error * (1.0 - 1e-9) {
            (best, best_error) = (coefficients, error);
        }
    }
    best
}

/// Fits the model to a device's report: every run that has both a GPU
/// time and the counts the model needs, at either size. None if there
/// is no such run, as from a browser without timestamp queries.
pub fn fit(report: &Report) -> Option<Model> {
    let samples: Vec<([f64; TERMS], f64)> = report
        .runs
        .iter()
        .filter_map(|run| Some((terms(&run.result.counts)?, run.result.gpu_total_ms?.median)))
        .collect();
    if samples.is_empty() {
        return None;
    }
    let [per_triangle, per_fragment_operation, per_draw_call, fixed] = fit_samples(&samples);
    let model = Model {
        per_triangle,
        per_fragment_operation,
        per_draw_call,
        fixed,
        samples: samples.len() as u32,
        rms_error: 0.0,
    };
    Some(Model {
        rms_error: (squared_error(&samples, &model.coefficients()) / samples.len() as f64).sqrt(),
        ..model
    })
}

/// How much longer the device's GPU took at the size of its own window
/// than at the size of the gallery's pictures: the median, over the
/// scenes measured at both, of the ratio. None if no scene was.
///
/// A prediction for a gallery picture times this is a prediction for
/// the same scene filling the device's window, without a model of how
/// the counts grow with the size of the picture.
pub fn screen_factor(report: &Report) -> Option<f64> {
    let time = |scene: &str, size: Size| {
        let run = report.runs.iter().find(|run| run.scene == scene && run.size == size)?;
        Some(run.result.gpu_total_ms?.median)
    };
    let mut ratios: Vec<f64> = report
        .runs
        .iter()
        .filter(|run| run.size == Size::Picture)
        .filter_map(|run| Some(time(&run.scene, Size::Screen)? / time(&run.scene, Size::Picture)?))
        .filter(|ratio| ratio.is_finite())
        .collect();
    ratios.sort_by(f64::total_cmp);
    Some(crate::distribution(&ratios)?.median)
}

/// The size of the device's window in the report, device pixels.
pub fn screen_size(report: &Report) -> Option<(u32, u32)> {
    let run = report.runs.iter().find(|run| run.size == Size::Screen)?;
    Some((run.result.counts.width, run.result.counts.height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{counts, report, run};

    /// A made-up GPU: 2 ns a triangle, 0.01 ns a shader operation, 5 µs
    /// a draw call and 0.3 ms a frame.
    const TRUTH: Model = Model {
        per_triangle: 2e-6,
        per_fragment_operation: 1e-8,
        per_draw_call: 5e-3,
        fixed: 0.3,
        samples: 0,
        rms_error: 0.0,
    };

    /// Scenes that differ in every count, at two sizes.
    fn scenes() -> Vec<Counts> {
        let mut all = Vec::new();
        for (i, pixels) in [(0, 921_600), (1, 4_096_000)] {
            for k in 0..8u64 {
                let triangles = 400_000 + 250_000 * ((k * 5 + i) % 8);
                let draw_calls = 80 + 30 * ((k * 3 + 2 * i) % 8) as u32;
                let coverage = 1.0 + 0.2 * ((k * 7 + 3 * i) % 5) as f64;
                all.push(counts(triangles, draw_calls, pixels, Some(coverage)));
            }
        }
        all
    }

    /// A report of `scenes` as `truth` would time them, each off by
    /// `noise(i)` ms.
    fn measured(truth: &Model, noise: impl Fn(usize) -> f64) -> Report {
        let runs = scenes()
            .into_iter()
            .enumerate()
            .map(|(i, counts)| {
                let ms = truth.predict(&counts).unwrap() + noise(i);
                let size = if counts.width == 921_600 { Size::Picture } else { Size::Screen };
                run(&format!("scene-{}", i % 8), size, counts, Some(ms))
            })
            .collect();
        report(None, runs)
    }

    fn close(a: f64, b: f64, tolerance: f64) -> bool {
        (a - b).abs() <= tolerance * b.abs().max(1e-12)
    }

    #[test]
    fn recovers_the_device_it_was_fitted_to() {
        let model = fit(&measured(&TRUTH, |_| 0.0)).unwrap();
        assert_eq!(model.samples, 16);
        assert!(model.rms_error < 1e-9, "{model:?}");
        assert!(close(model.per_triangle, TRUTH.per_triangle, 1e-6), "{model:?}");
        assert!(close(model.per_fragment_operation, TRUTH.per_fragment_operation, 1e-6), "{model:?}");
        assert!(close(model.per_draw_call, TRUTH.per_draw_call, 1e-6), "{model:?}");
        assert!(close(model.fixed, TRUTH.fixed, 1e-6), "{model:?}");
    }

    #[test]
    fn predicts_a_scene_it_has_not_seen_despite_noise() {
        // Timestamps rounded to 0.1 ms, as Chrome gives them.
        let rounded = measured(&TRUTH, |_| 0.0);
        let rounded = Report {
            runs: rounded
                .runs
                .into_iter()
                .map(|mut run| {
                    let ms = run.result.gpu_total_ms.as_mut().unwrap();
                    ms.median = (ms.median * 10.0).round() / 10.0;
                    run
                })
                .collect(),
            ..rounded
        };
        let model = fit(&rounded).unwrap();
        let unseen = counts(3_000_000, 500, 921_600, Some(2.5));
        let (predicted, truth) = (model.predict(&unseen).unwrap(), TRUTH.predict(&unseen).unwrap());
        assert!(close(predicted, truth, 0.05), "{predicted} for {truth}: {model:?}");
        assert!(model.rms_error < 0.05, "{model:?}");
    }

    #[test]
    fn no_coefficient_is_negative() {
        // A device where draw calls cost nothing, measured with noise
        // that an unconstrained fit would explain with a negative cost.
        let truth = Model {
            per_draw_call: 0.0,
            ..TRUTH
        };
        let report = measured(&truth, |i| if scenes()[i].draw_calls() > 180 { -0.4 } else { 0.4 });
        let model = fit(&report).unwrap();
        assert!(model.coefficients().iter().all(|c| *c >= 0.0), "{model:?}");
        assert_eq!(model.per_draw_call, 0.0);
        // More of anything never predicts less time.
        let (small, large) = (counts(1_000_000, 100, 921_600, Some(1.0)), counts(2_000_000, 300, 921_600, Some(2.0)));
        assert!(model.predict(&large).unwrap() >= model.predict(&small).unwrap());
    }

    #[test]
    fn makes_do_with_what_the_measurements_tell_apart() {
        // One scene, timed once: only a constant can be told from it.
        let one = report(None, vec![run("a", Size::Picture, counts(1_000_000, 100, 921_600, Some(1.0)), Some(4.0))]);
        let model = fit(&one).unwrap();
        assert!(close(model.predict(&one.runs[0].result.counts).unwrap(), 4.0, 1e-9), "{model:?}");
        assert_eq!(model.coefficients().iter().filter(|c| **c > 0.0).count(), 1);

        // The same draw calls everywhere: they cannot be told from the
        // fixed cost, and the fit still succeeds.
        let same_draws: Vec<_> = (1..6u64)
            .map(|k| {
                let counts = counts(k * 500_000, 100, 921_600, Some(1.0 + k as f64 * 0.1));
                let ms = TRUTH.predict(&counts).unwrap();
                run(&format!("scene-{k}"), Size::Picture, counts, Some(ms))
            })
            .collect();
        let model = fit(&report(None, same_draws.clone())).unwrap();
        assert!(model.rms_error < 1e-6, "{model:?}");
        for run in &same_draws {
            let predicted = model.predict(&run.result.counts).unwrap();
            assert!(close(predicted, run.result.gpu_total_ms.unwrap().median, 1e-6));
        }
    }

    #[test]
    fn there_is_no_model_without_gpu_times_or_shading() {
        let untimed = report(None, vec![run("a", Size::Picture, counts(1000, 10, 100, Some(1.0)), None)]);
        assert_eq!(fit(&untimed), None);
        let unshaded = report(None, vec![run("a", Size::Picture, counts(1000, 10, 100, None), Some(1.0))]);
        assert_eq!(fit(&unshaded), None);
        assert_eq!(fit(&report(None, vec![])), None);
        assert_eq!(TRUTH.predict(&counts(1000, 10, 100, None)), None);
    }

    #[test]
    fn the_screen_factor_is_the_median_ratio() {
        let at = |scene: &str, size, ms| run(scene, size, counts(1000, 10, 100, Some(1.0)), ms);
        let both = report(
            None,
            vec![
                at("a", Size::Picture, Some(1.0)),
                at("a", Size::Screen, Some(3.0)),
                at("b", Size::Picture, Some(2.0)),
                at("b", Size::Screen, Some(4.0)),
                at("c", Size::Picture, Some(2.0)),
                at("c", Size::Screen, Some(20.0)),
                // Measured at one size only, or not timed: no ratio.
                at("d", Size::Picture, Some(2.0)),
                at("e", Size::Picture, None),
                at("e", Size::Screen, Some(1.0)),
            ],
        );
        assert_eq!(screen_factor(&both), Some(3.0));
        assert_eq!(screen_size(&both), Some((100, 1)));
        let one_size = report(None, vec![at("a", Size::Picture, Some(1.0))]);
        assert_eq!(screen_factor(&one_size), None);
        assert_eq!(screen_size(&one_size), None);
    }
}
