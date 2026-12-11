//! Draws the maps of a data file: one a measure, a height and a time of
//! day, over the ground, the towns and the motorways, with a legend and
//! the hottest cells numbered; an index page of them; and the change
//! between two data files.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::model::{self, Model};
use crate::places::Places;
use crate::region::Bounds;
use crate::sample::{Level, Sample};

/// The menus' pixel font, Departure Mono, as `render/font/rasterize.py`
/// wrote it: records of a code point and 15 rows of 16 pixels.
const GLYPHS: &[u8] = include_bytes!("../../render/font/glyphs.bin");

/// Colours, sRGB: a light map, so that the heat's dark end reads as most.
const LAND: [u8; 3] = [0xf3, 0xf2, 0xee];
const HILL: [u8; 3] = [0xd6, 0xd2, 0xc6];
const WATER: [u8; 3] = [0xcf, 0xd8, 0xe0];
const COAST: [u8; 3] = [0x2a, 0x4d, 0x6e];
const BUILT: [u8; 3] = [0xe2, 0xdc, 0xcf];
const ROAD: [u8; 3] = [0x9a, 0x94, 0x88];
const INK: [u8; 3] = [0x19, 0x19, 0x19];
const DIM: [u8; 3] = [0x66, 0x66, 0x66];
const WHITE: [u8; 3] = [0xff, 0xff, 0xff];
/// The heat: one hue, light to dark (the palette's orange).
const HEAT: [[u8; 3]; 7] = [[0xfd, 0xea, 0xdf], [0xfb, 0xc9, 0xa8], [0xf7, 0xa2, 0x71], [0xf4, 0x72, 0x30], [0xd4, 0x56, 0x1a], [0xa8, 0x40, 0x0f], [0x6f, 0x28, 0x07]];
/// The change: blue for less, grey for none, red for more.
const LESS: [u8; 3] = [0x1b, 0x64, 0xbe];
const NONE: [u8; 3] = [0xef, 0xef, 0xef];
const MORE: [u8; 3] = [0xdc, 0x3c, 0x3d];
/// The heat's opacity over the ground.
const ALPHA: f64 = 0.8;
const TOP: usize = 34;
const BOTTOM: usize = 58;

struct Image {
    w: usize,
    h: usize,
    px: Vec<[u8; 3]>,
}

impl Image {
    fn new(w: usize, h: usize, c: [u8; 3]) -> Image {
        Image { w, h, px: vec![c; w * h] }
    }

    fn blend(&mut self, x: i64, y: i64, c: [u8; 3], a: f64) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return;
        }
        let p = &mut self.px[y as usize * self.w + x as usize];
        for k in 0..3 {
            p[k] = (f64::from(p[k]) * (1.0 - a) + f64::from(c[k]) * a).round() as u8;
        }
    }

    fn rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, c: [u8; 3], a: f64) {
        for y in y0.max(0)..y1.min(self.h as i64) {
            for x in x0.max(0)..x1.min(self.w as i64) {
                self.blend(x, y, c, a);
            }
        }
    }

    fn line(&mut self, a: (f64, f64), b: (f64, f64), c: [u8; 3]) {
        let n = ((b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil() as usize).max(1);
        for k in 0..=n {
            let t = k as f64 / n as f64;
            self.blend((a.0 + (b.0 - a.0) * t).round() as i64, (a.1 + (b.1 - a.1) * t).round() as i64, c, 0.8);
        }
    }

    fn disc(&mut self, cx: f64, cy: f64, r: f64, c: [u8; 3]) {
        for y in (cy - r).floor() as i64..=(cy + r).ceil() as i64 {
            for x in (cx - r).floor() as i64..=(cx + r).ceil() as i64 {
                let d = ((x as f64 - cx).powi(2) + (y as f64 - cy).powi(2)).sqrt();
                if d <= r {
                    self.blend(x, y, c, (r - d).clamp(0.0, 1.0).max(if d < r - 1.0 { 1.0 } else { 0.0 }));
                }
            }
        }
    }

    /// Text in the pixel font, its cap's top at `y`, `s` pixels a font pixel; upper case.
    fn text(&mut self, x: i64, y: i64, s: i64, text: &str, c: [u8; 3]) {
        let mut at = x;
        for ch in text.chars().flat_map(char::to_uppercase) {
            if let Some(rows) = glyph(ch) {
                for (r, bytes) in rows.chunks_exact(2).enumerate() {
                    let row = u16::from_le_bytes([bytes[0], bytes[1]]);
                    for bit in 0..16 {
                        if row >> bit & 1 == 1 {
                            self.rect(at + bit * s, y + (r as i64 - 3) * s, at + (bit + 1) * s, y + (r as i64 - 2) * s, c, 1.0);
                        }
                    }
                }
            }
            at += 7 * s;
        }
    }

    /// Text with a halo of the surface around it, to read over the map.
    fn label(&mut self, x: i64, y: i64, text: &str, c: [u8; 3]) {
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
            self.text(x + dx, y + dy, 1, text, WHITE);
        }
        self.text(x, y, 1, text, c);
    }

    fn png(&self, path: &Path) -> Result<(), String> {
        let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), self.w as u32, self.h as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let data: Vec<u8> = self.px.iter().flatten().copied().collect();
        encoder.write_header().and_then(|mut w| w.write_image_data(&data)).map_err(|e| format!("{}: {e}", path.display()))
    }
}

fn glyph(c: char) -> Option<&'static [u8]> {
    let records = GLYPHS.as_chunks::<34>().0;
    let at = records.binary_search_by_key(&(c as u32), |r| u32::from_le_bytes(r[..4].try_into().expect("four bytes"))).ok()?;
    Some(&records[at][4..])
}

fn mix(a: [u8; 3], b: [u8; 3], t: f64) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|k| (f64::from(a[k]) + (f64::from(b[k]) - f64::from(a[k])) * t).round() as u8)
}

fn heat(t: f64) -> [u8; 3] {
    let x = t.clamp(0.0, 1.0) * (HEAT.len() - 1) as f64;
    let k = (x.floor() as usize).min(HEAT.len() - 2);
    mix(HEAT[k], HEAT[k + 1], x - k as f64)
}

fn diverging(t: f64) -> [u8; 3] {
    if t < 0.0 { mix(NONE, LESS, -t) } else { mix(NONE, MORE, t) }
}

/// Where a place is on the map.
#[derive(Clone, Copy)]
struct Frame {
    bounds: Bounds,
    kx: f64,
    ky: f64,
    w: usize,
    h: usize,
}

impl Frame {
    fn new(bounds: Bounds, px_per_km: f64) -> Frame {
        let ky = px_per_km * 111.32;
        let kx = ky * ((bounds.south + bounds.north) / 2.0).to_radians().cos();
        Frame { bounds, kx, ky, w: ((bounds.east - bounds.west) * kx).ceil() as usize, h: ((bounds.north - bounds.south) * ky).ceil() as usize }
    }

    fn xy(&self, lat: f64, lon: f64) -> (f64, f64) {
        ((lon - self.bounds.west) * self.kx, (self.bounds.north - lat) * self.ky + TOP as f64)
    }

    fn place(&self, x: f64, y: f64) -> (f64, f64) {
        (self.bounds.north - (y - TOP as f64) / self.ky, self.bounds.west + x / self.kx)
    }
}

/// The ground under the map: water, hills, built-up land and motorways,
/// and the pixels of the coastline, which `draw` puts over the cells.
fn background(frame: &Frame, samples: &[Sample], places: &Places) -> (Image, Vec<usize>) {
    let mut img = Image::new(frame.w, frame.h + TOP + BOTTOM, WHITE);
    let mut wet = vec![false; img.px.len()];
    let grounds: Vec<&Sample> = samples.iter().filter(|s| s.ground.is_some()).collect();
    for y in TOP..TOP + frame.h {
        for x in 0..frame.w {
            let (lat, lon) = frame.place(x as f64 + 0.5, y as f64 + 0.5);
            let mut c = LAND;
            if let Some(s) = grounds.iter().find(|s| s.cell.cell.contains(lat, lon)) {
                let g = s.ground.as_ref().expect("filtered");
                let b = &s.cell.cell;
                let i = (((lon - b.west) / (b.east - b.west)) * g.n as f64).floor().clamp(0.0, g.n as f64 - 1.0) as usize;
                let j = (((lat - b.south) / (b.north - b.south)) * g.n as f64).floor().clamp(0.0, g.n as f64 - 1.0) as usize;
                let (height, water) = (g.height[j * g.n + i], g.water[j * g.n + i]);
                c = mix(LAND, HILL, f64::from(height) / 1500.0);
                c = mix(c, WATER, f64::from(water));
                wet[y * frame.w + x] = water >= 0.5;
            }
            c = mix(c, BUILT, f64::from(places.built(lat, lon)) * 0.9);
            img.px[y * frame.w + x] = c;
        }
    }
    for road in &places.roads {
        for pair in road.windows(2) {
            img.line(frame.xy(pair[0][0], pair[0][1]), frame.xy(pair[1][0], pair[1][1]), ROAD);
        }
    }
    let coast = (TOP * frame.w..(TOP + frame.h - 1) * frame.w).filter(|&i| i % frame.w + 1 < frame.w && (wet[i] != wet[i + 1] || wet[i] != wet[i + frame.w])).collect();
    (img, coast)
}

fn towns(img: &mut Image, frame: &Frame, places: &Places) {
    let mut taken: Vec<(f64, f64, f64)> = Vec::new();
    for town in places.towns.iter().filter(|t| frame.bounds.contains(t.lat, t.lon)).take(60) {
        let (x, y) = frame.xy(town.lat, town.lon);
        let w = 7.0 * town.name.chars().count() as f64;
        if taken.iter().any(|(tx, ty, tw)| (y - ty).abs() < 12.0 && x < tx + tw + 8.0 && tx < &(x + w + 8.0)) {
            continue;
        }
        img.disc(x, y, 2.0, INK);
        img.label(x as i64 + 4, y as i64 - 4, &town.name, INK);
        taken.push((x, y, w));
    }
}

/// A measure of a sample: the worst of its headings, and the heading.
#[derive(Clone)]
struct Value {
    v: f64,
    query: String,
    heading: f64,
}

/// What each measure means, and which way is worse.
fn describe(measure: &str) -> (String, bool) {
    let low_is_worse = matches!(measure, "deck/fps" | "deck/scale" | "deck/reach");
    let text = match measure {
        "deck/fps" => "Deck: predicted frames a second at the settled level".to_string(),
        "deck/scale" => "Deck: predicted settled render scale".to_string(),
        "deck/rung" => "Deck: predicted settled detail rung (0 is full)".to_string(),
        "deck/reach" => "Deck: predicted settled reach step".to_string(),
        "deck/frame_ms" => "Deck: predicted frame time at full fidelity, ms".to_string(),
        "deck/gpu_ms" => "Deck: predicted GPU time at full fidelity, ms".to_string(),
        "deck/cpu_ms" => "Deck: predicted CPU time at full fidelity, ms".to_string(),
        m if m.starts_with("deck/pass/") => format!("Deck: predicted GPU time of the pass {}, ms", &m[10..]),
        "triangles" => "Triangles, all passes".into(),
        "draws" => "Draw calls, all passes".into(),
        "shadow/triangles" => "Shadow triangles, all cascades".into(),
        "shadow/draws" => "Shadow draw calls, all cascades".into(),
        "memory_mib" => "Memory the frame is drawn from, MiB".into(),
        "tiles" => "Terrain tiles drawn".into(),
        "refused" => "Tiles wanted but not drawn".into(),
        "buildings/triangles" => "Triangles of the ordinary buildings".into(),
        m => m.replace('/', ": "),
    };
    (text, low_is_worse)
}

/// The measures drawn: the totals, each pass and each kind of draw, and the Deck's.
fn wanted(all: &BTreeSet<String>) -> Vec<String> {
    let mut out: Vec<String> = ["deck/fps", "deck/scale", "deck/rung", "deck/reach", "deck/frame_ms", "deck/gpu_ms", "deck/cpu_ms", "triangles", "draws", "shadow/triangles", "shadow/draws", "memory_mib", "tiles", "refused", "buildings/triangles"]
        .iter()
        .map(|s| s.to_string())
        .filter(|m| all.contains(m))
        .collect();
    out.extend(all.iter().filter(|m| m.starts_with("deck/pass/")).cloned());
    out.extend(all.iter().filter(|m| m.starts_with("pass/") && (m.ends_with("/triangles") || m.ends_with("/draws"))).cloned());
    out.extend(all.iter().filter(|m| m.starts_with("draw/") && m.ends_with("/triangles")).cloned());
    out
}

/// The measures of each view, with the shadows summed and, with a model,
/// the Deck's predictions: by sample, by view.
fn values(samples: &[Sample], model: Option<&Model>) -> Vec<Vec<BTreeMap<String, f64>>> {
    // The samples of a cell, height and time at each level, for the settled level.
    let key = |s: &Sample| format!("{:.6},{:.6},{},{}", s.cell.lat, s.cell.lon, s.agl, s.time);
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (k, s) in samples.iter().enumerate() {
        groups.entry(key(s)).or_default().push(k);
    }
    let full = |l: &Level| l.scale >= 1.0 && l.detail >= 1.0 && l.reach <= 1.0;
    laps::parallel::map(samples, |_, s| {
        s.views
            .iter()
            .enumerate()
            .map(|(h, view)| {
                let mut m = view.m.clone();
                let shadow = |what: &str| view.m.iter().filter(|(k, _)| k.starts_with("pass/shadow") && k.ends_with(what)).map(|(_, v)| v).sum::<f64>();
                m.insert("shadow/triangles".into(), shadow("/triangles"));
                m.insert("shadow/draws".into(), shadow("/draws"));
                if let (Some(model), true) = (model, full(&s.level)) {
                    let p = model.predict(&view.m, 1.0);
                    m.insert("deck/gpu_ms".into(), p.gpu);
                    m.insert("deck/cpu_ms".into(), p.cpu);
                    m.insert("deck/frame_ms".into(), p.gpu.max(p.cpu));
                    for (name, ms) in p.passes {
                        m.insert(format!("deck/pass/{name}"), ms);
                    }
                    let at: Vec<(Level, &BTreeMap<String, f64>)> = groups[&key(s)].iter().filter_map(|&k| Some((samples[k].level, &samples[k].views.get(h)?.m))).collect();
                    let (level, fps) = model.settle(&|l| {
                        let e = model::estimate(&at, &model::sampled(l));
                        let p = model.predict(&e, f64::from(l.scale));
                        (p.cpu, p.gpu)
                    });
                    m.insert("deck/fps".into(), fps);
                    m.insert("deck/scale".into(), f64::from(level.scale));
                    m.insert("deck/rung".into(), level.rung as f64);
                    m.insert("deck/reach".into(), level.reach as f64);
                }
                m
            })
            .collect()
    })
}

fn worst(s: &Sample, views: &[BTreeMap<String, f64>], measure: &str, low_is_worse: bool) -> Option<Value> {
    views
        .iter()
        .zip(&s.views)
        .filter_map(|(m, c)| Some(Value { v: *m.get(measure)?, query: c.query.clone(), heading: c.heading }))
        .reduce(|a, b| if (b.v > a.v) != low_is_worse && b.v != a.v { b } else { a })
}

fn number(v: f64) -> String {
    match v.abs() {
        x if x >= 1e6 => format!("{:.2}M", v / 1e6),
        x if x >= 1e4 => format!("{:.0}k", v / 1e3),
        x if x >= 100.0 => format!("{v:.0}"),
        x if x >= 10.0 => format!("{v:.1}"),
        _ => format!("{v:.2}"),
    }
}

fn slug(text: &str) -> String {
    text.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '-' }).collect()
}

#[derive(clap::Args)]
pub struct RenderArgs {
    /// Data files of `sample`: a coarse pass, and fine passes drawn over it
    #[arg(long, required = true)]
    data: Vec<PathBuf>,
    /// The Deck's cost model of `fit`: the maps of what the Deck gets
    #[arg(long)]
    model: Option<PathBuf>,
    /// The directory to write the maps and index.html to
    #[arg(long)]
    out: PathBuf,
    /// Pixels a kilometre
    #[arg(long, default_value_t = 4.0)]
    px_per_km: f64,
    /// The hottest cells named on each map
    #[arg(long, default_value_t = 20)]
    top: usize,
    /// Add a line of aggregates, by commit, to this trend file (perf/costmap/trend.jsonl)
    #[arg(long)]
    trend: Option<PathBuf>,
    /// The address of the server that the hottest cells link to
    #[arg(long, default_value = "http://127.0.0.1:8765/")]
    server: String,
}

fn site() -> Result<site::Site, String> {
    let index = std::fs::read_to_string("web/terrain_tars.index").map_err(|e| format!("web/terrain_tars.index: {e}"))?;
    site::Site::open_indexed(Path::new("."), &index).map_err(|e| format!("the site: {e}"))
}

fn bounds_of(samples: &[Sample]) -> Option<Bounds> {
    samples.iter().map(|s| s.cell.cell).reduce(Bounds::union)
}

/// One map: the cells of `cells` coloured by `colour`, over `bg`.
fn draw(bg: &Image, coast: &[usize], frame: &Frame, places: &Places, cells: &[(Bounds, f64)], colour: &dyn Fn(f64) -> [u8; 3], title: &str, legend: (&str, &str, &dyn Fn(f64) -> [u8; 3]), marks: &[(f64, f64)]) -> Image {
    let mut img = Image { w: bg.w, h: bg.h, px: bg.px.clone() };
    for (b, v) in cells {
        let (x0, y0) = frame.xy(b.north, b.west);
        let (x1, y1) = frame.xy(b.south, b.east);
        img.rect(x0.round() as i64, y0.round() as i64, x1.round() as i64, y1.round() as i64, colour(*v), ALPHA);
    }
    for &i in coast {
        img.px[i] = COAST;
    }
    towns(&mut img, frame, places);
    for (n, (lat, lon)) in marks.iter().enumerate() {
        let (x, y) = frame.xy(*lat, *lon);
        img.disc(x, y, 8.0, INK);
        img.disc(x, y, 6.5, WHITE);
        let label = (n + 1).to_string();
        img.text(x.round() as i64 - 7 * label.len() as i64 / 2, y.round() as i64 - 4, 1, &label, INK);
    }
    img.rect(0, 0, img.w as i64, TOP as i64, WHITE, 1.0);
    img.text(8, 10, 2, title, INK);
    let (low, high, ramp) = legend;
    let y = (TOP + frame.h + 14) as i64;
    img.rect(0, y - 14, img.w as i64, img.h as i64, WHITE, 1.0);
    for x in 0..240 {
        img.rect(8 + x, y, 9 + x, y + 14, ramp(x as f64 / 239.0), 1.0);
    }
    img.text(8, y + 24, 1, low, DIM);
    img.text(248 - 7 * high.len() as i64, y + 24, 1, high, DIM);
    img.text(264, y + 4, 1, "Numbers: the hottest cells, in order", DIM);
    img
}

pub fn render(args: RenderArgs) -> Result<(), String> {
    let mut samples = Vec::new();
    for path in &args.data {
        samples.extend(crate::read(path)?);
    }
    // The coarse pass first, so that the fine one is drawn over it.
    samples.sort_by_key(|s| s.pass != "coarse");
    let model: Option<Model> = match &args.model {
        Some(p) => Some(serde_json::from_slice(&std::fs::read(crate::given(p)).map_err(|e| format!("{}: {e}", p.display()))?).map_err(|e| format!("{}: {e}", p.display()))?),
        None => None,
    };
    let bounds = bounds_of(&samples).ok_or("no samples")?;
    let frame = Frame::new(bounds, args.px_per_km);
    let places = Places::load(&site()?, bounds);
    let (bg, coast) = background(&frame, &samples, &places);
    laps::lap("costmap: background");
    let vals = values(&samples, model.as_ref());
    laps::lap("costmap: measures and predictions");
    let all: BTreeSet<String> = vals.iter().flatten().flat_map(|m| m.keys().cloned()).collect();
    let mut measures = wanted(&all);
    // A measure that is the same in every view, as a full-screen pass is, has no map.
    measures.retain(|m| {
        let (lo, hi) = vals.iter().flatten().filter_map(|v| v.get(m)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &x| (lo.min(x), hi.max(x)));
        hi > lo
    });
    let heights: BTreeSet<u64> = samples.iter().map(|s| s.agl as u64).collect();
    let times: BTreeSet<String> = samples.iter().map(|s| s.time.clone()).collect();
    let out = crate::given(&args.out);
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let main = if model.is_some() { "deck/fps" } else { "triangles" };
    let mut jobs = Vec::new();
    for m in &measures {
        for &h in &heights {
            for t in &times {
                jobs.push((m.clone(), h, t.clone()));
            }
        }
    }
    // Each map, and the hottest cells of the main measure's.
    let drawn = laps::parallel::map_singly(&jobs, |_, (m, h, t)| -> Result<(String, Vec<(Sample, Value)>, Vec<f64>), String> {
        let (text, low_is_worse) = describe(m);
        let level_full = |s: &Sample| s.level.scale >= 1.0 && s.level.detail >= 1.0 && s.level.reach <= 1.0;
        let picked: Vec<(usize, Value)> = samples
            .iter()
            .enumerate()
            .filter(|(_, s)| s.agl as u64 == *h && &s.time == t && level_full(s))
            .filter_map(|(k, s)| Some((k, worst(s, &vals[k], m, low_is_worse)?)))
            .collect();
        let vs: Vec<f64> = picked.iter().map(|(_, v)| v.v).collect();
        let (lo, hi) = (vs.iter().copied().fold(f64::INFINITY, f64::min), vs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        let (lo, hi) = (lo.min(hi), hi.max(lo + 1e-6));
        let norm = |v: f64| if low_is_worse { (hi - v) / (hi - lo) } else { (v - lo) / (hi - lo) };
        let mut order: Vec<&(usize, Value)> = picked.iter().collect();
        order.sort_by(|a, b| if low_is_worse { a.1.v.total_cmp(&b.1.v) } else { b.1.v.total_cmp(&a.1.v) });
        let mut top: Vec<&(usize, Value)> = Vec::new();
        for c in order {
            // One mark a place: a fine cell inside a marked coarse one, or beside a marked one, is the same place.
            let s = &samples[c.0];
            if top.iter().any(|d| {
                let o = &samples[d.0];
                (o.cell.lat - s.cell.lat).abs() < 0.04 && (o.cell.lon - s.cell.lon).abs() < 0.05
            }) {
                continue;
            }
            top.push(c);
            if top.len() == args.top {
                break;
            }
        }
        let cells: Vec<(Bounds, f64)> = picked.iter().map(|(k, v)| (samples[*k].cell.cell, norm(v.v))).collect();
        let marks: Vec<(f64, f64)> = top.iter().map(|(k, _)| (samples[*k].cell.lat, samples[*k].cell.lon)).collect();
        let title = format!("{text} - {h} m, {t}");
        let ramp = move |x: f64| heat(x);
        let (low_label, high_label) = if low_is_worse { (number(hi), number(lo)) } else { (number(lo), number(hi)) };
        let img = draw(&bg, &coast, &frame, &places, &cells, &ramp, &title, (&low_label, &high_label, &ramp), &marks);
        let name = format!("{}-{h}m-{t}.png", slug(m));
        img.png(&out.join(&name))?;
        let hottest = if m == main { top.iter().map(|(k, v)| (samples[*k].clone(), v.clone())).collect() } else { Vec::new() };
        Ok((name, hottest, vs))
    });
    laps::lap("costmap: maps");
    let mut index = String::new();
    let style = ":root{--bg:#f9f9f9;--card:#fff;--text:#191919;--dim:#666;--line:#e7e7e7}@media (prefers-color-scheme: dark){:root{--bg:#0b0b0b;--card:#191919;--text:#efefef;--dim:#9c9c9c;--line:#303030}}body{font:14px system-ui;background:var(--bg);color:var(--text);margin:1.5em}img{max-width:100%;border:1px solid var(--line)}select{font:inherit}table{border-collapse:collapse}td,th{padding:2px 8px;border-bottom:1px solid var(--line);text-align:left;font-variant-numeric:tabular-nums}.dim{color:var(--dim)}";
    let _ = write!(index, "<!DOCTYPE html><html><head><meta charset=utf-8><title>Cost map</title><style>{style}</style></head><body><h1>Cost map</h1>");
    let _ = write!(index, "<p class=dim>{} samples, {} cells, {:.3},{:.3} to {:.3},{:.3}. Each cell shows the worst of its headings. {}</p>", samples.len(), samples.iter().map(|s| format!("{:?}", s.cell.cell)).collect::<BTreeSet<_>>().len(), bounds.south, bounds.west, bounds.north, bounds.east, if model.is_some() { "The Deck's maps use the model fitted to the timed Deck flights." } else { "No Deck model: counts only." });
    let options = |items: Vec<(String, String)>| items.into_iter().map(|(v, t)| format!("<option value=\"{v}\">{t}</option>")).collect::<String>();
    let _ = write!(
        index,
        "<p><select id=m>{}</select> <select id=h>{}</select> <select id=t>{}</select></p><p><img id=map alt=\"\"></p>",
        options(measures.iter().map(|m| (slug(m), describe(m).0)).collect()),
        options(heights.iter().map(|h| (h.to_string(), format!("{h} m"))).collect()),
        options(times.iter().map(|t| (t.clone(), t.clone())).collect())
    );
    let _ = write!(index, "<script>const f=()=>{{document.getElementById('map').src=`${{m.value}}-${{h.value}}m-${{t.value}}.png`}};for(const s of [m,h,t])s.onchange=f;f()</script>");
    let mut hottest_all = Vec::new();
    for ((m, h, t), d) in jobs.iter().zip(&drawn) {
        let (_, hottest, _) = d.as_ref().map_err(|e| e.clone())?;
        if !hottest.is_empty() {
            hottest_all.push((m.clone(), *h, t.clone(), hottest.clone()));
        }
    }
    for (m, h, t, hottest) in &hottest_all {
        let _ = write!(index, "<h2>Hottest cells: {} - {h} m, {t}</h2><table><tr><th>#</th><th>Place</th><th>Value</th><th>Heading</th><th>View</th><th>Scene</th></tr>", describe(m).0);
        for (n, (s, v)) in hottest.iter().enumerate() {
            let place = places.nearest(s.cell.lat, s.cell.lon).unwrap_or_else(|| format!("{:.3}, {:.3}", s.cell.lat, s.cell.lon));
            let scene = format!("scene(name = \"hot-{}\", lat = {:.5}, lon = {:.5}, agl = {}, heading = {}, pitch = {}, date = \"{}\", time = \"{}\", camera = \"cockpit\")", n + 1, s.cell.lat, s.cell.lon, s.agl, v.heading, query_pitch(&v.query), s.date, s.utc);
            let _ = write!(index, "<tr><td>{}</td><td>{}</td><td>{}</td><td>{:.0}</td><td><a href=\"{}{}\">address</a></td><td><code>{}</code></td></tr>", n + 1, html(&place), number(v.v), v.heading, args.server, html(&v.query), html(&scene));
        }
        index.push_str("</table>");
    }
    index.push_str("</body></html>\n");
    std::fs::write(out.join("index.html"), &index).map_err(|e| e.to_string())?;
    // The hottest cells as text too, for a review.
    let mut text = String::new();
    for (m, h, t, hottest) in &hottest_all {
        let _ = writeln!(text, "\n## {} - {h} m, {t}\n\n| # | Place | Value | Heading | Address |\n|---|---|---|---|---|", describe(m).0);
        for (n, (s, v)) in hottest.iter().enumerate() {
            let place = places.nearest(s.cell.lat, s.cell.lon).unwrap_or_default();
            let _ = writeln!(text, "| {} | {place} | {} | {:.0} | `{}` |", n + 1, number(v.v), v.heading, v.query);
        }
    }
    std::fs::write(out.join("hottest.md"), text).map_err(|e| e.to_string())?;
    if let Some(trend) = &args.trend {
        append_trend(&crate::given(trend), &jobs, &drawn)?;
    }
    println!("maps: {}", out.join("index.html").display());
    Ok(())
}

fn query_pitch(query: &str) -> String {
    query.split('&').find_map(|p| p.strip_prefix("pitch=")).unwrap_or("0").to_string()
}

fn html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn quantile(mut v: Vec<f64>, q: f64) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    (!v.is_empty()).then(|| v[((v.len() - 1) as f64 * q).round() as usize])
}

/// The commit of the checkout `bazel run` was started in, and whether it has changes.
fn commit() -> (String, bool) {
    let dir = std::env::var("BUILD_WORKSPACE_DIRECTORY").unwrap_or_else(|_| ".".into());
    let git = |args: &[&str]| std::process::Command::new("git").arg("-C").arg(&dir).args(args).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    (git(&["rev-parse", "HEAD"]), !git(&["status", "--porcelain", "--untracked-files=no"]).is_empty())
}

type Drawn = Result<(String, Vec<(Sample, Value)>, Vec<f64>), String>;

/// One line of aggregates by commit: the mean, the 95th percentile and the worst of each map.
fn append_trend(path: &Path, jobs: &[(String, u64, String)], drawn: &[Drawn]) -> Result<(), String> {
    use std::io::Write;
    let (commit, dirty) = commit();
    let mut maps = serde_json::Map::new();
    for ((m, h, t), d) in jobs.iter().zip(drawn) {
        let Ok((_, _, vs)) = d else { continue };
        // The trend keeps the totals and the passes. The maps of single draws stay in the data file.
        if m.starts_with("draw/") {
            continue;
        }
        let low_is_worse = describe(m).1;
        let worst = if low_is_worse { vs.iter().copied().fold(f64::INFINITY, f64::min) } else { vs.iter().copied().fold(f64::NEG_INFINITY, f64::max) };
        let mean = vs.iter().sum::<f64>() / vs.len().max(1) as f64;
        let p95 = quantile(vs.clone(), if low_is_worse { 0.05 } else { 0.95 });
        maps.insert(format!("{m}@{h}m@{t}"), serde_json::json!({"mean": mean, "p95": p95, "worst": worst, "cells": vs.len()}));
    }
    let line = serde_json::json!({"time": crate::now(), "commit": commit, "dirty": dirty, "maps": maps});
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    writeln!(f, "{line}").map_err(|e| e.to_string())
}

#[derive(clap::Args)]
pub struct DiffArgs {
    /// The data file before the change
    #[arg(long)]
    before: PathBuf,
    /// The data file after it
    #[arg(long)]
    after: PathBuf,
    /// The Deck's cost model, for the change of predicted milliseconds
    #[arg(long)]
    model: Option<PathBuf>,
    /// The directory to write the maps and index.html to
    #[arg(long)]
    out: PathBuf,
    #[arg(long, default_value_t = 4.0)]
    px_per_km: f64,
}

pub fn diff(args: DiffArgs) -> Result<(), String> {
    let before = crate::read(&args.before)?;
    let after = crate::read(&args.after)?;
    let model: Option<Model> = match &args.model {
        Some(p) => Some(serde_json::from_slice(&std::fs::read(crate::given(p)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?),
        None => None,
    };
    let key = |s: &Sample| format!("{:.6},{:.6},{},{},{}", s.cell.lat, s.cell.lon, s.agl, s.time, s.level.name());
    let vb = values(&before, model.as_ref());
    let va = values(&after, model.as_ref());
    let index_b: BTreeMap<String, usize> = before.iter().enumerate().map(|(k, s)| (key(s), k)).collect();
    let pairs: Vec<(usize, usize)> = after.iter().enumerate().filter_map(|(k, s)| Some((*index_b.get(&key(s))?, k))).collect();
    if pairs.is_empty() {
        return Err("the two data files have no sample in common".into());
    }
    let bounds = bounds_of(&after).ok_or("no samples")?;
    let frame = Frame::new(bounds, args.px_per_km);
    let places = Places::load(&site()?, bounds);
    let (bg, coast) = background(&frame, &after, &places);
    let all: BTreeSet<String> = va.iter().flatten().flat_map(|m| m.keys().cloned()).collect();
    let measures = wanted(&all);
    let heights: BTreeSet<u64> = after.iter().map(|s| s.agl as u64).collect();
    let times: BTreeSet<String> = after.iter().map(|s| s.time.clone()).collect();
    let out = crate::given(&args.out);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut jobs = Vec::new();
    for m in &measures {
        for &h in &heights {
            for t in &times {
                jobs.push((m.clone(), h, t.clone()));
            }
        }
    }
    let rows = laps::parallel::map_singly(&jobs, |_, (m, h, t)| -> Result<(String, f64, f64, f64), String> {
        let (text, low_is_worse) = describe(m);
        let changes: Vec<(Bounds, f64, f64)> = pairs
            .iter()
            .filter(|(_, a)| after[*a].agl as u64 == *h && &after[*a].time == t)
            .filter_map(|&(b, a)| {
                let x = worst(&before[b], &vb[b], m, low_is_worse)?.v;
                let y = worst(&after[a], &va[a], m, low_is_worse)?.v;
                Some((after[a].cell.cell, y - x, x))
            })
            .collect();
        let most = changes.iter().map(|c| c.1.abs()).fold(1e-9, f64::max);
        let cells: Vec<(Bounds, f64)> = changes.iter().map(|(b, d, _)| (*b, d / most)).collect();
        let ramp = |x: f64| diverging(x * 2.0 - 1.0);
        let title = format!("Change: {text} - {h} m, {t}");
        let img = draw(&bg, &coast, &frame, &places, &cells, &|v| diverging(v), &title, (&format!("-{}", number(most)), &format!("+{}", number(most)), &ramp), &[]);
        let name = format!("diff-{}-{h}m-{t}.png", slug(m));
        img.png(&out.join(&name))?;
        let total_before: f64 = changes.iter().map(|c| c.2).sum();
        let total_change: f64 = changes.iter().map(|c| c.1).sum();
        Ok((name, total_change, total_before, most))
    });
    let mut index = String::from("<!DOCTYPE html><html><head><meta charset=utf-8><title>Cost map change</title><style>body{font:14px system-ui;margin:1.5em}@media (prefers-color-scheme: dark){body{background:#0b0b0b;color:#efefef}}td,th{padding:2px 8px;text-align:left}</style></head><body><h1>Cost map change</h1><p>Red is more, blue is less. The table lists the largest changes first.</p><table><tr><th>Map</th><th>Change of the sum</th><th>Largest cell change</th></tr>");
    let mut listed: Vec<(&(String, u64, String), &(String, f64, f64, f64))> = jobs.iter().zip(rows.iter().filter_map(|r| r.as_ref().ok())).collect();
    listed.sort_by(|a, b| (b.1.1 / b.1.2.max(1e-9)).abs().total_cmp(&(a.1.1 / a.1.2.max(1e-9)).abs()));
    for ((m, h, t), (name, change, total, most)) in listed {
        let _ = write!(index, "<tr><td><a href=\"{name}\">{} - {h} m, {t}</a></td><td>{:+.1}%</td><td>{}</td></tr>", describe(m).0, 100.0 * change / total.max(1e-9), number(*most));
    }
    index.push_str("</table></body></html>\n");
    std::fs::write(out.join("index.html"), index).map_err(|e| e.to_string())?;
    for r in &rows {
        r.as_ref().map_err(|e| e.clone())?;
    }
    println!("change maps: {}", out.join("index.html").display());
    Ok(())
}
