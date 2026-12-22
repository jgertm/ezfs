//! Two versions of the simulator that fly the same views in turn: how much a
//! change to a shader or to the code gains, with less noise than two builds
//! that each time one version (README.md, "Before and after in one build").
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
        sides.iter_mut().try_for_each(|side| side.ask(&flight))?;
        let first = sides.iter_mut().map(Side::answer).collect::<Result<Vec<_>, _>>()?;
        name = first[0]["gpu"].clone();
        // Both at a time take twice as long, so the second one is alone.
        sides[0].ask(&flight)?;
        let slow = sides[0].answer()?["frame_ms"].as_f64().unwrap_or(0.0);
        let flight = json!({"query": query, "frames": frames(slow)});
        let mut pairs: Vec<Pair> = Vec::new();
        for turn in 0..turns {
            let mut pair = Pair::default();
            // Each is the first in every second turn.
            for n in [turn as usize % 2, (turn as usize + 1) % 2] {
                sides[n].ask(&flight)?;
                pair[n] = sides[n].answer()?;
            }
            pairs.push(pair);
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
