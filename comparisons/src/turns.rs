//! Two versions of the simulator that fly the same views in turn: how much a
//! change to a shader or to the code gains, with less noise than two builds
//! that each time one version (README.md, "Before and after in one build").
//! And the same for a whole heat map: the times of main and of a change.
//!
//! Each version is a process of its own, `time_cells follow`, with its own
//! shaders, so the two can also be two programs. A line on stdin is a flight,
//! `{"query": ..., "frames": 8}`, and the answer is a line on stdout, its times
//! or `{"error": ...}`. One flies while the other waits. With `"picture"`, the
//! path of a PNG file, it draws the view for its picture.
//!
//! The Deck has two clocks that change the times. The GPU's own is 1040 MHz
//! to 1130 MHz for the first 0.3 s of work and then goes to 1600 MHz, so a
//! flight has few frames. The memory's is 600, 687 or 800 MHz and can stay at
//! one for many flights, which is 5 % of a frame. So a pair of flights
//! counts only if both had the same clocks.

use std::io::{BufRead, BufReader, Lines, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::Duration;

use app::native::Sim;
use clap::Args;
use serde_json::{Value, json};

use crate::{Machine, View, fly, summary};

/// Frames timed in a flight, and how long all its frames may take, ms. A view
/// too slow for that has half the frames.
const FRAMES: u32 = 8;
const LONG: f64 = 320.0;

/// A clock of the GPU above this, MHz, has left the first 0.3 s.
const FAST: u32 = 1300;

/// Pairs of flights of a view of a map, at most: if no two agree, the nearest
/// two count.
const PAIRS: usize = 6;

/// The least time of a pass whose change is told, ms.
const PASS: f64 = 0.05;

#[derive(Args, Debug)]
pub struct Follow {
    #[command(flatten)]
    machine: Machine,

    /// Where the shaders are, in render/, if not in the site
    #[arg(long)]
    shaders: Option<PathBuf>,
}

/// The level at which a clock of the GPU is, MHz: `sclk` or `mclk`. None on a
/// machine that does not say.
fn clock(name: &str) -> Option<u32> {
    let levels = (0..3).find_map(|card| std::fs::read_to_string(format!("/sys/class/drm/card{card}/device/pp_dpm_{name}")).ok())?;
    level(&levels)
}

/// The marked one of the levels, as `1: 1040Mhz *`.
fn level(levels: &str) -> Option<u32> {
    levels.lines().find(|line| line.contains('*'))?.split_whitespace().nth(1)?.to_lowercase().strip_suffix("mhz")?.parse().ok()
}

/// Flies what each line of stdin asks for.
pub fn follow(cli: &Follow) -> Result<(), String> {
    let mut sim: Option<Sim> = None;
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let answer = one(cli, &mut sim, &line).unwrap_or_else(|e| json!({"error": e}));
        writeln!(std::io::stdout(), "{answer}").map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn one(cli: &Follow, sim: &mut Option<Sim>, line: &str) -> Result<Value, String> {
    let request: Value = serde_json::from_str(line).map_err(|e| format!("{e}: {line}"))?;
    if let Some(tile) = request["water"].as_array() {
        let at = |k: usize| tile.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).ok_or_else(|| format!("not a tile: {line}"));
        let sim = sim.as_ref().ok_or("no flight before the water")?;
        return Ok(json!({"water": crate::water(sim, (at(1)?, at(2)?), at(0)?)}));
    }
    let query = request["query"].as_str().ok_or_else(|| format!("no query: {line}"))?;
    let sim = match sim {
        Some(sim) => sim,
        None => sim.insert(cli.machine.start(query, cli.shaders.as_deref())?),
    };
    let timeout = Duration::from_secs(cli.machine.timeout);
    if let Some(out) = request["picture"].as_str() {
        crate::draw(sim, query, timeout, Path::new(out))?;
        crate::unread()?;
        return Ok(json!({}));
    }
    let frames = request["frames"].as_u64().ok_or_else(|| format!("no frames: {line}"))?;
    let lap = fly(sim, query, timeout, frames as u32)?;
    let clocks = json!([clock("sclk"), clock("mclk")]);
    let mut answer = summary(&lap);
    answer["clocks"] = clocks;
    answer["gpu"] = json!(Machine::gpu(sim));
    crate::unread()?;
    Ok(answer)
}

/// A version of the simulator, in its process.
struct Side {
    name: &'static str,
    child: Child,
    to: ChildStdin,
    from: Lines<BufReader<ChildStdout>>,
}

impl Side {
    fn start(name: &'static str, program: &Path, machine: &Machine, shaders: Option<&Path>) -> Result<Side, String> {
        let mut command = Command::new(program);
        command.arg("follow").args(machine.args());
        if let Some(shaders) = shaders {
            command.arg("--shaders").arg(shaders);
        }
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| format!("{}: {e}", program.display()))?;
        let (to, from) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
        Ok(Side { name, child, to, from: BufReader::new(from).lines() })
    }

    fn ask(&mut self, request: &Value) -> Result<(), String> {
        writeln!(self.to, "{request}").map_err(|e| format!("{}: {e}", self.name))
    }

    fn answer(&mut self) -> Result<Value, String> {
        let line = self.from.next().ok_or_else(|| format!("{}: ended", self.name))?.map_err(|e| format!("{}: {e}", self.name))?;
        let answer: Value = serde_json::from_str(&line).map_err(|e| format!("{}: {e}: {line}", self.name))?;
        match answer["error"].as_str() {
            Some(e) => Err(format!("{}: {e}", self.name)),
            None => Ok(answer),
        }
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A mean, and how far the true one can be from it: 95 % of the time it is
/// nearer.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mean {
    of: f64,
    within: f64,
}

impl Mean {
    fn new(values: &[f64]) -> Mean {
        let n = values.len() as f64;
        let of = values.iter().sum::<f64>() / n;
        let deviation = (values.iter().map(|v| (v - of).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
        // Student's t for 95 % (Abramowitz and Stegun, 26.7.5).
        let free = n - 1.0;
        Mean { of, within: (1.960 + 2.372 / free + 2.823 / (free * free)) * deviation / n.sqrt() }
    }

    /// The mean of what is known this well of several views.
    fn all(of: &[Mean]) -> Mean {
        let n = of.len() as f64;
        Mean { of: of.iter().map(|m| m.of).sum::<f64>() / n, within: of.iter().map(|m| m.within.powi(2)).sum::<f64>().sqrt() / n }
    }

    fn proven(self) -> bool {
        self.of.abs() > self.within
    }

    fn percent(self) -> String {
        format!("{:+.2} % ± {:.2} %{}", self.of * 100.0, self.within * 100.0, if self.proven() { "" } else { ", not proven" })
    }
}

/// Asks both at the same time.
fn ask_both(sides: &mut [Side; 2], request: &Value) -> Result<Pair, String> {
    sides.iter_mut().try_for_each(|side| side.ask(request))?;
    let [a, b] = sides;
    Ok([a.answer()?, b.answer()?])
}

/// Asks one after the other: each is the first in every second turn.
fn ask_in_turn(sides: &mut [Side; 2], request: &Value, turn: usize) -> Result<Pair, String> {
    let mut pair = Pair::default();
    for n in [turn % 2, (turn + 1) % 2] {
        sides[n].ask(request)?;
        pair[n] = sides[n].answer()?;
    }
    Ok(pair)
}

/// Two flights of a view, one after the other: of what was kept, and of now.
type Pair = [Value; 2];

/// Whether both flights had the same clocks, and slow ones.
fn alike([a, b]: &Pair) -> bool {
    let fast = |v: &Value| v["clocks"][0].as_u64().is_some_and(|mhz| mhz > u64::from(FAST));
    a["clocks"][1] == b["clocks"][1] && !fast(a) && !fast(b)
}

/// The frames timed in a flight of a view whose frames take this long, ms.
fn frames(slow: f64) -> u32 {
    if f64::from(crate::BEFORE + FRAMES) * slow > LONG { FRAMES / 2 } else { FRAMES }
}

/// How much more time the second takes: 0.1 is 10 %.
fn change(pairs: &[&Pair], key: &str) -> Mean {
    let ms = |v: &Value| v[key].as_f64().unwrap_or(f64::NAN);
    Mean::new(&pairs.iter().map(|[a, b]| ms(b) / ms(a) - 1.0).collect::<Vec<_>>())
}

fn time(pairs: &[&Pair], side: usize, key: &str) -> f64 {
    pairs.iter().map(|pair| pair[side][key].as_f64().unwrap_or(f64::NAN)).sum::<f64>() / pairs.len() as f64
}

/// The passes whose time changed by more than the noise, ms, the most first.
fn passes(pairs: &[&Pair]) -> Vec<(String, Mean)> {
    let ms = |v: &Value, name: &str| v["passes"].as_array().into_iter().flatten().find(|p| p[0] == name).and_then(|p| p[1].as_f64()).unwrap_or(0.0);
    let mut names: Vec<&str> = pairs.iter().flat_map(|pair| pair.iter()).flat_map(|v| v["passes"].as_array().into_iter().flatten()).filter_map(|p| p[0].as_str()).collect();
    names.sort_unstable();
    names.dedup();
    let mut changed: Vec<(String, Mean)> = names.into_iter().map(|name| (name.to_string(), Mean::new(&pairs.iter().map(|[a, b]| ms(b, name) - ms(a, name)).collect::<Vec<_>>()))).filter(|(_, mean)| mean.proven() && mean.of.abs() >= PASS).collect();
    changed.sort_by(|a, b| b.1.of.abs().total_cmp(&a.1.of.abs()));
    changed
}

/// How two pictures differ: how many pixels, and the most that a channel
/// does, of 255.
fn differ(kept: &Path, now: &Path) -> Result<(usize, u8), String> {
    let read = |path: &Path| {
        let at = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let mut reader = png::Decoder::new(BufReader::new(std::fs::File::open(path).map_err(|e| at(&e))?)).read_info().map_err(|e| at(&e))?;
        let mut pixels = vec![0; reader.output_buffer_size().ok_or_else(|| at(&"too large"))?];
        reader.next_frame(&mut pixels).map_err(|e| at(&e))?;
        Ok::<_, String>(pixels)
    };
    let (a, b) = (read(kept)?, read(now)?);
    if a.len() != b.len() {
        return Err("the pictures have different sizes".into());
    }
    let most = |(a, b): (&[u8], &[u8])| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    let each: Vec<u8> = a.chunks_exact(4).zip(b.chunks_exact(4)).map(most).filter(|d| *d > 0).collect();
    Ok((each.len(), each.into_iter().max().unwrap_or(0)))
}

/// Draws each view with both versions, and tells if the pictures are the same.
fn pictures(sides: &mut [Side; 2], dir: &Path, views: &[View], told: &mut [Value]) -> Result<(), String> {
    for (view, name) in views.iter().zip(crate::names(views)?) {
        let files = ["kept", "now"].map(|side| dir.join(format!("{name}.{side}.png")));
        for (side, file) in sides.iter_mut().zip(&files) {
            side.ask(&json!({"query": view.query, "picture": file}))?;
        }
        sides.iter_mut().try_for_each(|side| side.answer().map(drop))?;
        let (pixels, most) = differ(&files[0], &files[1])?;
        match pixels {
            0 => eprintln!("time_cells: {name}.kept.png and {name}.now.png are the same"),
            _ => eprintln!("time_cells: {name}.kept.png and {name}.now.png differ in {pixels} pixels, by {most} of 255 or less"),
        }
        if let Some(told) = told.iter_mut().find(|told| told["query"] == view.query.as_str()) {
            told["picture"] = json!({"pixels": pixels, "most": most});
        }
    }
    Ok(())
}

/// Flies each view `turns` times with each version, prints how much more time
/// the version of now takes, and gives it for the file.
pub fn run(machine: &Machine, kept: &Path, turns: u32, views: &[View], dir: Option<&Path>) -> Result<Value, String> {
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut sides = [Side::start("kept", &kept.join("time_cells"), machine, Some(kept))?, Side::start("now", &own, machine, None)?];
    let (mut told, mut frame, mut gpu, mut name) = (Vec::new(), Vec::new(), Vec::new(), Value::Null);
    for View { query, about, .. } in views {
        let flight = json!({"query": query, "frames": FRAMES});
        // Both load at the same time. The first flight does not count.
        let first = ask_both(&mut sides, &flight)?;
        name = first[0]["gpu"].clone();
        // Both at a time take twice as long, so the second one is alone.
        sides[0].ask(&flight)?;
        let slow = sides[0].answer()?["frame_ms"].as_f64().unwrap_or(0.0);
        let flight = json!({"query": query, "frames": frames(slow)});
        let mut pairs: Vec<Pair> = Vec::new();
        for turn in 0..turns {
            pairs.push(ask_in_turn(&mut sides, &flight, turn as usize)?);
        }
        let good: Vec<&Pair> = pairs.iter().filter(|pair| alike(pair)).collect();
        if good.len() < 3 {
            return Err(format!("{about}: only {} of {turns} turns had the same clocks, MHz: use more turns. All: {}", good.len(), pairs.iter().map(|[a, b]| format!("{} {}", a["clocks"], b["clocks"])).collect::<Vec<_>>().join(", ")));
        }
        let changes = [change(&good, "frame_ms"), change(&good, "gpu_ms")];
        eprintln!("time_cells: {about}, {} of {turns} turns", good.len());
        for (what, key, change) in [("frame", "frame_ms", changes[0]), ("GPU", "gpu_ms", changes[1])] {
            eprintln!("  {what:5} {:.2} ms, now {:.2} ms: {}", time(&good, 0, key), time(&good, 1, key), change.percent());
        }
        let passes = passes(&good);
        for (name, ms) in &passes {
            eprintln!("  {name} {:+.2} ms ± {:.2} ms", ms.of, ms.within);
        }
        let mean = |mean: Mean| json!([mean.of, mean.within]);
        let mut view = about.clone();
        view["query"] = json!(query);
        view["frame"] = mean(changes[0]);
        view["gpu"] = mean(changes[1]);
        view["passes"] = passes.iter().map(|(name, ms)| json!([name, ms.of, ms.within])).collect();
        view["turns"] = json!(pairs);
        told.push(view);
        frame.push(changes[0]);
        gpu.push(changes[1]);
    }
    if views.len() > 1 {
        eprintln!("time_cells: the mean of {} views\n  frame {}\n  GPU   {}", views.len(), Mean::all(&frame).percent(), Mean::all(&gpu).percent());
    }
    if let Some(dir) = dir {
        pictures(&mut sides, dir, views, &mut told)?;
    }
    Ok(json!({"gpu": name, "size": [machine.size.0, machine.size.1], "views": told}))
}

/// How far apart two pairs are, as a part: the version that differs more.
fn apart(a: &Pair, b: &Pair) -> f64 {
    let ms = |v: &Value| v["frame_ms"].as_f64().unwrap_or(f64::NAN);
    a.iter().zip(b).map(|(a, b)| (ms(a) / ms(b)).ln().abs()).fold(0.0, f64::max)
}

/// The two pairs that are the nearest, and how near.
fn nearest<'a>(pairs: &[&'a Pair]) -> Option<(&'a Pair, &'a Pair, f64)> {
    let two = (0..pairs.len()).flat_map(|b| (0..b).map(move |a| (a, b)));
    two.map(|(a, b)| (pairs[a], pairs[b], apart(pairs[a], pairs[b]))).min_by(|x, y| x.2.total_cmp(&y.2))
}

/// The times of two flights of one version as one.
fn joined(a: &Value, b: &Value) -> Value {
    let half = |a: &Value, b: &Value| json!(crate::round((a.as_f64().unwrap_or(0.0) + b.as_f64().unwrap_or(0.0)) / 2.0));
    let pass = |of: &Value, name: &Value| of["passes"].as_array().into_iter().flatten().find(|p| p[0] == *name).map_or(json!(0.0), |p| p[1].clone());
    let only = |name: &Value| !a["passes"].as_array().into_iter().flatten().any(|p| p[0] == *name);
    let names = a["passes"].as_array().into_iter().flatten().chain(b["passes"].as_array().into_iter().flatten().filter(|p| only(&p[0]))).map(|p| &p[0]);
    let passes: Vec<Value> = names.map(|name| json!([name, half(&pass(a, name), &pass(b, name))])).collect();
    json!({"frame_ms": half(&a["frame_ms"], &b["frame_ms"]), "cpu_ms": half(&a["cpu_ms"], &b["cpu_ms"]), "gpu_ms": half(&a["gpu_ms"], &b["gpu_ms"]), "passes": passes, "draws": a["draws"]})
}

/// Makes the site of main in `to`, of links: the files in `main`, which are
/// those that main has different, and the others of the site.
fn site_of_main(site: &Path, main: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(main)? {
        let entry = entry?;
        let (from, link) = (entry.path(), to.join(entry.file_name()));
        if !from.is_dir() {
            std::os::unix::fs::symlink(from, link)?;
        } else if site.join(entry.file_name()).is_dir() {
            site_of_main(&site.join(entry.file_name()), &from, &link)?;
        } else {
            std::os::unix::fs::symlink(from, link)?;
        }
    }
    for entry in std::fs::read_dir(site)? {
        let entry = entry?;
        if !main.join(entry.file_name()).exists() {
            std::os::unix::fs::symlink(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// A directory that is removed at the end.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Times each view with main and with the change in turn, and gives the GPU
/// and the times of the change. `main` of each has those of main. The
/// directory has main's `time_cells`, and the files of its site that differ.
pub fn map(machine: &Machine, main: &Path, views: &[View]) -> Result<(Value, Vec<Value>), String> {
    let full = |path: &Path| std::path::absolute(path).map_err(|e| format!("{}: {e}", path.display()));
    let (main, site) = (full(main)?, full(&machine.site)?);
    let of_main = Temporary(std::env::temp_dir().join(format!("ezfs-main-{}", std::process::id())));
    site_of_main(&site, &main, &of_main.0).map_err(|e| format!("the site of main: {e}"))?;
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    let machine_of_main = Machine { site: of_main.0.clone(), tars: machine.tars.clone(), ..*machine };
    let mut sides = [Side::start("main", &main.join("time_cells"), &machine_of_main, None)?, Side::start("now", &own, machine, None)?];
    let (mut timed, mut gpu) = (Vec::new(), Value::Null);
    for View { query, about, cell } in views {
        // Both load at the same time. This flight does not count.
        gpu = ask_both(&mut sides, &json!({"query": query, "frames": FRAMES}))?[1]["gpu"].clone();
        let mut pairs: Vec<Pair> = Vec::new();
        let (first, second) = loop {
            let slow = pairs.last().map_or(0.0, |pair| time(&[pair], 0, "frame_ms").max(time(&[pair], 1, "frame_ms")));
            let flight = json!({"query": query, "frames": frames(slow)});
            pairs.push(ask_in_turn(&mut sides, &flight, pairs.len())?);
            let good: Vec<&Pair> = pairs.iter().filter(|pair| alike(pair)).collect();
            if let Some((a, b, _)) = nearest(&good).filter(|near| near.2 <= crate::NEAR) {
                break (a.clone(), b.clone());
            }
            if pairs.len() == PAIRS {
                eprintln!("time_cells: {about} was disturbed: {PAIRS} pairs of flights");
                let (a, b, _) = nearest(&pairs.iter().collect::<Vec<_>>()).ok_or("no two pairs")?;
                break (a.clone(), b.clone());
            }
        };
        let [of_main, mut view] = [0, 1].map(|side| joined(&first[side], &second[side]));
        eprintln!("time_cells: {about} {} ms, now {} ms (GPU {} ms, now {} ms), {} pairs", of_main["frame_ms"], view["frame_ms"], of_main["gpu_ms"], view["gpu_ms"], pairs.len());
        view["main"] = of_main;
        view["query"] = json!(query);
        for (key, value) in about.as_object().into_iter().flatten() {
            view[key] = value.clone();
        }
        if let Some(((x, y), level)) = cell {
            sides[1].ask(&json!({"water": [level, x, y]}))?;
            view["water"] = sides[1].answer()?["water"].clone();
        }
        timed.push(view);
    }
    Ok((gpu, timed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flight(gpu: f64, clocks: [u32; 2]) -> Value {
        json!({"frame_ms": gpu + 1.0, "gpu_ms": gpu, "passes": [["sky", 1.0], ["scene", gpu - 1.0]], "clocks": clocks})
    }

    #[test]
    fn a_difference_is_told_from_the_noise() {
        let noise = [0.01, -0.02, 0.0, 0.03, -0.01, 0.01, -0.02, 0.0];
        let pairs: Vec<Pair> = noise.iter().map(|n| [flight(10.0, [1040, 600]), flight(9.0 + n, [1040, 600])]).collect();
        let pairs: Vec<&Pair> = pairs.iter().collect();
        let gpu = change(&pairs, "gpu_ms");
        assert!((gpu.of + 0.1).abs() < 1e-9 && gpu.proven() && gpu.within < 0.002, "{gpu:?}");
        assert_eq!(passes(&pairs).iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["scene"]);
        assert_eq!((time(&pairs, 0, "gpu_ms"), gpu.percent().starts_with("-10.00 % ± 0.1")), (10.0, true));
        // The same version two times.
        let same = Mean::new(&noise);
        assert!(!same.proven() && same.percent().ends_with("not proven"));
        assert!(Mean::all(&[same, same]).within < same.within);
        // Student's t for 7 degrees of freedom is 2.365.
        assert!((Mean::new(&[1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0]).within - 2.365 * (8.0f64 / 7.0).sqrt() / 8.0f64.sqrt()).abs() < 0.01);
    }

    #[test]
    fn the_nearest_pairs_are_one_time() {
        let pair = |a: f64, b: f64| [flight(a, [1040, 600]), flight(b, [1040, 600])];
        // Something disturbed the second flight of the change.
        let pairs = [pair(10.0, 9.0), pair(10.0, 14.0), pair(10.2, 9.0)];
        let (a, b, near) = nearest(&pairs.iter().collect::<Vec<_>>()).unwrap();
        assert!(near < 0.03);
        assert_eq!([0, 1].map(|side| joined(&a[side], &b[side])["gpu_ms"].clone()), [json!(10.1), json!(9.0)]);
        assert_eq!(joined(&a[0], &b[0])["passes"], json!([["sky", 1.0], ["scene", 9.1]]));
        assert!(nearest(&[&pairs[0]]).is_none());
    }

    #[test]
    fn the_site_of_main_has_its_own_files_and_the_others() {
        let dir = Temporary(std::env::temp_dir().join(format!("ezfs-site-of-main-test-{}", std::process::id())));
        let write = |path: &str| {
            let file = dir.0.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, path).unwrap();
        };
        ["now/a/same", "now/a/other", "now/b/same", "main/a/other", "main/a/old", "main/c/old", "main/time_cells"].into_iter().for_each(write);
        let to = dir.0.join("to");
        site_of_main(&dir.0.join("now"), &dir.0.join("main"), &to).unwrap();
        let read = |path: &str| std::fs::read_to_string(to.join(path)).unwrap();
        assert_eq!(["a/same", "a/other", "a/old", "b/same", "c/old"].map(read), ["now/a/same", "main/a/other", "main/a/old", "now/b/same", "main/c/old"]);
    }

    #[test]
    fn a_slow_view_has_fewer_frames() {
        assert_eq!([10.0, 26.0, 30.0].map(frames), [8, 8, 4]);
    }

    #[test]
    fn pictures_are_the_same_or_differ() {
        let dir = std::env::temp_dir().join(format!("ezfs-turns-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let picture = |name: &str, green: u8| {
            let path = dir.join(name);
            crate::picture::write(&path, (2, 1, vec![9, 9, 9, 255, 9, green, 9, 255])).unwrap();
            path
        };
        let kept = picture("kept.png", 9);
        assert_eq!(differ(&kept, &picture("same.png", 9)), Ok((0, 0)));
        assert_eq!(differ(&kept, &picture("other.png", 14)), Ok((1, 5)));
        assert!(differ(&kept, &dir.join("none.png")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_pair_has_the_same_clocks() {
        assert_eq!(level("0: 200Mhz \n1: 1040Mhz *\n2: 1600Mhz \n"), Some(1040));
        assert_eq!(level("0: 200Mhz \n"), None);
        assert!(alike(&[flight(1.0, [1040, 600]), flight(1.0, [1103, 600])]));
        assert!(!alike(&[flight(1.0, [1040, 600]), flight(1.0, [1040, 800])]));
        assert!(!alike(&[flight(1.0, [1040, 600]), flight(1.0, [1600, 600])]));
        // A machine that does not say its clocks.
        assert!(alike(&[json!({"clocks": [null, null]}), json!({"clocks": [null, null]})]));
    }
}
