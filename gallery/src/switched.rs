//! A timing switch against the scene without it, at the scoreboard's
//! views (`gallery::switched` in defs.bzl, README "Timing switches"):
//! how the picture differs, and what each pass and draw of the scene
//! shaded with it and without.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use clap::Parser;

/// Prints, for each view, how the picture with the switch differs from
/// the one without, pixel by pixel, and the fragments each draw of the
/// scene's passes shaded, the operations they ran and the texels they
/// read, with and without; and writes each view's two pictures side by
/// side and their difference, magnified, into `--out`. Run with `bazel
/// run //gallery:switched_<switch>`.
#[derive(Parser)]
struct Cli {
    /// The switch, as `gallery/BUILD.bazel` names it: its pictures are
    /// under `switched/<switch>/`, those without under `switched/off/`.
    #[arg(long)]
    switch: String,

    /// What to set it against: `off` unless given, or another drawing of
    /// the views (`control`, the default said again) when the drawing
    /// itself is not the same twice. Its files must be among `files`.
    #[arg(long, default_value = "off")]
    against: String,

    /// The directory to write the pictures into. Created if need be.
    #[arg(long)]
    out: Option<PathBuf>,

    /// The pictures and counts drawn, with the switch and without.
    files: Vec<PathBuf>,
}

/// A view as drawn one way.
struct Drawn {
    png: Vec<u8>,
    counts: perf::Counts,
}

fn drawn(files: &[PathBuf], way: &str) -> io::Result<BTreeMap<String, Drawn>> {
    let mut views = BTreeMap::new();
    for png in files.iter().filter(|f| f.extension().is_some_and(|e| e == "png") && f.parent().and_then(Path::file_name).is_some_and(|d| d == way)) {
        let view = png.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let counts = png.with_file_name(format!("{view}.counts.json"));
        // As the draw writes them: the counts, and what drew them.
        let file: serde_json::Value = serde_json::from_slice(&fs::read(&counts)?).map_err(io::Error::other)?;
        let counts: perf::Counts = serde_json::from_value(file["counts"].clone()).map_err(io::Error::other)?;
        views.insert(view, Drawn { png: fs::read(png)?, counts });
    }
    Ok(views)
}

/// How two pictures differ, every channel's every level counted.
struct Levels {
    differing: usize,
    pixels: usize,
    most: u8,
    /// The mean of the largest channel difference of each pixel, over
    /// the picture and over the pixels that differ.
    mean: f64,
    mean_differing: f64,
    /// Where they differ: the box around every differing pixel, left,
    /// top, right, bottom, inclusive.
    within: Option<[usize; 4]>,
    /// The difference, magnified 16 times, as a PNG file.
    picture: Vec<u8>,
}

fn levels(a: &[u8], b: &[u8]) -> Result<Levels, String> {
    let (width, a) = gallery::pixels(a)?;
    let (width_b, b) = gallery::pixels(b)?;
    if width != width_b || a.len() != b.len() {
        return Err("the pictures differ in size".into());
    }
    let mut out = Levels { differing: 0, pixels: a.len(), most: 0, mean: 0.0, mean_differing: 0.0, within: None, picture: Vec::new() };
    let mut sum = 0u64;
    let mut rgb = Vec::with_capacity(a.len() * 3);
    for (k, (p, q)) in a.iter().zip(&b).enumerate() {
        let d = [0, 1, 2].map(|c| p[c].abs_diff(q[c]));
        let largest = d.into_iter().max().unwrap_or(0);
        rgb.extend(d.map(|v| v.saturating_mul(16)));
        if largest == 0 {
            continue;
        }
        out.differing += 1;
        out.most = out.most.max(largest);
        sum += largest as u64;
        let (x, y) = (k % width, k / width);
        out.within = Some(out.within.map_or([x, y, x, y], |[l, t, r, b]| [l.min(x), t.min(y), r.max(x), b.max(y)]));
    }
    out.mean = sum as f64 / out.pixels.max(1) as f64;
    out.mean_differing = sum as f64 / out.differing.max(1) as f64;
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width as u32, (a.len() / width) as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    out.picture = file;
    Ok(out)
}

/// What a draw of the scene's passes shaded: fragments, the operations
/// they ran, the texels they read. None where it was not counted.
fn shaded(counts: &perf::Counts, draw: &perf::Draw) -> Option<(f64, f64, f64)> {
    let pass = counts.passes.iter().find(|p| p.name == draw.pass)?;
    let fragments = draw.coverage? * pass.pixels as f64 * pass.samples as f64;
    Some((fragments, fragments * draw.work.unwrap_or(draw.operations as f64), fragments * draw.texture_reads as f64))
}

/// The scene's passes, whose draws are counted.
const SCENE_PASSES: [&str; 5] = ["scene", "scene solid", "scene thin", "scene dark", "scene lights"];

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let off = drawn(&cli.files, &cli.against)?;
    let on = drawn(&cli.files, &cli.switch)?;
    let out = match &cli.out {
        Some(out) => {
            // `bazel run` starts a program among its runfiles; a relative
            // directory is meant from where the command was typed.
            let out = env::var_os("BUILD_WORKING_DIRECTORY").map_or_else(|| out.clone(), |d| PathBuf::from(d).join(out));
            fs::create_dir_all(&out)?;
            Some(out)
        }
        None => None,
    };
    for (view, without) in &off {
        let Some(with) = on.get(view) else {
            println!("{view}: not drawn with {}", cli.switch);
            continue;
        };
        println!("{view}, {} against {}:", cli.switch, cli.against);
        // As the gallery's tests measure it (`gallery::difference`).
        match gallery::difference(&without.png, &with.png) {
            Ok(d) => println!("  as the gallery measures: {d}"),
            Err(e) => println!("  as the gallery measures: {e}"),
        }
        match levels(&without.png, &with.png) {
            Ok(d) if d.differing == 0 => println!("  the picture: the same, to the byte"),
            Ok(d) => {
                let [l, t, r, b] = d.within.unwrap_or_default();
                println!(
                    "  the picture: {} of {} pixels differ ({:.4}%), by {} levels at most, {:.4} on average over the picture, {:.2} over those that differ; within x {l} to {r}, y {t} to {b}",
                    d.differing,
                    d.pixels,
                    100.0 * d.differing as f64 / d.pixels as f64,
                    d.most,
                    d.mean,
                    d.mean_differing
                );
                if let Some(out) = &out {
                    let both = gallery::side_by_side(&without.png, &with.png).map_err(io::Error::other)?;
                    for (name, file) in [(format!("{view}.{}.png", cli.switch), both), (format!("{view}.{}.difference.png", cli.switch), d.picture)] {
                        let path = out.join(name);
                        fs::write(&path, file)?;
                        println!("  {}", path.display());
                    }
                }
            }
            Err(e) => println!("  the picture: {e}"),
        }
        // Each draw of the scene's passes, off then on, by pass and name.
        let mut rows: BTreeMap<(usize, String, String), [Option<(f64, f64, f64)>; 2]> = BTreeMap::new();
        for (k, counts) in [&without.counts, &with.counts].into_iter().enumerate() {
            for draw in counts.draws.iter().filter(|d| SCENE_PASSES.contains(&d.pass.as_str())) {
                let order = SCENE_PASSES.iter().position(|p| *p == draw.pass).unwrap_or(0);
                rows.entry((order, draw.pass.clone(), draw.name.clone())).or_default()[k] = shaded(counts, draw);
            }
        }
        println!("  {:<14} {:<22} {:>24} {:>24} {:>24}", "pass", "draw", "fragments, k", "operations, M", "texels read, M");
        let mut totals = [[0.0; 3]; 2];
        for ((_, pass, name), ways) in &rows {
            if ways.iter().all(|w| w.is_none_or(|(f, _, _)| f == 0.0)) {
                continue;
            }
            let cell = |i: usize, scale: f64| {
                let [a, b] = ways.map(|w| w.map(|v| [v.0, v.1, v.2][i] / scale));
                match (a, b) {
                    (Some(a), Some(b)) if a * scale < 1.0 => format!("{a:.0} → {b:.0} (none before)"),
                    (Some(a), Some(b)) => format!("{a:.0} → {b:.0} ({:+.1}%)", 100.0 * (b - a) / a),
                    (Some(a), None) => format!("{a:.0} → none"),
                    (None, Some(b)) => format!("none → {b:.0}"),
                    (None, None) => String::new(),
                }
            };
            println!("  {pass:<14} {name:<22} {:>24} {:>24} {:>24}", cell(0, 1e3), cell(1, 1e6), cell(2, 1e6));
            for (k, way) in ways.iter().enumerate() {
                if let Some((f, o, t)) = way {
                    totals[k][0] += f;
                    totals[k][1] += o;
                    totals[k][2] += t;
                }
            }
        }
        let [a, b] = totals;
        println!(
            "  {:<37} {:>24} {:>24} {:>24}",
            "all",
            format!("{:.0} → {:.0} ({:+.1}%)", a[0] / 1e3, b[0] / 1e3, 100.0 * (b[0] - a[0]) / a[0].max(1e-9)),
            format!("{:.0} → {:.0} ({:+.1}%)", a[1] / 1e6, b[1] / 1e6, 100.0 * (b[1] - a[1]) / a[1].max(1e-9)),
            format!("{:.0} → {:.0} ({:+.1}%)", a[2] / 1e6, b[2] / 1e6, 100.0 * (b[2] - a[2]) / a[2].max(1e-9))
        );
        let triangles = |c: &perf::Counts| c.passes.iter().map(|p| p.triangles).sum::<u64>();
        let calls = |c: &perf::Counts| c.passes.iter().map(|p| p.draw_calls).sum::<u32>();
        let written = |c: &perf::Counts| c.passes.iter().map(|p| p.bytes_written).sum::<u64>();
        println!(
            "  the frame: {} → {} draw calls, {} → {} triangles, {:.1} → {:.1} MB of targets written, {} → {} MiB",
            calls(&without.counts),
            calls(&with.counts),
            triangles(&without.counts),
            triangles(&with.counts),
            written(&without.counts) as f64 / 1e6,
            written(&with.counts) as f64 / 1e6,
            without.counts.memory_mib,
            with.counts.memory_mib
        );
    }
    Ok(())
}
