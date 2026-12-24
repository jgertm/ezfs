//! Compares the files that a comparison makes for a change with those it
//! makes on main, and writes the reports that people read (README.md).
//!
//! Each kind of file has its own way to show a change: a picture has main
//! and the change as the reader chooses (`MODES`), a model the same in 3D
//! with the names of its parts that changed, a flight its videos in step and
//! its frame times (flight.rs), a heat map its colours and where they
//! changed (heatmap.rs), an aircraft's sound both to hear in turn
//! (//sound:page), JSON a table of the values that changed, text its lines,
//! and any other file its size and checksum. A picture that changed by less
//! than a person can see (visible.rs) is only counted.

mod flight;
mod heatmap;
mod visible;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{fs, io};

use base64::Engine;
use clap::Parser;
use serde_json::{Value, json};
use sha2::Digest;

/// The most a page of a report may hold, bytes. GitHub refuses an
/// artifact of 20 MB and takes one of 15.5 MB (measured 2026-12-22; its
/// documents name no limit).
const PAGE: usize = 15_000_000;

/// The most rows or lines that a file's changes may take.
const ROWS: usize = 500;

#[derive(Parser, Debug)]
#[command(about = "Compares the files of a comparison with those of main, and writes its report")]
struct Cli {
    /// A file or directory of main, as <name>=<path>
    #[arg(long, value_parser = named)]
    before: Vec<(String, PathBuf)>,

    /// A file or directory of the change, as <name>=<path>
    #[arg(long, value_parser = named)]
    after: Vec<(String, PathBuf)>,

    /// The JSON file to write: the files that changed with how much, the
    /// names of those that are new or removed, the pictures whose change is
    /// not visible, how many are the same, and the pages, HTML
    #[arg(long)]
    out: PathBuf,
}

fn named(text: &str) -> Result<(String, PathBuf), String> {
    let (name, path) = text.split_once('=').ok_or("not <name>=<path>")?;
    Ok((name.into(), path.into()))
}

type Files = BTreeMap<String, Vec<u8>>;

/// The files by name, those of a directory under its name.
fn read(named: &[(String, PathBuf)]) -> io::Result<Files> {
    fn walk(name: String, path: &Path, files: &mut Files) -> io::Result<()> {
        if path.is_dir() {
            for entry in fs::read_dir(path)? {
                let entry = entry?;
                walk(format!("{name}/{}", entry.file_name().to_string_lossy()), &entry.path(), files)?;
            }
        } else {
            files.insert(name, fs::read(path)?);
        }
        Ok(())
    }
    let mut files = Files::new();
    for (name, path) in named {
        walk(name.clone(), path, &mut files).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    }
    Ok(files)
}

/// How much a file changed, each from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Amount {
    /// The part of its pixels, values or lines that changed.
    part: f64,
    /// How far the pixels are from those of main on average: 1 is from
    /// black to white. Unlike `part` it tells a faint change of the whole
    /// sky from a new building. For other files, `part`.
    difference: f64,
}

impl Amount {
    const FULL: Amount = Amount { part: 1.0, difference: 1.0 };

    /// `changed` of `all` values or lines.
    fn of(changed: usize, all: usize) -> Amount {
        let part = changed as f64 / all.max(1) as f64;
        Amount { part, difference: part }
    }
}

/// What became of a file, with what the report shows of it.
#[derive(Debug, PartialEq)]
enum Outcome {
    Same,
    /// `flight` has the frame rates of a flight or a heat map, for the comment.
    Changed { amount: Amount, html: String, flight: Option<Value> },
    /// A picture that changed by less than a person can see. `color` is the
    /// largest change of a pixel, ΔE*ab.
    NotVisible { amount: Amount, color: f64 },
    New { html: String },
    Removed { html: String },
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A PNG as an image of the page, its pixels unchanged: as lossless WebP,
/// which is smaller.
fn image(class: &str, png: &[u8]) -> Result<String, String> {
    let (width, pixels) = gallery::pixels(png)?;
    let mut webp = Vec::new();
    image_webp::WebPEncoder::new(&mut webp)
        .encode(pixels.as_flattened(), width as u32, (pixels.len() / width) as u32, image_webp::ColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(format!(r#"<img class="{class}" src="data:image/webp;base64,{}">"#, base64::engine::general_purpose::STANDARD.encode(webp)))
}

/// Every value in `value` by its path.
fn leaves(path: String, value: &Value, out: &mut BTreeMap<String, String>) {
    match value {
        Value::Object(map) if !map.is_empty() => map.iter().for_each(|(k, v)| leaves(format!("{path}/{k}"), v, out)),
        Value::Array(list) if !list.is_empty() => list.iter().enumerate().for_each(|(n, v)| leaves(format!("{path}/{n}"), v, out)),
        _ => {
            out.insert(path, value.to_string());
        }
    }
}

/// `rows` in a tag, at most `ROWS` of them.
fn limited(open: &str, rows: &[String], close: &str) -> String {
    let more = rows.len().saturating_sub(ROWS);
    let note = if more > 0 { format!("<p>{more} more are not shown.</p>") } else { String::new() };
    format!("{open}{}{close}{note}", rows[..rows.len() - more].concat())
}

/// How many values differ, of how many, and a table of them, or none if
/// the values are equal.
fn json_changes(before: &Value, after: &Value) -> Option<(usize, usize, String)> {
    let [a, b] = [before, after].map(|value| {
        let mut out = BTreeMap::new();
        leaves(String::new(), value, &mut out);
        out
    });
    let paths: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    let cell = |v: Option<&String>| v.map_or("<i>none</i>".into(), |v| escape(v));
    let all = paths.len();
    let rows: Vec<String> = paths
        .into_iter()
        .filter(|path| a.get(*path) != b.get(*path))
        .map(|path| format!("<tr><td>{}</td><td>{}</td><td>{}</td></tr>", escape(path), cell(a.get(path)), cell(b.get(path))))
        .collect();
    (!rows.is_empty()).then(|| (rows.len(), all, limited("<table><tr><th>Value</th><th>main</th><th>This change</th></tr>", &rows, "</table>")))
}

/// The parts of a model, a binary glTF file: what each node is by its
/// name, with its materials and the vertices of its mesh in full, and what
/// else the file says. The numbers by which the file refers to itself are
/// left out: a new part moves them all.
fn parts(glb: &[u8]) -> Result<BTreeMap<String, Value>, String> {
    let word = |at: usize| glb.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).ok_or("ends early");
    if glb.get(..4) != Some(b"glTF") {
        return Err("not a binary glTF file".into());
    }
    let json_end = 20 + word(12)?;
    let mut file: Value = serde_json::from_slice(glb.get(20..json_end).ok_or("ends early")?).map_err(|e| e.to_string())?;
    let data = glb.get(json_end + 8..).unwrap_or_default();
    let mut take = |key: &str| file.as_object_mut().and_then(|f| f.remove(key)).unwrap_or_default();
    let [nodes, meshes, materials, accessors, views, _] = ["nodes", "meshes", "materials", "accessors", "bufferViews", "buffers"].map(&mut take);
    let accessor = |n: &Value| {
        let mut accessor = accessors[n.as_u64()? as usize].clone();
        let view = &views[accessor.as_object_mut()?.remove("bufferView")?.as_u64()? as usize];
        let start = view["byteOffset"].as_u64().unwrap_or(0) as usize;
        accessor["data"] = size_and_checksum(data.get(start..start + view["byteLength"].as_u64()? as usize)?).into();
        Some(accessor)
    };
    let name = |n: &Value| n.as_u64().map(|n| nodes[n as usize]["name"].as_str().map_or(format!("node {n}"), String::from));
    let mut parts = BTreeMap::new();
    for (n, node) in nodes.as_array().into_iter().flatten().enumerate() {
        let mut part = node.clone();
        for child in part["children"].as_array_mut().into_iter().flatten() {
            *child = json!(name(child));
        }
        if let Some(mesh) = node["mesh"].as_u64() {
            let mut mesh = meshes[mesh as usize].clone();
            for primitive in mesh["primitives"].as_array_mut().into_iter().flatten() {
                for attribute in primitive["attributes"].as_object_mut().into_iter().flat_map(|a| a.values_mut()) {
                    *attribute = json!(accessor(attribute).ok_or("an attribute without data")?);
                }
                if let Some(indices) = primitive.get("indices") {
                    primitive["indices"] = json!(accessor(indices).ok_or("indices without data")?);
                }
                if let Some(material) = primitive["material"].as_u64() {
                    primitive["material"] = materials[material as usize].clone();
                }
            }
            part["mesh"] = mesh;
        }
        parts.insert(name(&json!(n)).unwrap(), part);
    }
    // The program that wrote it is not of the model.
    take("asset");
    for scene in file["scenes"].as_array_mut().into_iter().flatten() {
        let mut roots: Vec<_> = scene["nodes"].as_array().into_iter().flatten().filter_map(name).collect();
        roots.sort();
        scene["nodes"] = json!(roots);
    }
    parts.insert("(the scene)".into(), file);
    Ok(parts)
}

/// What a model costs to draw, from its `parts`: its triangles, vertices
/// and draws, and the triangles of each part with a mesh.
fn cost(parts: &BTreeMap<String, Value>) -> ([u64; 3], BTreeMap<&str, u64>) {
    let mut total = [0; 3];
    let mut each = BTreeMap::new();
    for (name, part) in parts {
        let Some(primitives) = part["mesh"]["primitives"].as_array() else { continue };
        let mut triangles = 0;
        for primitive in primitives {
            let vertices = primitive["attributes"]["POSITION"]["count"].as_u64().unwrap_or(0);
            triangles += primitive["indices"]["count"].as_u64().unwrap_or(vertices) / 3;
            total[1] += vertices;
            total[2] += 1;
        }
        total[0] += triangles;
        each.insert(name.as_str(), triangles);
    }
    (total, each)
}

/// A table of what two models cost to draw: the whole, and each part whose
/// triangles changed, the largest change first.
fn costs(a: &BTreeMap<String, Value>, b: &BTreeMap<String, Value>, bytes: [usize; 2]) -> String {
    let ((total_a, each_a), (total_b, each_b)) = (cost(a), cost(b));
    let row = |name: &str, a: u64, b: u64| {
        let change = if a == 0 { "new".into() } else { format!("{:+.1} %", (b as f64 / a as f64 - 1.0) * 100.0) };
        format!(r#"<tr><td>{}</td><td class="number">{a}</td><td class="number">{b}</td><td class="number">{change}</td></tr>"#, escape(name))
    };
    let mut rows: Vec<String> = ["Triangles", "Vertices", "Draws"].iter().enumerate().map(|(n, name)| row(name, total_a[n], total_b[n])).collect();
    rows.push(row("Bytes", bytes[0] as u64, bytes[1] as u64));
    let mut parts: Vec<(&str, u64, u64)> = each_a
        .keys()
        .chain(each_b.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|name| (*name, each_a.get(name).copied().unwrap_or(0), each_b.get(name).copied().unwrap_or(0)))
        .filter(|(_, a, b)| a != b)
        .collect();
    parts.sort_by_key(|(_, a, b)| std::cmp::Reverse(a.abs_diff(*b)));
    rows.extend(parts.iter().map(|(name, a, b)| row(&format!("Triangles of {name}"), *a, *b)));
    limited(r#"<table><tr><th></th><th class="number">main</th><th class="number">This change</th><th class="number">Difference</th></tr>"#, &rows, "</table>")
}

/// How many lines differ, of how many, and these lines with three around
/// each.
fn text_changes(before: &str, after: &str) -> (usize, usize, String) {
    let diff = similar::TextDiff::from_lines(before, after);
    let line = |change: similar::Change<&str>| {
        let (sign, class) = match change.tag() {
            similar::ChangeTag::Delete => ('-', "gone"),
            similar::ChangeTag::Insert => ('+', "come"),
            similar::ChangeTag::Equal => (' ', "kept"),
        };
        format!(r#"<span class="{class}">{sign}{}</span>{}"#, escape(change.value().trim_end_matches('\n')), '\n')
    };
    let groups = diff.grouped_ops(3);
    let changed = diff.iter_all_changes().filter(|c| c.tag() != similar::ChangeTag::Equal).count();
    let all = diff.iter_all_changes().count();
    let rows: Vec<String> = groups
        .iter()
        .enumerate()
        .flat_map(|(n, ops)| (n > 0).then(|| "⋯\n".to_string()).into_iter().chain(ops.iter().flat_map(|op| diff.iter_changes(op)).map(line)).collect::<Vec<_>>())
        .collect();
    (changed, all, limited("<pre>", &rows, "</pre>"))
}

fn text(file: &[u8]) -> Option<&str> {
    std::str::from_utf8(file).ok().filter(|t| !t.contains('\0'))
}

fn size_and_checksum(file: &[u8]) -> String {
    format!("{} bytes, SHA-256 {}", file.len(), sha2::Sha256::digest(file).iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    }))
}

/// A file that only one side has, in full.
fn whole(name: &str, file: &[u8]) -> Result<String, String> {
    Ok(if name.ends_with(".png") {
        image("whole", file)?
    } else if name.ends_with(heatmap::NAME) {
        heatmap::whole(file)?
    } else if name.ends_with(".glb") {
        models(&[("", file)])
    } else if name.ends_with(page::SUFFIX) {
        page::html(None, &sound(file)?)
    } else if let Some(text) = text(file) {
        limited("<pre>", &text.lines().map(|l| escape(l) + "\n").collect::<Vec<_>>(), "</pre>")
    } else {
        format!("<p>{}</p>", size_and_checksum(file))
    })
}

/// An aircraft's sound.
fn sound(file: &[u8]) -> Result<page::Sound, String> {
    serde_json::from_slice(file).map_err(|e| e.to_string())
}

fn section(name: &str, what: &str, html: &str) -> String {
    format!("<section><h2>{} <small>{}</small></h2>{html}</section>\n", escape(name), escape(what))
}

fn percent(part: f64) -> String {
    if part > 0.0 && part < 0.0001 { "< 0.01 %".into() } else { format!("{:.2} %", part * 100.0) }
}

/// The mean distance between the channels of two pictures of one size,
/// from 0 to 1.
fn mean_difference(a: &[[u8; 3]], b: &[[u8; 3]]) -> f64 {
    let sum: u64 = a.as_flattened().iter().zip(b.as_flattened()).map(|(x, y)| x.abs_diff(*y) as u64).sum();
    sum as f64 / (a.len().max(1) * 3 * 255) as f64
}

fn changed(name: &str, before: &[u8], after: &[u8]) -> Result<Outcome, String> {
    if before == after {
        return Ok(Outcome::Same);
    }
    if name.ends_with(".png") {
        let ((width_a, pixels_a), (width_b, pixels_b)) = (gallery::pixels(before)?, gallery::pixels(after)?);
        let (a, b) = ((width_a, pixels_a.len() / width_a), (width_b, pixels_b.len() / width_b));
        if a != b {
            let html = image("whole", before)? + &image("whole", after)?;
            return Ok(Outcome::Changed { amount: Amount::FULL, flight: None, html: section(name, &format!("{}x{} on main, now {}x{}", a.0, a.1, b.0, b.1), &html) });
        }
        // A drawing repeats to the last bit, so only equal pictures are the same.
        let other = pixels_a.iter().zip(&pixels_b).filter(|(p, q)| p != q).count();
        if other == 0 {
            return Ok(Outcome::Same);
        }
        let amount = Amount { part: other as f64 / pixels_a.len() as f64, difference: mean_difference(&pixels_a, &pixels_b) };
        let change = visible::change(&pixels_a, &pixels_b, width_a);
        if !change.visible() {
            return Ok(Outcome::NotVisible { amount, color: change.pixel });
        }
        let what = format!("difference {}, {} of the pixels", percent(amount.difference), percent(amount.part));
        return Ok(Outcome::Changed { amount, flight: None, html: section(name, &what, &pair(before, after)?) });
    }
    if name.ends_with(".glb") {
        let [a, b] = [parts(before)?, parts(after)?];
        let all: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
        let names: Vec<&str> = all.iter().filter(|part| a.get(**part) != b.get(**part)).map(|part| part.as_str()).collect();
        // The same parts in other bytes are the same model.
        if names.is_empty() {
            return Ok(Outcome::Same);
        }
        let what = format!("{} of {} parts: {}", names.len(), all.len(), names.join(", "));
        let html = models(&[("main", before), ("This change", after)]) + &costs(&a, &b, [before.len(), after.len()]);
        return Ok(Outcome::Changed { amount: Amount::of(names.len(), all.len()), flight: None, html: section(name, &what, &html) });
    }
    if name.ends_with(heatmap::NAME) {
        return heatmap::changed(name, before, after);
    }
    if name.ends_with(page::SUFFIX) {
        let [a, b] = [sound(before)?, sound(after)?];
        return Ok(page::difference(&a, &b)?.map_or(Outcome::Same, |(part, difference)| {
            let what = format!("{} of {} cases", (part * b.cases.len() as f64).round(), b.cases.len());
            Outcome::Changed { amount: Amount { part, difference }, flight: None, html: section(name, &what, &page::html(Some(&a), &b)) }
        }));
    }
    if name.ends_with(".json")
        && let (Ok(a), Ok(b)) = (serde_json::from_slice(before), serde_json::from_slice(after))
    {
        // The same values in other bytes are the same.
        return Ok(json_changes(&a, &b).map_or(Outcome::Same, |(n, all, table)| Outcome::Changed { amount: Amount::of(n, all), flight: None, html: section(name, &format!("{n} of {all} values"), &table) }));
    }
    let (amount, what, html) = match (text(before), text(after)) {
        (Some(a), Some(b)) => {
            let (n, all, html) = text_changes(a, b);
            (Amount::of(n, all), format!("{n} lines"), html)
        }
        _ => (Amount::FULL, "".into(), format!("<p>main: {}</p><p>This change: {}</p>", size_and_checksum(before), size_and_checksum(after))),
    };
    Ok(Outcome::Changed { amount, flight: None, html: section(name, &what, &html) })
}

/// The files of a flight, if `name` is its video and its times are there.
fn flight<'a>(files: &'a Files, name: &str) -> Option<flight::Files<'a>> {
    Some(flight::Files { video: files.get(name)?, times: files.get(&(name.strip_suffix(".mp4")?.to_string() + flight::TIMES))? })
}

/// What became of the file that is `name` without the directory `within`.
fn outcome(within: &str, name: &str, before: &Files, after: &Files) -> Result<Outcome, String> {
    let flights = (flight(before, name), flight(after, name));
    let (before, after) = (before.get(name), after.get(name));
    let name = &name[within.len()..];
    let whole = |name: &str, file: &[u8]| match flights.0.or(flights.1) {
        Some(files) => flight::whole(files),
        None => whole(name, file),
    };
    if let (Some(before), Some(after)) = flights {
        return flight::changed(name, before, after).map_err(|e| format!("{name}: {e}"));
    }
    match (before, after) {
        (Some(before), Some(after)) => changed(name, before, after),
        (None, Some(file)) => Ok(Outcome::New { html: section(name, "new", &whole(name, file)?) }),
        (Some(file), None) => Ok(Outcome::Removed { html: section(name, "removed", &whole(name, file)?) }),
        (None, None) => Ok(Outcome::Same),
    }
    .map_err(|e: String| format!("{name}: {e}"))
}

/// What each page starts with.
const HEAD: &str = concat!(
    "<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><style>\n",
    include_str!("report.css"),
    "</style><script>\n",
    include_str!("report.js"),
    "</script>\n"
);

/// What a page with a sound needs besides, at its end.
const SOUND: &str = "<div class='sound'>";

/// What draws the models (models.js), with three.js: at the end of a page
/// that has one.
const MODELS: &str = concat!("<script>\n", include_str!("../models.js"), "</script>\n");

/// What plays the flights, at the end of a page that has one.
const FLIGHTS: &str = concat!("<script>\n", include_str!("flight.js"), "</script>\n");

/// The ways to look at a picture that changed, each with the value that
/// report.css knows it by. The first is chosen at the start.
const MODES: [(&str, &str); 4] = [("slider", "Slider"), ("side", "Side by side"), ("highlight", "Highlight"), ("blink", "Blink")];

/// The same for a model, by the values that models.js knows.
const MODEL_MODES: [(&str, &str); 2] = [("side", "Side by side"), ("blink", "Blink")];

fn selector(modes: &[(&str, &str)]) -> String {
    let modes: String = modes
        .iter()
        .enumerate()
        .map(|(n, (value, name))| format!(r#"<label><input type="radio" name="mode" value="{value}"{}>{name}</label>"#, if n == 0 { " checked" } else { "" }))
        .collect();
    modes
}

/// A model, or two of them that one camera sees, for models.js.
fn models(files: &[(&str, &[u8])]) -> String {
    let modes = if files.len() > 1 { selector(&MODEL_MODES) } else { String::new() };
    let zebra = r#"<label class="apart"><input type="checkbox" name="zebra">Zebra stripes</label>"#;
    let names: String = files.iter().map(|(name, _)| format!("<figcaption>{name}</figcaption>")).collect();
    let data: String = files.iter().map(|(_, file)| format!(r#"<data value="{}"></data>"#, base64::engine::general_purpose::STANDARD.encode(file))).collect();
    format!(r#"<form class="models" autocomplete="off"><div class="modes">{modes}{zebra}</div><div class="pair"><canvas></canvas><div class="names">{names}</div></div>{data}</form>"#)
}

/// Two pictures of one size, and the choice of how to look at them.
fn pair(before: &[u8], after: &[u8]) -> Result<String, String> {
    let modes = selector(&MODES);
    Ok(format!(
        r#"<form class="diff" autocomplete="off"><div class="modes">{modes}</div><div class="pair"><figure class="before"><figcaption>main</figcaption>{}</figure><figure class="after"><figcaption>This change</figcaption>{}</figure><input class="line" type="range" min="0" max="100" step="0.1" value="50" aria-label="main on the left, this change on the right" oninput="this.parentNode.style.setProperty('--x', this.value + '%')"><canvas></canvas><p class="key"><b class="darker"></b> darker <b class="recoloured"></b> other colour, as bright <b class="brighter"></b> brighter. The stronger, the larger the difference.</p></div></form>"#,
        image("whole", before)?,
        image("whole", after)?
    ))
}

/// The sections in pages of at most `limit` bytes. A larger section has
/// a page to itself.
fn pages(sections: &[String], limit: usize) -> Vec<String> {
    let mut pages = sections.iter().fold(Vec::new(), |mut pages: Vec<String>, section| {
        match pages.last_mut() {
            Some(page) if page.len() + section.len() + MODELS.len() + FLIGHTS.len() <= limit => page.push_str(section),
            _ => pages.push(format!("{HEAD}{section}")),
        }
        pages
    });
    for page in pages.iter_mut().filter(|page| page.contains(r#"<form class="models""#)) {
        page.push_str(MODELS);
    }
    for page in pages.iter_mut().filter(|page| page.contains(SOUND)) {
        page.push_str(&format!("<style>{}</style><script>{}</script>", page::STYLE, page::SCRIPT));
    }
    for page in pages.iter_mut().filter(|page| page.contains(r#"flight" autocomplete="#)) {
        page.push_str(FLIGHTS);
    }
    pages
}

/// The directory that all the names are in, with its last slash: the
/// headings go without it.
fn directory<'a>(names: &[&'a String]) -> &'a str {
    let Some((first, rest)) = names.split_first() else { return "" };
    let common = rest.iter().fold(first.len(), |n, name| n.min(first.bytes().zip(name.bytes()).take_while(|(a, b)| a == b).count()));
    first.as_bytes()[..common].iter().rposition(|b| *b == b'/').map_or("", |slash| &first[..=slash])
}

fn report(before: &Files, after: &Files) -> Result<Value, String> {
    // The times of a flight go with its video.
    let timed = |name: &str| name.strip_suffix(flight::TIMES).is_some_and(|flight| [before, after].iter().any(|files| files.contains_key(&format!("{flight}.mp4"))));
    let names: Vec<&String> = before.keys().chain(after.keys()).filter(|name| !timed(name)).collect::<BTreeSet<_>>().into_iter().collect();
    let within = directory(&names);
    let outcomes = laps::parallel::map_singly(&names, |_, name| outcome(within, name, before, after)).into_iter().collect::<Result<Vec<_>, _>>()?;
    let (mut changed, mut not_visible, mut new, mut removed, mut same) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), 0);
    // The largest difference first. A new or removed file differs in full.
    let mut sections = Vec::new();
    for (name, outcome) in names.into_iter().zip(outcomes) {
        match outcome {
            Outcome::Same => same += 1,
            Outcome::Changed { amount, html, flight } => {
                changed.push((amount, &name[within.len()..], flight));
                sections.push((amount.difference, html));
            }
            Outcome::NotVisible { amount, color } => not_visible.push((color, amount, &name[within.len()..])),
            Outcome::New { html } => {
                new.push(name);
                sections.push((1.0, html));
            }
            Outcome::Removed { html } => {
                removed.push(name);
                sections.push((1.0, html));
            }
        }
    }
    changed.sort_by(|a, b| b.0.difference.total_cmp(&a.0.difference));
    not_visible.sort_by(|a, b| b.0.total_cmp(&a.0));
    sections.sort_by(|a, b| b.0.total_cmp(&a.0));
    let sections: Vec<String> = sections.into_iter().map(|s| s.1).collect();
    Ok(json!({
        "changed": changed.iter().map(|(amount, name, flight)| {
            let mut file = json!({"name": name, "part": amount.part, "difference": amount.difference});
            if let Some(flight) = flight {
                file["flight"] = flight.clone();
            }
            file
        }).collect::<Vec<_>>(),
        "not_visible": not_visible.iter().map(|(color, amount, name)| json!({"name": name, "part": amount.part, "difference": amount.difference, "color": color})).collect::<Vec<_>>(),
        "new": new,
        "removed": removed,
        "same": same,
        "pages": pages(&sections, PAGE),
    }))
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let run = || -> Result<(), String> {
        let [before, after] = [&cli.before, &cli.after].map(|named| read(named).map_err(|e| e.to_string()));
        fs::write(&cli.out, report(&before?, &after?)?.to_string()).map_err(|e| format!("{}: {e}", cli.out.display()))
    };
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("report: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grey picture with `marked` white pixels.
    fn picture(width: u32, marked: usize) -> Vec<u8> {
        painted(width, marked, 255)
    }

    fn painted(width: u32, marked: usize, level: u8) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, width, 100);
        encoder.set_color(png::ColorType::Rgb);
        let pixels: Vec<u8> = (0..width as usize * 100).flat_map(|n| [if n < marked { level } else { 90 }; 3]).collect();
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
        file
    }

    fn files(of: &[(&str, &[u8])]) -> Files {
        of.iter().map(|(name, file)| (name.to_string(), file.to_vec())).collect()
    }

    #[test]
    fn each_kind_of_file_shows_its_change() {
        let before = files(&[
            ("a.png", &picture(100, 0)),
            ("faint.png", &picture(100, 0)),
            ("least.png", &picture(100, 0)),
            ("little.png", &picture(100, 0)),
            ("gone.png", &picture(100, 0)),
            ("size.png", &picture(100, 0)),
            ("counts.json", br#"{"triangles": 10, "draws": [1, 2]}"#),
            ("order.json", br#"{"a": 1, "b": 2}"#),
            ("list.txt", b"one\ntwo\n<three>\n"),
            ("mesh.bin", &[0, 1, 2]),
        ]);
        let after = files(&[
            ("a.png", &picture(100, 5000)),
            ("faint.png", &painted(100, 10000, 100)),
            ("least.png", &painted(100, 1, 91)),
            ("little.png", &picture(100, 50)),
            ("size.png", &picture(120, 0)),
            ("counts.json", br#"{"triangles": 12, "draws": [1, 2, 3]}"#),
            ("order.json", br#"{"b": 2, "a": 1}"#),
            ("list.txt", b"one\n2\n<three>\n"),
            ("mesh.bin", &[0, 1, 3]),
            ("come.txt", b"hello"),
        ]);
        let report = report(&before, &after).unwrap();
        assert_eq!(report["same"], 1, "{report}");
        // By how much they differ: `faint` is all of the pixels by a little.
        let changed = report["changed"].as_array().unwrap();
        let names: Vec<&str> = changed.iter().map(|c| c["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["mesh.bin", "size.png", "counts.json", "list.txt", "a.png", "faint.png", "little.png"]);
        assert_eq!(report["not_visible"][0]["name"], "least.png");
        assert_eq!((&changed[4]["part"], &changed[5]["part"]), (&json!(0.5), &json!(1.0)));
        assert!((changed[5]["difference"].as_f64().unwrap() - 10.0 / 255.0).abs() < 1e-9);
        assert_eq!((&report["new"], &report["removed"]), (&json!(["come.txt"]), &json!(["gone.png"])));
        let page = report["pages"][0].as_str().unwrap();
        // New and removed files are with the largest.
        let at = |name: &str| page.find(&format!("<h2>{name} ")).unwrap();
        assert!(at("come.txt") < at("counts.json") && at("gone.png") < at("counts.json") && at("a.png") < at("faint.png"));
        for part in [
            "difference 32.35 %, 50.00 % of the pixels",
            "100x100 on main, now 120x100",
            "<td>/triangles</td><td>10</td><td>12</td>",
            "<td>/draws/2</td><td><i>none</i></td><td>3</td>",
            r#"<span class="gone">-two</span>"#,
            r#"<span class="come">+2</span>"#,
            "&lt;three&gt;",
            "3 bytes, SHA-256",
        ] {
            assert!(page.contains(part), "no {part}");
        }
        assert_eq!(page.matches("type=\"range\"").count(), 3);
    }

    /// A binary glTF file with a part for each name, a triangle whose first
    /// vertex is at `x`.
    fn model(generator: &str, of: &[(&str, f32)]) -> Vec<u8> {
        let data: Vec<u8> = of.iter().flat_map(|(_, x)| [*x, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]).flat_map(f32::to_le_bytes).collect();
        let each = |make: &dyn Fn(usize, &str) -> Value| of.iter().enumerate().map(|(n, (name, _))| make(n, name)).collect::<Vec<_>>();
        let mut json = json!({
            "asset": {"version": "2.0", "generator": generator},
            "scenes": [{"nodes": (0..of.len()).collect::<Vec<_>>()}],
            "nodes": each(&|n, name| json!({"name": name, "mesh": n})),
            "meshes": each(&|n, _| json!({"primitives": [{"attributes": {"POSITION": n}}]})),
            "accessors": each(&|n, _| json!({"bufferView": n, "componentType": 5126, "count": 3, "type": "VEC3"})),
            "bufferViews": each(&|n, _| json!({"buffer": 0, "byteOffset": n * 36, "byteLength": 36})),
            "buffers": [{"byteLength": data.len()}],
        })
        .to_string();
        json.extend(std::iter::repeat_n(' ', json.len().next_multiple_of(4) - json.len()));
        let chunk = |kind: &[u8; 4], bytes: &[u8]| [&(bytes.len() as u32).to_le_bytes()[..], kind, bytes].concat();
        let chunks = [chunk(b"JSON", json.as_bytes()), chunk(b"BIN\0", &data)].concat();
        [&b"glTF"[..], &2u32.to_le_bytes(), &(chunks.len() as u32 + 12).to_le_bytes(), &chunks].concat()
    }

    #[test]
    fn a_model_tells_the_parts_that_changed() {
        let of = |file: Vec<u8>| files(&[("a.glb", &file)]);
        let before = of(model("one", &[("fin", 0.0), ("wing", 0.0)]));
        // A new part before the others moves every number in the file.
        let changed = report(&before, &of(model("one", &[("cowl", 0.0), ("fin", 0.0), ("wing", 0.5)]))).unwrap();
        let page = changed["pages"][0].as_str().unwrap();
        assert!(page.contains("3 of 4 parts: (the scene), cowl, wing<"), "{}", &page[page.find("<h2>").unwrap()..][..200]);
        assert!(page.ends_with(MODELS));
        // What it costs, and the parts that cost more or less.
        for row in [
            r#"<td>Triangles</td><td class="number">2</td><td class="number">3</td><td class="number">+50.0 %</td>"#,
            r#"<td>Draws</td><td class="number">2</td><td class="number">3</td>"#,
            r#"<td>Triangles of cowl</td><td class="number">0</td><td class="number">1</td><td class="number">new</td>"#,
        ] {
            assert!(page.contains(row), "no {row}");
        }
        assert!(!page.contains("Triangles of wing"));
        // The order of the parts and the program that wrote them do not count.
        let same = report(&before, &of(model("two", &[("wing", 0.0), ("fin", 0.0)]))).unwrap();
        assert_eq!((&same["same"], &same["pages"]), (&json!(1), &json!([])));
    }

    /// An aircraft's sound of one case, at a level, dB(A).
    fn heard(dba: f64) -> Vec<u8> {
        let look = json!({"spectrogram": "", "seconds": 1.0, "bands": vec![0.0; page::BANDS]});
        let clip = page::Clip::new(100, &[0.5; 400]);
        serde_json::to_vec(&json!({"cases": [{"power": "idle", "place": "chase", "rpm": 500.0, "dba": dba, "clip": clip, "look": look, "recorded": null, "round": null}]})).unwrap()
    }

    #[test]
    fn a_changed_sound_plays_beside_main() {
        let of = |dba| files(&[("a.sound.json", &heard(dba))]);
        let changed = report(&of(80.0), &of(86.0)).unwrap();
        let page = changed["pages"][0].as_str().unwrap();
        assert!(page.contains("1 of 1 cases") && page.contains("main ⇄ This change") && page.contains(page::SCRIPT));
        assert_eq!(report(&of(80.0), &of(80.0)).unwrap()["same"], 1);
        // A new aircraft's plays alone.
        assert!(report(&files(&[]), &of(80.0)).unwrap()["pages"][0].as_str().unwrap().contains("<button type='button'>This change<"));
    }

    #[test]
    fn a_flight_is_one_file_with_its_times() {
        let of = |(video, times): (Vec<u8>, Vec<u8>)| files(&[("c/a.mp4", &video), ("c/a.frames.json", &times)]);
        let main = of(flight::tests::flight(20.0, 40));
        let slower = report(&main, &of(flight::tests::flight(25.0, 40))).unwrap();
        assert_eq!((&slower["changed"][0]["name"], &slower["same"]), (&json!("a.mp4"), &json!(0)));
        assert!((slower["changed"][0]["flight"]["after"].as_f64().unwrap() - 39.02).abs() < 0.01);
        assert!(slower["pages"][0].as_str().unwrap().ends_with(FLIGHTS));
        let new = report(&Files::new(), &main).unwrap();
        assert_eq!(new["new"], json!(["c/a.mp4"]));
        assert!(new["pages"][0].as_str().unwrap().contains("<td>48.8 fps</td>"));
        assert_eq!(report(&main, &main).unwrap()["same"], 1);
    }

    #[test]
    fn a_picture_shows_only_what_a_person_can_see() {
        let paint = |level: &dyn Fn(usize) -> u8| {
            let mut file = Vec::new();
            let mut encoder = png::Encoder::new(&mut file, 200, 100);
            encoder.set_color(png::ColorType::Rgb);
            let pixels: Vec<u8> = (0..200 * 100).flat_map(|n| [level(n); 3]).collect();
            encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
            file
        };
        // A step up or down in each pixel, as rounding does.
        let rounded = |n: usize| if n * 7919 % 13 < 6 { 91 } else { 89 };
        // In one of them, a lamp of two pixels goes out. The mean of its
        // picture changes far less than that of the noise.
        let lamp = |n: usize| if n == 9050 || n == 9051 { 200 } else { 90 };
        let before = files(&[("noise.png", &paint(&|_| 90)), ("lamp.png", &paint(&lamp)), ("gone.png", &paint(&|_| 90)), ("same.png", &paint(&|_| 90))]);
        let after = files(&[("noise.png", &paint(&rounded)), ("lamp.png", &paint(&|_| 90)), ("come.png", &paint(&|_| 90)), ("same.png", &paint(&|_| 90))]);
        let made = report(&before, &after).unwrap();
        assert_eq!((made["changed"].as_array().unwrap().len(), &made["changed"][0]["name"]), (1, &json!("lamp.png")));
        assert_eq!((&made["new"], &made["removed"], &made["same"]), (&json!(["come.png"]), &json!(["gone.png"]), &json!(1)));
        let noise = &made["not_visible"][0];
        assert_eq!((&noise["name"], &noise["part"]), (&json!("noise.png"), &json!(1.0)));
        assert!(noise["difference"].as_f64() > made["changed"][0]["difference"].as_f64());
        assert!((0.3..0.5).contains(&noise["color"].as_f64().unwrap()), "{noise}");
        let page = made["pages"][0].as_str().unwrap();
        assert!(page.contains("<h2>lamp.png ") && page.contains("<h2>come.png ") && page.contains("<h2>gone.png ") && !page.contains("noise.png"));
        assert_eq!(made, report(&before, &after).unwrap());

        // With nothing else, there is no page.
        let only = |files: &Files| Files::from([("noise.png".to_string(), files["noise.png"].clone())]);
        let made = report(&only(&before), &only(&after)).unwrap();
        assert_eq!((made["pages"].as_array().unwrap().len(), made["not_visible"].as_array().unwrap().len(), &made["same"]), (0, 1, &json!(0)));
    }

    #[test]
    fn nothing_changed_has_no_page() {
        let same = files(&[("a.png", &picture(100, 0))]);
        assert_eq!(report(&same, &same).unwrap(), json!({"changed": [], "not_visible": [], "new": [], "removed": [], "same": 1, "pages": []}));
    }

    #[test]
    fn headings_leave_the_common_directory_out() {
        let names = ["a/b/night.png", "a/b/noon.png", "a/b/c/x.png"].map(String::from);
        assert_eq!(directory(&names.iter().collect::<Vec<_>>()), "a/b/");
        assert_eq!(directory(&[&names[0]]), "a/b/");
        assert_eq!(directory(&[&"x.png".into()]), "");
    }

    #[test]
    fn a_long_report_has_pages() {
        let sections = ["a".repeat(400), "b".repeat(400), "c".repeat(400)];
        let pages = pages(&sections, HEAD.len() + MODELS.len() + FLIGHTS.len() + 900);
        assert_eq!(pages.iter().map(|p| p.len() - HEAD.len()).collect::<Vec<_>>(), [800, 400]);
    }
}
