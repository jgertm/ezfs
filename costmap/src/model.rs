//! The Steam Deck's cost model: what a frame takes there, from its
//! counts, fitted to the timed Deck flights (deck/flights), and the
//! fidelity the controller (`render::scale`) settles at with it.
//!
//! A frame's GPU time is a fixed part, a part that goes with the
//! picture's pixels, and parts that go with its triangles, its draws and
//! its shadows' triangles; its CPU time a fixed part and parts that go
//! with its draws and triangles. Each pass's GPU time is fitted the same
//! way from the pass's own counts. The coefficients are fitted by least
//! squares with none negative: a count that costs nothing has none.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::sample::{self, Level, View};

/// The ladder's and the reach's steps, as `render::scale` has them.
fn detail(rung: usize) -> f64 {
    render::scale::LADDER[rung.min(render::scale::LADDER.len() - 1)].detail
}

fn reach(step: usize) -> f64 {
    render::scale::REACH[step.min(render::scale::REACH.len() - 1)]
}

/// A linear model: names of its terms and their coefficients.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Linear {
    pub terms: Vec<String>,
    pub coef: Vec<f64>,
    /// Frames fitted, and the root mean square error of the fit, ms.
    pub n: usize,
    pub rms: f64,
}

impl Linear {
    pub fn predict(&self, features: &BTreeMap<String, f64>) -> f64 {
        self.terms.iter().zip(&self.coef).map(|(t, c)| c * features.get(t).copied().unwrap_or(0.0)).sum()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Model {
    pub size: (u32, u32),
    pub display_hz: f64,
    /// Whether the Deck's flights reached out (`render::scale::Bounds::reach`).
    pub reach: bool,
    pub gpu: Linear,
    pub cpu: Linear,
    pub passes: BTreeMap<String, Linear>,
    /// How well the model predicts the flights it was fitted to, route by route.
    pub routes: BTreeMap<String, Value>,
}

/// The features of a frame's measures at `scale`: see the module.
pub fn features(m: &BTreeMap<String, f64>, scale: f64, size: (u32, u32)) -> BTreeMap<String, f64> {
    let get = |k: &str| m.get(k).copied().unwrap_or(0.0);
    let shadow: f64 = m.iter().filter(|(k, _)| k.starts_with("pass/shadow") && k.ends_with("/triangles")).map(|(_, v)| v).sum();
    BTreeMap::from([
        ("one".into(), 1.0),
        ("mpx".into(), scale * scale * f64::from(size.0) * f64::from(size.1) / 1e6),
        ("mtri".into(), get("triangles") / 1e6),
        ("kdraw".into(), get("draws") / 1e3),
        ("mshadow".into(), shadow / 1e6),
    ])
}

/// The features of one pass's own counts.
pub fn pass_features(m: &BTreeMap<String, f64>, pass: &str) -> BTreeMap<String, f64> {
    let get = |k: &str| m.get(&format!("pass/{pass}/{k}")).copied().unwrap_or(0.0);
    BTreeMap::from([("one".into(), 1.0), ("mpx".into(), get("pixels") / 1e6), ("mtri".into(), get("triangles") / 1e6), ("kdraw".into(), get("draws") / 1e3)])
}

const GPU_TERMS: [&str; 5] = ["one", "mpx", "mtri", "kdraw", "mshadow"];
const CPU_TERMS: [&str; 3] = ["one", "kdraw", "mtri"];
const PASS_TERMS: [&str; 4] = ["one", "mpx", "mtri", "kdraw"];

/// Solves `a x = b` by Gaussian elimination with partial pivoting.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-12 {
            return None;
        }
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            for k in c..n {
                a[r][k] -= f * a[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        x[r] = (b[r] - (r + 1..n).map(|k| a[r][k] * x[k]).sum::<f64>()) / a[r][r];
    }
    Some(x)
}

/// Least squares with no coefficient negative: the best of every subset
/// of the terms whose unconstrained solution has none negative (few terms).
pub fn nnls(rows: &[Vec<f64>], y: &[f64]) -> (Vec<f64>, f64) {
    let k = rows.first().map_or(0, Vec::len);
    let mut best = (vec![0.0; k], f64::INFINITY);
    for mask in 1u32..(1 << k) {
        let cols: Vec<usize> = (0..k).filter(|c| mask >> c & 1 == 1).collect();
        let a: Vec<Vec<f64>> = cols.iter().map(|&i| cols.iter().map(|&j| rows.iter().map(|r| r[i] * r[j]).sum()).collect()).collect();
        let b: Vec<f64> = cols.iter().map(|&i| rows.iter().zip(y).map(|(r, y)| r[i] * y).sum()).collect();
        let Some(x) = solve(a, b) else { continue };
        if x.iter().any(|&v| v < 0.0) {
            continue;
        }
        let mut full = vec![0.0; k];
        for (c, v) in cols.iter().zip(x) {
            full[*c] = v;
        }
        let sse: f64 = rows.iter().zip(y).map(|(r, y)| (r.iter().zip(&full).map(|(a, b)| a * b).sum::<f64>() - y).powi(2)).sum();
        if sse < best.1 {
            best = (full, sse);
        }
    }
    let rms = (best.1 / y.len().max(1) as f64).sqrt();
    (best.0, rms)
}

fn fit_linear(terms: &[&str], data: &[(BTreeMap<String, f64>, f64)]) -> Linear {
    let rows: Vec<Vec<f64>> = data.iter().map(|(f, _)| terms.iter().map(|t| f.get(*t).copied().unwrap_or(0.0)).collect()).collect();
    let y: Vec<f64> = data.iter().map(|(_, y)| *y).collect();
    let (coef, rms) = nnls(&rows, &y);
    Linear { terms: terms.iter().map(|t| t.to_string()).collect(), coef, n: data.len(), rms }
}

/// What the model says a frame at `level` takes, ms: CPU, GPU, and each pass.
pub struct Predicted {
    pub cpu: f64,
    pub gpu: f64,
    pub passes: BTreeMap<String, f64>,
}

impl Model {
    pub fn predict(&self, m: &BTreeMap<String, f64>, scale: f64) -> Predicted {
        let f = features(m, scale, self.size);
        Predicted {
            cpu: self.cpu.predict(&f),
            gpu: self.gpu.predict(&f),
            passes: self.passes.iter().map(|(name, l)| (name.clone(), l.predict(&pass_features(m, name)))).collect(),
        }
    }

    /// The level the controller settles at, and the frame rate it then
    /// gives, where `at(level)` is what a frame at a level costs. The
    /// controller is `render::scale` itself, told the display's ticks and
    /// the modelled frames for a minute of flight; the level held longest
    /// in the last 20 s is the answer.
    pub fn settle(&self, at: &dyn Fn(&render::scale::Level) -> (f64, f64)) -> (render::scale::Level, f64) {
        use render::scale::{Input, Sample, State, bounds, step};
        let mut b = bounds(self.size, 1.0);
        if !self.reach {
            b.reach = 0;
        }
        let tick = 1000.0 / self.display_hz;
        let mut s = State::new(0.0, b, None);
        // In whole ticks of the display: a frame given at a tick is shown
        // at the first tick after its work is done, and the next is given
        // no sooner than a frame of the rate held after it.
        let ticks = (60_000.0 / tick) as u64;
        let last = ticks - (20_000.0 / tick) as u64;
        let (mut next, mut shown_last) = (0u64, None::<u64>);
        let mut held: Vec<(render::scale::Level, f64)> = Vec::new();
        for k in 0..ticks {
            let t = k as f64 * tick;
            s = step(s, Input::Tick(t));
            if k < next {
                continue;
            }
            let level = s.level;
            let (cpu, gpu) = at(&level);
            let took = ((cpu.max(gpu) / tick).ceil() as u64).max(1);
            let shown = k + took;
            let interval = shown_last.map_or(took, |p| shown - p) as f64 * tick;
            s = step(s, Input::Frame(Sample { now: shown as f64 * tick, interval, cpu, gpu: Some(gpu) }));
            shown_last = Some(shown);
            let period = ((1000.0 / level.rate / tick).round() as u64).max(1);
            next = (k + period).max(shown);
            if k >= last {
                match held.iter_mut().find(|(l, _)| *l == level) {
                    Some(e) => e.1 += interval,
                    None => held.push((level, interval)),
                }
            }
        }
        let level = held.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(s.level, |(l, _)| *l);
        let (cpu, gpu) = at(&level);
        let fps = level.rate.min(1000.0 / ((cpu.max(gpu) / tick).ceil() * tick).max(tick));
        (level, fps)
    }
}

/// A level of the controller as the cost map samples it.
pub fn sampled(level: &render::scale::Level) -> Level {
    Level { scale: f64::from(level.scale), detail: detail(level.rung), reach: reach(level.reach) }
}

/// The measures at a level of the controller, from measures sampled at
/// other levels (`(level, measures)`): those of the same reach, or the
/// nearest, interpolated in the effective detail, scale times detail,
/// which the terrain's, the buildings' and the landmarks' detail follow.
pub fn estimate(sampled: &[(Level, &BTreeMap<String, f64>)], want: &Level) -> BTreeMap<String, f64> {
    let reach = sampled.iter().map(|(l, _)| l.reach).min_by(|a, b| (a - want.reach).abs().total_cmp(&(b - want.reach).abs())).unwrap_or(1.0);
    let mut at: Vec<(f64, &BTreeMap<String, f64>, f64)> = sampled.iter().filter(|(l, _)| l.reach == reach).map(|(l, m)| (l.scale * l.detail, *m, l.scale)).collect();
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    let e = want.scale * want.detail;
    let Some(first) = at.first() else { return BTreeMap::new() };
    let below = at.iter().rev().find(|(x, _, _)| *x <= e).unwrap_or(first);
    let above = at.iter().find(|(x, _, _)| *x >= e).unwrap_or(at.last().expect("not empty"));
    let w = if (above.0 - below.0).abs() < 1e-9 { 0.0 } else { (e - below.0) / (above.0 - below.0) };
    let keys: std::collections::BTreeSet<&String> = below.1.keys().chain(above.1.keys()).collect();
    keys.into_iter()
        .map(|k| {
            let (a, b) = (below.1.get(k).copied().unwrap_or(0.0), above.1.get(k).copied().unwrap_or(0.0));
            // Pixels go with the scale's square, not the detail.
            let v = if k.ends_with("/pixels") { a * (want.scale / below.2).powi(2) } else { a + (b - a) * w };
            (k.clone(), v)
        })
        .collect()
}

#[derive(clap::Args)]
pub struct FitArgs {
    /// Timed Deck flight reports, or a directory of them (perf/deck-flights)
    #[arg(long, required = true)]
    reports: Vec<PathBuf>,
    /// The model to write
    #[arg(long)]
    out: PathBuf,
    /// The levels sampled for the settled level's prediction, scale:detail:reach
    #[arg(long, value_delimiter = ',', value_parser = Level::parse, default_value = "1:1:1,1:0.7:1,1:0.5:1")]
    levels: Vec<Level>,
    /// The display's rate for the settled levels, Hz: to predict them on another display. The default is the
    /// reports' display. The fit is the same.
    #[arg(long)]
    display: Option<f64>,
}

/// A piece of a flight: where it was, the level, and what its frames took.
struct Segment {
    route: String,
    view: View,
    cpu: f64,
    gpu: f64,
    passes: BTreeMap<String, f64>,
    interval: f64,
    level: render::scale::Level,
}

fn query_value(query: &str, key: &str) -> Option<String> {
    query.trim_start_matches('?').split('&').find_map(|p| p.strip_prefix(&format!("{key}=")).map(str::to_string))
}

fn reports(paths: &[PathBuf]) -> Result<Vec<Value>, String> {
    let mut files = Vec::new();
    for p in paths {
        let p = crate::given(p);
        if p.is_dir() {
            let mut found: Vec<PathBuf> = std::fs::read_dir(&p).map_err(|e| format!("{}: {e}", p.display()))?.filter_map(|e| Some(e.ok()?.path())).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
            found.sort();
            files.extend(found);
        } else {
            files.push(p);
        }
    }
    let mut out = Vec::new();
    for f in files {
        let v: Value = serde_json::from_slice(&std::fs::read(&f).map_err(|e| format!("{}: {e}", f.display()))?).map_err(|e| format!("{}: {e}", f.display()))?;
        if v["kind"] == "deck-flights" {
            out.push(v);
        }
    }
    Ok(out)
}

/// A display line's rate (deck/flights/frames.py `device`): "89.89 Hz",
/// or "60 Hz assumed; ...".
fn display_line(line: &str) -> Option<f64> {
    line.split_whitespace().next()?.parse::<f64>().ok().filter(|hz| *hz > 0.0)
}

/// The display's rate in a Deck report: its device's display line, or a
/// run's. A report without one (flown before run.py read the line) gives
/// the slowest display of 60 Hz or more that each rate held is a whole
/// fraction of (`render::scale::rates`): 45 and 30 held say 90 Hz.
fn display_of(report: &Value) -> Option<f64> {
    let runs = || report["routes"].as_array().into_iter().flatten().flat_map(|route| route["runs"].as_array().into_iter().flatten());
    if let Some(hz) = report["device"]["display"].as_str().and_then(display_line) {
        return Some(hz);
    }
    if let Some(hz) = runs().find_map(|run| run["device"]["display"].as_str().and_then(display_line)) {
        return Some(hz);
    }
    let held: Vec<f64> = runs().flat_map(|run| run["segments"].as_array().into_iter().flatten()).filter_map(|s| s["rate"].as_f64()).collect();
    if held.is_empty() {
        return None;
    }
    render::scale::DISPLAY_RATES.iter().copied().filter(|&hz| hz >= 59.5).find(|&hz| held.iter().all(|&r| render::scale::rates(hz).iter().any(|&x| (x - r).abs() < 0.5)))
}

pub fn fit(args: FitArgs) -> Result<(), String> {
    let reports = reports(&args.reports)?;
    let mut segments = Vec::new();
    let mut display_hz: Vec<f64> = Vec::new();
    let mut reached = false;
    for r in &reports {
        if let Some(hz) = display_of(r) {
            display_hz.push(hz);
        }
        for route in r["routes"].as_array().into_iter().flatten() {
            let name = route["name"].as_str().unwrap_or("?").to_string();
            let query = route["query"].as_str().unwrap_or("");
            let (Some(date), Some(utc)) = (query_value(query, "date"), query_value(query, "time")) else { continue };
            for run in route["runs"].as_array().into_iter().flatten().filter(|run| run["status"] == "ok") {
                for s in run["segments"].as_array().into_iter().flatten() {
                    let n = |k: &str| s[k].as_f64();
                    let (Some(lat), Some(lon), Some(height), Some(heading), Some(gpu), Some(cpu)) = (n("lat"), n("lon"), n("height_ft"), n("heading"), n("gpu_ms"), n("cpu_ms")) else { continue };
                    let level = render::scale::Level { scale: n("scale").unwrap_or(1.0) as f32, rung: n("rung").unwrap_or(0.0) as usize, rate: n("rate").unwrap_or(60.0), reach: n("reach").unwrap_or(0.0) as usize };
                    reached |= level.reach > 0;
                    let view = View { lat, lon, agl: (height * 0.3048).max(2.0), heading, pitch: 0.0, date: date.clone(), utc: utc.clone(), level: sampled(&level) };
                    let passes = s["passes"].as_object().map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect()).unwrap_or_default();
                    segments.push(Segment { route: name.clone(), view, cpu, gpu, passes, interval: n("interval_ms").unwrap_or(0.0), level });
                }
            }
        }
    }
    if segments.is_empty() {
        return Err("no measured segments in the reports: fly the routes first (deck/flights)".into());
    }
    display_hz.sort_by(f64::total_cmp);
    let hz = display_hz.get(display_hz.len() / 2).copied().ok_or("no report says the display's rate, and no level held says it")?;
    let hz = args.display.unwrap_or(hz);
    eprintln!("costmap: fitting {} segments of {} reports; display {hz} Hz", segments.len(), reports.len());
    let size = (1280, 800);
    // Each segment at its own level, and at the levels the settled level is predicted from.
    let jobs: Vec<View> = segments.iter().flat_map(|s| std::iter::once(s.view.clone()).chain(args.levels.iter().map(|l| View { level: *l, ..s.view.clone() }))).collect();
    let costs = laps::parallel::map_singly(&jobs, |_, view| sample::cost(view, size));
    laps::lap("costmap: the flights' views");
    let per = 1 + args.levels.len();
    let mut gpu_data = Vec::new();
    let mut cpu_data = Vec::new();
    let mut pass_data: BTreeMap<String, Vec<(BTreeMap<String, f64>, f64)>> = BTreeMap::new();
    for (k, s) in segments.iter().enumerate() {
        let Ok(c) = &costs[k * per] else { continue };
        let f = features(&c.m, s.view.level.scale, size);
        gpu_data.push((f.clone(), s.gpu));
        cpu_data.push((f, s.cpu));
        for (name, ms) in &s.passes {
            pass_data.entry(name.clone()).or_default().push((pass_features(&c.m, name), *ms));
        }
    }
    let mut model = Model {
        size,
        display_hz: hz,
        reach: reached,
        gpu: fit_linear(&GPU_TERMS, &gpu_data),
        cpu: fit_linear(&CPU_TERMS, &cpu_data),
        passes: pass_data.iter().filter(|(_, d)| d.len() >= 8).map(|(n, d)| (n.clone(), fit_linear(&PASS_TERMS, d))).collect(),
        routes: BTreeMap::new(),
    };
    // Prediction against measurement, route by route.
    let mut by_route: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (k, s) in segments.iter().enumerate() {
        by_route.entry(s.route.clone()).or_default().push(k);
    }
    for (route, ks) in &by_route {
        let (mut ge, mut ce, mut pe) = (Vec::new(), Vec::new(), BTreeMap::<String, Vec<f64>>::new());
        let mut settled = Vec::new();
        for &k in ks {
            let s = &segments[k];
            let Ok(c) = &costs[k * per] else { continue };
            let p = model.predict(&c.m, s.view.level.scale);
            ge.push((p.gpu - s.gpu) / s.gpu.max(0.1));
            ce.push((p.cpu - s.cpu) / s.cpu.max(0.1));
            for (name, ms) in &s.passes {
                if let Some(pm) = p.passes.get(name) {
                    pe.entry(name.clone()).or_default().push(pm - ms);
                }
            }
            let at_levels: Vec<(Level, &BTreeMap<String, f64>)> = (0..args.levels.len()).filter_map(|j| Some((args.levels[j], &costs[k * per + 1 + j].as_ref().ok()?.m))).collect();
            if !at_levels.is_empty() {
                let (level, fps) = model.settle(&|l| {
                    let m = estimate(&at_levels, &sampled(l));
                    let p = model.predict(&m, f64::from(l.scale));
                    (p.cpu, p.gpu)
                });
                settled.push((level, fps, s.level, 1000.0 / s.interval.max(1.0)));
            }
        }
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied()
        };
        let abs_median = |v: &Vec<f64>| median(v.iter().map(|x| x.abs()).collect());
        let field = |f: &dyn Fn(&(render::scale::Level, f64, render::scale::Level, f64)) -> f64| median(settled.iter().map(f).collect());
        model.routes.insert(
            route.clone(),
            serde_json::json!({
                "segments": ks.len(),
                "gpu_error_median": median(ge.clone()), "gpu_error_abs_median": abs_median(&ge),
                "cpu_error_median": median(ce.clone()), "cpu_error_abs_median": abs_median(&ce),
                "pass_error_ms_median": pe.iter().map(|(n, v)| (n.clone(), median(v.clone()))).collect::<BTreeMap<_, _>>(),
                "predicted": {"scale": field(&|x| f64::from(x.0.scale)), "rung": field(&|x| x.0.rung as f64), "rate": field(&|x| x.0.rate), "reach": field(&|x| x.0.reach as f64), "fps": field(&|x| x.1)},
                "measured": {"scale": field(&|x| f64::from(x.2.scale)), "rung": field(&|x| x.2.rung as f64), "rate": field(&|x| x.2.rate), "reach": field(&|x| x.2.reach as f64), "fps": field(&|x| x.3)},
            }),
        );
    }
    let out = crate::given(&args.out);
    std::fs::write(&out, serde_json::to_string_pretty(&model).map_err(|e| e.to_string())? + "\n").map_err(|e| format!("{}: {e}", out.display()))?;
    println!("GPU ms = {}  (rms {:.2} ms, {} segments)", terms(&model.gpu), model.gpu.rms, model.gpu.n);
    println!("CPU ms = {}  (rms {:.2} ms)", terms(&model.cpu), model.cpu.rms);
    for (route, v) in &model.routes {
        println!("{route}: GPU error {:+.0}% (|median| {:.0}%), CPU {:+.0}%; settled predicted {} against measured {}", pct(&v["gpu_error_median"]), pct(&v["gpu_error_abs_median"]), pct(&v["cpu_error_median"]), v["predicted"], v["measured"]);
    }
    println!("model: {}", out.display());
    Ok(())
}

fn pct(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN) * 100.0
}

fn terms(l: &Linear) -> String {
    l.terms.iter().zip(&l.coef).filter(|(_, c)| **c != 0.0).map(|(t, c)| format!("{c:.3}·{t}")).collect::<Vec<_>>().join(" + ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn least_squares_keeps_coefficients_positive() {
        let rows: Vec<Vec<f64>> = (0..20).map(|i| vec![1.0, i as f64, (i % 3) as f64]).collect();
        let y: Vec<f64> = rows.iter().map(|r| 2.0 + 0.5 * r[1]).collect();
        let (x, rms) = nnls(&rows, &y);
        assert!((x[0] - 2.0).abs() < 1e-6 && (x[1] - 0.5).abs() < 1e-6 && x[2].abs() < 1e-6, "{x:?}");
        assert!(rms < 1e-6);
    }

    #[test]
    fn the_display_rate_comes_from_the_report() {
        let said = serde_json::json!({"device": {"display": "89.89 Hz"}, "routes": []});
        assert_eq!(display_of(&said), Some(89.89));
        let assumed = serde_json::json!({"device": {"display": "60 Hz assumed; the monitor says none"}, "routes": []});
        assert_eq!(display_of(&assumed), Some(60.0));
        // A report of 2026-12-12 has no display line: the rates held say 90 Hz.
        let held = serde_json::json!({"device": {"display": null}, "routes": [{"runs": [{"device": {"display": null}, "segments": [{"rate": 45.0}, {"rate": 30.0}]}]}]});
        assert_eq!(display_of(&held), Some(90.0));
        let thirty = serde_json::json!({"routes": [{"runs": [{"segments": [{"rate": 30.0}]}]}]});
        assert_eq!(display_of(&thirty), Some(60.0));
    }

    #[test]
    fn a_cheap_scene_settles_at_the_display_rate_and_full_scale() {
        let model = Model { size: (1280, 800), display_hz: 60.0, reach: false, ..Model::default() };
        let (level, fps) = model.settle(&|_| (4.0, 5.0));
        assert_eq!((level.scale, level.rung, level.rate), (1.0, 0, 60.0));
        assert!((fps - 60.0).abs() < 1e-6);
    }

    #[test]
    fn a_costly_scene_settles_lower() {
        let model = Model { size: (1280, 800), display_hz: 60.0, reach: false, ..Model::default() };
        let (level, _) = model.settle(&|l| (5.0, 4.0 + 30.0 * f64::from(l.scale).powi(2)));
        assert!(level.scale < 1.0 || level.rate < 60.0, "{level:?}");
    }
}
