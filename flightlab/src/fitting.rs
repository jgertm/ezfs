//! Fitting an aircraft's flight model to its published figures.
//!
//! An aircraft's `handbook.rs` lists checks: a published figure, how to
//! measure the same thing in the simulation, and how far apart the two
//! may be. Its tests hold the flight model to every check. This module
//! is the tool that makes them pass: it adjusts the parameters that
//! `flight.toml` declares under `[fit]`, each within its stated range, to
//! bring the measurements to the figures, and writes the result back
//! into `flight.toml` with a record of what it did.
//!
//!     bazelisk run //assets/aircraft/<id>:flight_fit             # fit and write
//!     bazelisk run //assets/aircraft/<id>:flight_fit -- --report # only compare
//!
//! The fit is a least-squares one: the mismatch of each check is counted
//! in units of its tolerance, and the sum of their squares is minimised
//! by the Levenberg-Marquardt method, with the parameters held inside
//! their ranges. It always starts from the `start` values in the file,
//! not from the last fit, so running it twice gives the same answer.

use std::path::PathBuf;

use clap::Parser;
use serde_json::Value;
use sim::Aircraft;
use sim::aircraft::Description;

use crate::reference::Reference;

/// One published figure and its measurement.
pub struct Check {
    pub name: String,
    pub unit: &'static str,
    /// The published figure. For a figure published as a range, its
    /// middle, with a tolerance that reaches both ends.
    pub handbook: f64,
    /// How far the simulation may be from it, in the same unit.
    pub tolerance: f64,
    /// Whether the fit uses this check. The tests use them all.
    pub fit: bool,
    /// The simulation's figure, or `None` if the manoeuvre could not be
    /// flown. With `flown`, steady figures are confirmed by flying on
    /// from the trim, which the tests ask for and the fit does not.
    pub measure: Box<dyn Fn(&Aircraft, bool) -> Option<f64> + Send + Sync>,
}

impl Check {
    pub fn new(
        name: impl Into<String>,
        unit: &'static str,
        handbook: f64,
        tolerance: f64,
        fit: bool,
        measure: impl Fn(&Aircraft, bool) -> Option<f64> + Send + Sync + 'static,
    ) -> Check {
        Check { name: name.into(), unit, handbook, tolerance, fit, measure: Box::new(measure) }
    }
}

/// A check's outcome.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub name: String,
    pub unit: &'static str,
    pub handbook: f64,
    pub simulated: Option<f64>,
    pub tolerance: f64,
}

impl Outcome {
    /// The mismatch in tolerances. A manoeuvre that could not be flown
    /// counts as far out.
    pub fn error(&self) -> f64 {
        self.simulated.map_or(10.0, |s| (s - self.handbook) / self.tolerance)
    }

    pub fn passes(&self) -> bool {
        self.error().abs() <= 1.0
    }
}

/// Measures every check that `keep` passes, several at a time.
pub fn outcomes(ac: &Aircraft, checks: &[Check], flown: bool, keep: impl Fn(&Check) -> bool) -> Vec<Outcome> {
    let chosen: Vec<&Check> = checks.iter().filter(|c| keep(c)).collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(chosen.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(vec![None; chosen.len()]);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(check) = chosen.get(i) else { break };
                    let begun = std::time::Instant::now();
                    let simulated = (check.measure)(ac, flown);
                    // A check that takes long says so: these are the
                    // tests' time.
                    if begun.elapsed().as_secs_f64() > 2.0 {
                        eprintln!("{:.1} s measuring {}", begun.elapsed().as_secs_f64(), check.name);
                    }
                    results.lock().unwrap()[i] = Some(simulated);
                }
            });
        }
    });
    let results = results.into_inner().unwrap();
    chosen
        .iter()
        .zip(results)
        .map(|(c, simulated)| Outcome {
            name: c.name.clone(),
            unit: c.unit,
            handbook: c.handbook,
            simulated: simulated.flatten(),
            tolerance: c.tolerance,
        })
        .collect()
}

/// A table of outcomes, one a line.
pub fn table(outcomes: &[Outcome]) -> String {
    let mut out = format!("{:58} {:>9} {:>9} {:>9}  {}\n", "check", "handbook", "simulated", "tolerance", "");
    for o in outcomes {
        let simulated = o.simulated.map_or("not flown".to_string(), |s| format!("{s:9.2}"));
        out += &format!(
            "{:58} {:9.2} {:>9} {:9.2}  {}{}\n",
            format!("{} [{}]", o.name, o.unit),
            o.handbook,
            simulated,
            o.tolerance,
            if o.passes() { "ok" } else { "OUT" },
            if o.passes() { String::new() } else { format!(" by {:+.1} tolerances", o.error()) },
        );
    }
    out
}

/// A parameter the fit may adjust: where it is in the flight model file
/// (`sections.wing.stall_alpha`; a list of named tables is addressed by
/// name, `contacts.left main.mu_brake`), other places that take the same
/// value, and the range it must stay in.
#[derive(Clone, Debug)]
pub struct Parameter {
    pub paths: Vec<String>,
    pub start: f64,
    pub range: (f64, f64),
}

fn parameters(source: &toml_edit::DocumentMut) -> Vec<Parameter> {
    let number = |item: &toml_edit::Item| item.as_float().or(item.as_integer().map(|i| i as f64));
    source["fit"]["parameter"]
        .as_array_of_tables()
        .expect("flight file has no [[fit.parameter]]")
        .iter()
        .map(|t| {
            let range = t["range"].as_array().expect("range");
            let bound = |i: usize| {
                let v = range.get(i).expect("range has two ends");
                v.as_float().or(v.as_integer().map(|x| x as f64)).expect("range is numbers")
            };
            let mut paths = vec![t["path"].as_str().expect("path").to_string()];
            if let Some(also) = t.get("also").and_then(|a| a.as_array()) {
                paths.extend(also.iter().map(|p| p.as_str().expect("also is paths").to_string()));
            }
            Parameter { paths, start: number(&t["start"]).expect("start"), range: (bound(0), bound(1)) }
        })
        .collect()
}

/// The value at a dotted path in the built flight model.
fn at_json<'a>(root: &'a mut Value, path: &str) -> &'a mut Value {
    path.split('.').fold(root, |v, step| match v {
        Value::Array(items) => items
            .iter_mut()
            .find(|item| item.get("name").and_then(Value::as_str) == Some(step))
            .unwrap_or_else(|| panic!("{path}: nothing named {step:?}")),
        other => other.get_mut(step).unwrap_or_else(|| panic!("{path}: no {step:?}")),
    })
}

/// The built flight model with the parameters at the given values.
fn with_values(built: &Value, parameters: &[Parameter], values: &[f64]) -> Aircraft {
    let mut built = built.clone();
    for (p, &x) in parameters.iter().zip(values) {
        for path in &p.paths {
            *at_json(&mut built, path) = Value::from(x);
        }
    }
    let description: Description = serde_json::from_value(built).expect("the built flight model");
    Aircraft::new(description).expect("the flight model with fitted values")
}

/// Solves the symmetric system `a x = b` by Gaussian elimination.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-14 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..n {
            let k = a[row][col] / a[col][col];
            for j in col..n {
                a[row][j] -= k * a[col][j];
            }
            b[row] -= k * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let sum: f64 = (row + 1..n).map(|j| a[row][j] * x[j]).sum();
        x[row] = (b[row] - sum) / a[row][row];
    }
    Some(x)
}

fn cost(errors: &[f64]) -> f64 {
    errors.iter().map(|e| e * e).sum()
}

/// Levenberg-Marquardt on parameters scaled to 0..1 over their ranges.
/// `errors` gives the mismatches at a point. Returns the best point.
fn minimise(start: Vec<f64>, errors: &(dyn Fn(&[f64]) -> Vec<f64> + Sync), rounds: usize) -> Vec<f64> {
    let n = start.len();
    let mut x = start;
    let mut r = errors(&x);
    let mut damping = 1e-2;
    for round in 0..rounds {
        eprintln!("round {round}: sum of squares {:.3}", cost(&r));
        // Jacobian by differences, a column to a thread, stepping away
        // from whichever end of the range is near.
        let h = 0.02;
        let columns: Vec<Vec<f64>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..n)
                .map(|j| {
                    let (x, r) = (&x, &r);
                    scope.spawn(move || {
                        let step = if x[j] + h <= 1.0 { h } else { -h };
                        let mut moved = x.clone();
                        moved[j] += step;
                        let rm = errors(&moved);
                        rm.iter().zip(r).map(|(a, b)| (a - b) / step).collect::<Vec<f64>>()
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let jtj = |a: usize, b: usize| -> f64 { columns[a].iter().zip(&columns[b]).map(|(p, q)| p * q).sum() };
        let gradient: Vec<f64> = (0..n).map(|j| columns[j].iter().zip(&r).map(|(p, q)| p * q).sum()).collect();
        let mut improved = false;
        for _ in 0..8 {
            let matrix: Vec<Vec<f64>> = (0..n)
                .map(|a| (0..n).map(|b| jtj(a, b) + if a == b { damping * (jtj(a, a) + 1e-6) } else { 0.0 }).collect())
                .collect();
            let Some(step) = solve(matrix, gradient.iter().map(|g| -g).collect()) else { break };
            let trial: Vec<f64> = x.iter().zip(&step).map(|(a, d)| (a + d).clamp(0.0, 1.0)).collect();
            let rt = errors(&trial);
            if cost(&rt) < cost(&r) {
                let gain = cost(&r) - cost(&rt);
                (x, r) = (trial, rt);
                damping = (damping * 0.3).max(1e-6);
                improved = gain > 1e-4;
                break;
            }
            damping *= 10.0;
        }
        if !improved {
            break;
        }
    }
    eprintln!("fitted: sum of squares {:.3}", cost(&r));
    x
}

/// A number with four significant figures, which is more than any of
/// these parameters is known to.
pub(crate) fn rounded(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    let scale = 10f64.powi(3 - x.abs().log10().floor() as i32);
    (x * scale).round() / scale
}

/// Sets the number at a dotted path in the flight file, keeping the
/// comment beside it.
pub(crate) fn set_toml(doc: &mut toml_edit::DocumentMut, path: &str, x: f64) {
    let mut item: &mut toml_edit::Item = doc.as_item_mut();
    for step in path.split('.') {
        item = if let Some(tables) = item.as_array_of_tables_mut() {
            let table = tables
                .iter_mut()
                .find(|t| t.get("name").and_then(|n| n.as_str()) == Some(step))
                .unwrap_or_else(|| panic!("{path}: nothing named {step:?}"));
            // An array's tables are not items; go one key further here.
            return set_in_table(table, path, x);
        } else {
            item.get_mut(step).unwrap_or_else(|| panic!("{path}: no {step:?}"))
        };
    }
    let value = item.as_value_mut().unwrap_or_else(|| panic!("{path} is not a value"));
    let decor = value.decor().clone();
    *value = toml_edit::Value::from(x);
    *value.decor_mut() = decor;
}

fn set_in_table(table: &mut toml_edit::Table, path: &str, x: f64) {
    let key = path.rsplit('.').next().unwrap();
    let value = table
        .get_mut(key)
        .and_then(|i| i.as_value_mut())
        .unwrap_or_else(|| panic!("{path}: no value {key:?}"));
    let decor = value.decor().clone();
    *value = toml_edit::Value::from(x);
    *value.decor_mut() = decor;
}

#[derive(Parser)]
#[command(about = "Fit an aircraft's flight model to its published figures")]
struct Args {
    /// The built flight model file.
    #[arg(long)]
    flight: PathBuf,
    /// The directory of reference data.
    #[arg(long)]
    reference: PathBuf,
    /// The flight.toml to read the parameters from and write the fit to,
    /// relative to the workspace.
    #[arg(long)]
    source: PathBuf,
    /// Compare the flight model as built with every check and stop.
    #[arg(long)]
    report: bool,
    /// The most rounds of fitting.
    #[arg(long, default_value_t = 12)]
    rounds: usize,
}

/// The fit tool of one aircraft: its `main`. `checks` lists the
/// aircraft's checks from its reference data.
pub fn main(checks: fn(&Reference) -> Vec<Check>) {
    let args = Args::parse();
    let reference = Reference::load(&args.reference);
    let checks = checks(&reference);
    let text = std::fs::read_to_string(&args.flight).unwrap_or_else(|e| panic!("{}: {e}", args.flight.display()));
    let built: Value = serde_json::from_str(&text).expect("the built flight model");

    if args.report {
        let ac = Aircraft::new(serde_json::from_value(built).expect("the built flight model")).unwrap();
        let all = outcomes(&ac, &checks, true, |_| true);
        print!("{}", table(&all));
        let out = all.iter().filter(|o| !o.passes()).count();
        println!("{} checks, {} outside tolerance", all.len(), out);
        return;
    }

    // `bazel run` starts in the runfiles; the file to write is in the
    // workspace.
    let workspace = std::env::var("BUILD_WORKSPACE_DIRECTORY").map(PathBuf::from).unwrap_or_default();
    let source_path = workspace.join(&args.source);
    let source_text =
        std::fs::read_to_string(&source_path).unwrap_or_else(|e| panic!("{}: {e}", source_path.display()));
    let mut source: toml_edit::DocumentMut = source_text.parse().expect("flight.toml");
    let parameters = parameters(&source);

    let unit = |p: &Parameter, x: f64| (x - p.range.0) / (p.range.1 - p.range.0);
    let real = |p: &Parameter, u: f64| p.range.0 + u * (p.range.1 - p.range.0);
    let values = |u: &[f64]| -> Vec<f64> { parameters.iter().zip(u).map(|(p, &u)| real(p, u)).collect() };
    let errors = |u: &[f64]| -> Vec<f64> {
        let ac = with_values(&built, &parameters, &values(u));
        outcomes(&ac, &checks, false, |c| c.fit).iter().map(Outcome::error).collect()
    };
    let start: Vec<f64> = parameters.iter().map(|p| unit(p, p.start).clamp(0.0, 1.0)).collect();
    let start_cost = cost(&errors(&start));
    let fitted_unit = minimise(start.clone(), &errors, args.rounds);
    let fitted: Vec<f64> = values(&fitted_unit).into_iter().map(rounded).collect();

    // Everything, flown, with the fitted values.
    let ac = with_values(&built, &parameters, &fitted);
    let all = outcomes(&ac, &checks, true, |_| true);
    print!("{}", table(&all));
    println!("\n{:44} {:>10} {:>10} {:>22}", "parameter", "start", "fitted", "range");
    for (p, x) in parameters.iter().zip(&fitted) {
        let at_end = if *x <= p.range.0 || *x >= p.range.1 { "  AT THE END OF ITS RANGE" } else { "" };
        println!("{:44} {:10.4} {:10.4} {:>22}{at_end}", p.paths[0], p.start, x, format!("{:?}", p.range));
    }
    let out = all.iter().filter(|o| !o.passes()).count();
    println!("{} checks, {} outside tolerance", all.len(), out);

    // Write the values, and the record of the fit.
    for (p, &x) in parameters.iter().zip(&fitted) {
        for path in &p.paths {
            set_toml(&mut source, path, x);
        }
    }
    let mut record = toml_edit::Table::new();
    let fit_cost = cost(&outcomes(&ac, &checks, false, |c| c.fit).iter().map(Outcome::error).collect::<Vec<_>>());
    record["sum_of_squares_start"] = toml_edit::value(rounded(start_cost));
    record["sum_of_squares_fitted"] = toml_edit::value(rounded(fit_cost));
    record["checks_fitted"] = toml_edit::value(checks.iter().filter(|c| c.fit).count() as i64);
    record["checks_outside_tolerance"] = toml_edit::value(out as i64);
    let mut moved = toml_edit::Array::new();
    for (p, &x) in parameters.iter().zip(&fitted) {
        let mut row = toml_edit::InlineTable::new();
        row.insert("path", p.paths[0].as_str().into());
        row.insert("start", p.start.into());
        row.insert("fitted", x.into());
        moved.push_formatted(toml_edit::Value::InlineTable(row).decorated("\n  ", ""));
    }
    moved.set_trailing("\n");
    moved.set_trailing_comma(true);
    record["parameters"] = toml_edit::value(moved);
    let mut results = toml_edit::Array::new();
    for o in &all {
        let mut row = toml_edit::InlineTable::new();
        row.insert("check", format!("{} [{}]", o.name, o.unit).into());
        row.insert("handbook", rounded(o.handbook).into());
        match o.simulated {
            Some(s) => row.insert("simulated", rounded(s).into()),
            None => row.insert("simulated", "not flown".into()),
        };
        row.insert("tolerance", rounded(o.tolerance).into());
        results.push_formatted(toml_edit::Value::InlineTable(row).decorated("\n  ", ""));
    }
    results.set_trailing("\n");
    results.set_trailing_comma(true);
    record["checks"] = toml_edit::value(results);
    source["fit"]["record"] = toml_edit::Item::Table(record);
    std::fs::write(&source_path, source.to_string()).unwrap_or_else(|e| panic!("{}: {e}", source_path.display()));
    println!("wrote {}", source_path.display());
}
