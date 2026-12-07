//! Everything drawn from the logo, `brand/logo.svg`, as build steps
//! (brand/BUILD.bazel): the page's icons, the native program's window
//! icon and the Steam library's artwork.
//!
//!     brand png --svg logo.svg --size 180 --square --out apple-touch-icon.png
//!     brand ico --svg logo.svg --sizes 16,32,48 --out favicon.ico
//!     brand steam --svg logo.svg --photo bay-dusk-chase.png --glyphs glyphs.bin --out-dir steam
//!
//! The logo is drawn at two weights: from 48 pixels down the pitch
//! ladder (`.detail`) is left out and the aircraft symbol and horizon
//! drawn heavier, so that they stay lines at 16 and 32 pixels. A square
//! icon (`--square`: iOS's, a maskable one, Steam's) is the tile without
//! its rounded corners (`.tile`), the platform rounding it itself.

use std::fs;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use resvg::tiny_skia::{self, Color, FillRule, FilterQuality, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, PixmapPaint, Point, Rect, SpreadMode, Transform};
use resvg::usvg;

#[derive(Parser)]
#[command(about = "Draws the icons and the Steam artwork from the logo")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// The logo as a square PNG
    Png {
        /// The logo, SVG
        #[arg(long)]
        svg: PathBuf,
        /// Width and height, pixels
        #[arg(long)]
        size: u32,
        /// Without the rounded corners: full bleed
        #[arg(long)]
        square: bool,
        #[arg(long)]
        out: PathBuf,
    },
    /// The logo as a Windows icon of PNGs, as browsers take `favicon.ico`
    Ico {
        #[arg(long)]
        svg: PathBuf,
        /// The sizes it holds, pixels
        #[arg(long, value_delimiter = ',')]
        sizes: Vec<u32>,
        #[arg(long)]
        out: PathBuf,
    },
    /// The Steam library's artwork for the shortcut the Deck's installer
    /// adds: capsule.png, wide.png, hero.png, logo.png and icon.png
    Steam {
        #[arg(long)]
        svg: PathBuf,
        /// A picture of the simulator, from the gallery
        #[arg(long)]
        photo: PathBuf,
        /// The HUD's pixel font, render/font/glyphs.bin: the name is
        /// written in it
        #[arg(long)]
        glyphs: PathBuf,
        #[arg(long)]
        out_dir: PathBuf,
    },
    /// The icons at 16, 32, 180 and 512 pixels, rounded and square, on
    /// light and dark, the small ones also enlarged eight times pixel
    /// for pixel: a picture to look at
    Sheet {
        #[arg(long)]
        svg: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Pictures side by side, each scaled to its column and named under
    /// it: candidates or crops to compare by eye
    Contact {
        /// The HUD's pixel font, for the names
        #[arg(long)]
        glyphs: PathBuf,
        /// The sheet's width, pixels
        #[arg(long, default_value_t = 1400)]
        width: u32,
        #[arg(long, default_value_t = 2)]
        columns: u32,
        #[arg(long)]
        out: PathBuf,
        /// The pictures, as `<name>=<png>`
        #[arg(required = true)]
        pictures: Vec<String>,
    },
}

/// The largest size drawn with the small icons' weights.
const SMALL: u32 = 48;

/// The style a size is drawn with: `.detail` hidden and the lines
/// heavier when small, the corners unclipped when square.
fn style(size: u32, square: bool) -> String {
    let mut css = String::new();
    if size <= SMALL {
        css += ".detail { display: none } .symbol { stroke-width: 8 } .horizon { stroke: #fff; stroke-width: 2 }";
    }
    if square {
        css += " .tile { clip-path: none }";
    }
    css
}

fn tree(svg: &[u8], size: u32, square: bool) -> Result<usvg::Tree, String> {
    let options = usvg::Options { style_sheet: Some(style(size, square)), ..usvg::Options::default() };
    usvg::Tree::from_data(svg, &options).map_err(|e| e.to_string())
}

/// Draws the logo `size` pixels square with its top left at `(x, y)`.
fn mark(pixmap: &mut Pixmap, svg: &[u8], x: f32, y: f32, size: u32, square: bool) -> Result<(), String> {
    let tree = tree(svg, size, square)?;
    let scale = size as f32 / tree.size().width().max(tree.size().height());
    resvg::render(&tree, Transform::from_scale(scale, scale).post_translate(x, y), &mut pixmap.as_mut());
    Ok(())
}

fn render(svg: &[u8], size: u32, square: bool) -> Result<Pixmap, String> {
    let mut pixmap = Pixmap::new(size, size).ok_or("an empty icon")?;
    mark(&mut pixmap, svg, 0.0, 0.0, size, square)?;
    Ok(pixmap)
}

fn png(pixmap: &Pixmap) -> Result<Vec<u8>, String> {
    pixmap.encode_png().map_err(|e| e.to_string())
}

/// An ICO file of PNG images, the largest last
/// (https://learn.microsoft.com/en-us/previous-versions/ms997538(v=msdn.10):
/// ICONDIR, an ICONDIRENTRY each, the images; a PNG in place of the
/// bitmap is allowed since Windows Vista and read by every browser).
fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![];
    out.extend(0u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend((images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (size, bytes) in images {
        let side = if *size >= 256 { 0 } else { *size as u8 };
        out.extend([side, side, 0, 0]);
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend((bytes.len() as u32).to_le_bytes());
        out.extend((offset as u32).to_le_bytes());
        offset += bytes.len();
    }
    for (_, bytes) in images {
        out.extend(bytes);
    }
    out
}

/// The HUD's font: for each character its code and 15 rows of 16
/// pixels, a bit each (render/font/rasterize.py, render/src/ui.rs).
struct Glyphs(Vec<(u32, [u16; 15])>);

/// Columns from one character to the next, in the font's pixels.
const ADVANCE: u32 = 7;

impl Glyphs {
    fn read(bytes: &[u8]) -> Result<Glyphs, String> {
        if bytes.len() % 34 != 0 {
            return Err(format!("the glyphs are {} bytes, not records of 34", bytes.len()));
        }
        let glyphs = bytes
            .chunks(34)
            .map(|r| {
                let code = u32::from_le_bytes(r[..4].try_into().expect("4 bytes"));
                let rows = std::array::from_fn(|i| u16::from_le_bytes([r[4 + 2 * i], r[5 + 2 * i]]));
                (code, rows)
            })
            .collect();
        Ok(Glyphs(glyphs))
    }

    fn rows(&self, c: char) -> Result<[u16; 15], String> {
        self.0.iter().find(|(code, _)| *code == c as u32).map(|(_, rows)| *rows).ok_or_else(|| format!("the font has no {c:?}"))
    }

    /// The pixels of `text`, as (column, row), and the box they fill:
    /// left, top, right and bottom, exclusive.
    fn pixels(&self, text: &str) -> Result<(Vec<(u32, u32)>, (u32, u32, u32, u32)), String> {
        let mut pixels = vec![];
        for (n, c) in text.chars().enumerate() {
            for (y, row) in self.rows(c)?.iter().enumerate() {
                for x in 0..16 {
                    if row >> x & 1 == 1 {
                        pixels.push((n as u32 * ADVANCE + x, y as u32));
                    }
                }
            }
        }
        let bounds = pixels.iter().fold((u32::MAX, u32::MAX, 0, 0), |(l, t, r, b), &(x, y)| (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1)));
        Ok((pixels, bounds))
    }
}

/// Writes `text` with each of the font's pixels a square of `pixel`,
/// the box of its pixels' top left at `(x, y)`, over a shadow.
fn write(pixmap: &mut Pixmap, glyphs: &Glyphs, text: &str, x: f32, y: f32, pixel: f32, color: Color) -> Result<(), String> {
    let (pixels, (left, top, _, _)) = glyphs.pixels(text)?;
    let shadow = pixel * 0.18;
    for (offset, color) in [(shadow, Color::from_rgba8(0, 0, 0, 110)), (0.0, color)] {
        let mut path = PathBuilder::new();
        for &(px, py) in &pixels {
            let rect = Rect::from_xywh(x + (px - left) as f32 * pixel + offset, y + (py - top) as f32 * pixel + offset, pixel, pixel).ok_or("a pixel")?;
            path.push_rect(rect);
        }
        let path = path.finish().ok_or("no pixels")?;
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = false;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
    Ok(())
}

/// The size of `text` drawn with pixels of `pixel`.
fn measure(glyphs: &Glyphs, text: &str, pixel: f32) -> Result<(f32, f32), String> {
    let (_, (l, t, r, b)) = glyphs.pixels(text)?;
    Ok(((r - l) as f32 * pixel, (b - t) as f32 * pixel))
}

/// Fills the pixmap with the photo, scaled to cover it, the photo's
/// point `(fx, fy)` (fractions of its size) at the pixmap's centre as
/// far as the photo's edges allow.
fn cover(pixmap: &mut Pixmap, photo: &Pixmap, fx: f32, fy: f32) {
    let (w, h) = (pixmap.width() as f32, pixmap.height() as f32);
    let (pw, ph) = (photo.width() as f32, photo.height() as f32);
    let scale = (w / pw).max(h / ph);
    let tx = (w / 2.0 - fx * pw * scale).clamp(w - pw * scale, 0.0);
    let ty = (h / 2.0 - fy * ph * scale).clamp(h - ph * scale, 0.0);
    let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..PixmapPaint::default() };
    pixmap.draw_pixmap(0, 0, photo.as_ref(), &paint, Transform::from_row(scale, 0.0, 0.0, scale, tx, ty), None);
}

/// Darkens from `y0` (alpha `a0`) to `y1` (alpha `a1`), black.
fn shade(pixmap: &mut Pixmap, y0: f32, a0: u8, y1: f32, a1: u8) -> Result<(), String> {
    let shader = LinearGradient::new(
        Point::from_xy(0.0, y0),
        Point::from_xy(0.0, y1),
        vec![GradientStop::new(0.0, Color::from_rgba8(0, 0, 0, a0)), GradientStop::new(1.0, Color::from_rgba8(0, 0, 0, a1))],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .ok_or("a gradient")?;
    let paint = Paint { shader, ..Paint::default() };
    let rect = Rect::from_xywh(0.0, 0.0, pixmap.width() as f32, pixmap.height() as f32).ok_or("a rect")?;
    pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    Ok(())
}

/// The mean colour of the photo's top row: its sky at the top.
fn top_colour(photo: &Pixmap) -> Color {
    let row = &photo.pixels()[..photo.width() as usize];
    let mean = |f: fn(&tiny_skia::PremultipliedColorU8) -> u8| (row.iter().map(|p| f(p) as u32).sum::<u32>() / row.len() as u32) as u8;
    Color::from_rgba8(mean(|p| p.red()), mean(|p| p.green()), mean(|p| p.blue()), 255)
}

/// `colour` over what is drawn, opaque at `y0` and gone by `y1`.
fn blend(pixmap: &mut Pixmap, colour: Color, y0: f32, y1: f32) -> Result<(), String> {
    let mut clear = colour;
    clear.set_alpha(0.0);
    let shader = LinearGradient::new(Point::from_xy(0.0, y0), Point::from_xy(0.0, y1), vec![GradientStop::new(0.0, colour), GradientStop::new(1.0, clear)], SpreadMode::Pad, Transform::identity())
        .ok_or("a gradient")?;
    let paint = Paint { shader, ..Paint::default() };
    let rect = Rect::from_ltrb(0.0, y0, pixmap.width() as f32, y1).ok_or("a rect")?;
    pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    Ok(())
}

const WHITE: Color = Color::WHITE;
const NAME: &str = "ezfs";

/// The mark and the name side by side, `height` pixels high, its top
/// left at `(x, y)`; returns its width.
fn lockup(pixmap: &mut Pixmap, svg: &[u8], glyphs: &Glyphs, x: f32, y: f32, height: u32) -> Result<f32, String> {
    mark(pixmap, svg, x, y, height, false)?;
    // The name's x-height is half the mark's.
    let pixel = height as f32 / 2.0 / 6.0;
    let (w, h) = measure(glyphs, NAME, pixel)?;
    // The x-height, not the f's ascender, centred on the mark.
    let ascender = h - 6.0 * pixel;
    write(pixmap, glyphs, NAME, x + height as f32 * 1.22, y + (height as f32 - 6.0 * pixel) / 2.0 - ascender, pixel, WHITE)?;
    Ok(height as f32 * 1.22 + w)
}

/// The photo's aircraft, as fractions of its size: the chase view of
/// the gallery's `golden-gate-chase` has it below the middle, the bridge
/// a quarter of the way down, its towers at 0.23 and 0.66 across.
const FOCUS: (f32, f32) = (0.5, 0.61);

/// Where the capsule is centred across the photo: between the bridge's
/// towers, so that both stand in it beside the aircraft.
const CAPSULE_X: f32 = 0.47;

fn steam(svg: &[u8], photo: &Pixmap, glyphs: &Glyphs, out: &Path) -> Result<(), String> {
    let save = |name: &str, pixmap: &Pixmap| -> Result<(), String> {
        let path = out.join(name);
        fs::write(&path, png(pixmap)?).map_err(|e| format!("{}: {e}", path.display()))
    };
    fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;

    // The library's capsule, 600×900: the mark and the name in the
    // sky, the photo below them, small enough for the whole aircraft,
    // its sky continued above it.
    let mut capsule = Pixmap::new(600, 900).ok_or("capsule")?;
    let sky = top_colour(photo);
    capsule.fill(sky);
    // 1,120 pixels wide: the whole wingspan in the 600, and both towers.
    let scale = 1120.0 / photo.width() as f32;
    let (pw, ph) = (photo.width() as f32 * scale, photo.height() as f32 * scale);
    let (x, y) = (300.0 - CAPSULE_X * pw, 900.0 - ph);
    let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..PixmapPaint::default() };
    capsule.draw_pixmap(0, 0, photo.as_ref(), &paint, Transform::from_row(scale, 0.0, 0.0, scale, x, y), None);
    blend(&mut capsule, sky, y, y + 120.0)?;
    shade(&mut capsule, 0.0, 150, 380.0, 0)?;
    mark(&mut capsule, svg, 220.0, 36.0, 160, false)?;
    let pixel = 11.0;
    let (w, _) = measure(glyphs, NAME, pixel)?;
    write(&mut capsule, glyphs, NAME, (600.0 - w) / 2.0, 220.0, pixel, WHITE)?;
    save("capsule.png", &capsule)?;

    // The wide capsule, 920×430, shown where the library lists games
    // in a row and as the store's header: the mark and name across
    // the sky.
    let mut wide = Pixmap::new(920, 430).ok_or("wide")?;
    cover(&mut wide, photo, FOCUS.0, 0.0);
    shade(&mut wide, 0.0, 160, 130.0, 0)?;
    // Over the sky, above the bridge's towers.
    let height = 66;
    let width = {
        let mut scratch = Pixmap::new(920, 430).ok_or("scratch")?;
        lockup(&mut scratch, svg, glyphs, 0.0, 0.0, height)?
    };
    lockup(&mut wide, svg, glyphs, (920.0 - width) / 2.0, 14.0, height)?;
    save("wide.png", &wide)?;

    // The hero, 1920×620, behind the game's page: the picture alone,
    // the logo drawn over it by Steam.
    let mut hero = Pixmap::new(1920, 620).ok_or("hero")?;
    cover(&mut hero, photo, FOCUS.0, 0.47);
    save("hero.png", &hero)?;

    // The logo Steam draws over the hero: the lockup on nothing.
    let mut logo = Pixmap::new(640, 200).ok_or("logo")?;
    let height = 160;
    let width = {
        let mut scratch = Pixmap::new(640, 200).ok_or("scratch")?;
        lockup(&mut scratch, svg, glyphs, 0.0, 0.0, height)?
    };
    lockup(&mut logo, svg, glyphs, (640.0 - width) / 2.0, 20.0, height)?;
    save("logo.png", &logo)?;

    // The shortcut's icon.
    save("icon.png", &render(svg, 256, false)?)?;
    Ok(())
}

/// Draws `icon` at `(x, y)`, each of its pixels `zoom` square.
fn blit(sheet: &mut Pixmap, icon: &Pixmap, x: i32, y: i32, zoom: f32) {
    let paint = PixmapPaint { quality: FilterQuality::Nearest, ..PixmapPaint::default() };
    sheet.draw_pixmap(0, 0, icon.as_ref(), &paint, Transform::from_row(zoom, 0.0, 0.0, zoom, x as f32, y as f32), None);
}

fn sheet(svg: &[u8]) -> Result<Pixmap, String> {
    let (width, half) = (1484, 920);
    let mut sheet = Pixmap::new(width, 2 * half).ok_or("sheet")?;
    for (band, background) in [(0, Color::from_rgba8(242, 242, 242, 255)), (1, Color::from_rgba8(24, 24, 28, 255))] {
        let mut paint = Paint::default();
        paint.set_color(background);
        sheet.fill_rect(Rect::from_xywh(0.0, (band * half) as f32, width as f32, half as f32).ok_or("band")?, &paint, Transform::identity(), None);
        let top = (band * half) as i32 + 20;
        let mut x = 20;
        for square in [false, true] {
            for size in [16, 32] {
                let icon = render(svg, size, square)?;
                blit(&mut sheet, &icon, x, top, 1.0);
                blit(&mut sheet, &icon, x, top + 50, 8.0);
                x += 8 * size as i32 + 20;
            }
        }
        let mut x = 20;
        for (size, square) in [(180, false), (180, true), (512, false), (512, true)] {
            blit(&mut sheet, &render(svg, size, square)?, x, top + 350, 1.0);
            x += size as i32 + 20;
        }
    }
    Ok(sheet)
}

/// Pictures in rows of `columns`, each `width / columns` wide less a
/// margin, a row as high as its tallest, each named below in white.
fn contact(pictures: &[(String, Pixmap)], glyphs: &Glyphs, width: u32, columns: u32) -> Result<Pixmap, String> {
    let margin = 12.0;
    let pixel = 2.0;
    let label = 15.0 * pixel + margin;
    let cell = (width as f32 - margin * (columns as f32 + 1.0)) / columns as f32;
    let scale = |p: &Pixmap| cell / p.width() as f32;
    let rows: Vec<&[(String, Pixmap)]> = pictures.chunks(columns as usize).collect();
    let heights: Vec<f32> = rows.iter().map(|r| r.iter().map(|(_, p)| p.height() as f32 * scale(p)).fold(0.0, f32::max) + label).collect();
    let height = heights.iter().sum::<f32>() + margin * (rows.len() as f32 + 1.0);
    let mut sheet = Pixmap::new(width, height.ceil() as u32).ok_or("sheet")?;
    sheet.fill(Color::from_rgba8(24, 24, 28, 255));
    let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..PixmapPaint::default() };
    let mut y = margin;
    for (row, h) in rows.iter().zip(&heights) {
        for (n, (name, picture)) in row.iter().enumerate() {
            let x = margin + n as f32 * (cell + margin);
            let k = scale(picture);
            sheet.draw_pixmap(0, 0, picture.as_ref(), &paint, Transform::from_row(k, 0.0, 0.0, k, x, y), None);
            write(&mut sheet, glyphs, name, x, y + picture.height() as f32 * k + margin / 2.0, pixel, WHITE)?;
        }
        y += h + margin;
    }
    Ok(sheet)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn main() -> Result<(), String> {
    match Cli::parse().command {
        Command::Png { svg, size, square, out } => write_file(&out, &png(&render(&read(&svg)?, size, square)?)?),
        Command::Ico { svg, sizes, out } => {
            let svg = read(&svg)?;
            let images = sizes.iter().map(|&s| Ok((s, png(&render(&svg, s, false)?)?))).collect::<Result<Vec<_>, String>>()?;
            write_file(&out, &ico(&images))
        }
        Command::Contact { glyphs, width, columns, out, pictures } => {
            let glyphs = Glyphs::read(&read(&glyphs)?)?;
            let pictures = pictures
                .iter()
                .map(|arg| {
                    let (name, path) = arg.split_once('=').ok_or_else(|| format!("{arg}: not <name>=<png>"))?;
                    Ok((name.to_string(), Pixmap::decode_png(&read(Path::new(path))?).map_err(|e| format!("{path}: {e}"))?))
                })
                .collect::<Result<Vec<_>, String>>()?;
            write_file(&out, &png(&contact(&pictures, &glyphs, width, columns)?)?)
        }
        Command::Sheet { svg, out } => write_file(&out, &png(&sheet(&read(&svg)?)?)?),
        Command::Steam { svg, photo, glyphs, out_dir } => {
            let photo = Pixmap::decode_png(&read(&photo)?).map_err(|e| format!("the photo: {e}"))?;
            steam(&read(&svg)?, &photo, &Glyphs::read(&read(&glyphs)?)?, &out_dir)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOGO: &[u8] = include_bytes!("../logo.svg");

    fn rgb(p: &Pixmap, x: u32, y: u32) -> (u8, u8, u8, u8) {
        let c = p.pixel(x, y).unwrap();
        (c.red(), c.green(), c.blue(), c.alpha())
    }

    /// The rounded icon's corner is clear and the square's is the sky;
    /// the middle is the aircraft's yellow dot at every size.
    #[test]
    fn rounded_and_square() {
        for size in [16, 32, 180, 512] {
            let rounded = render(LOGO, size, false).unwrap();
            let square = render(LOGO, size, true).unwrap();
            assert_eq!(rgb(&rounded, 0, 0).3, 0, "{size}: rounded corner");
            assert_eq!(rgb(&square, 0, 0), (0x3d, 0x8e, 0xf0, 255), "{size}: square corner");
            let (r, g, b, _) = rgb(&square, size / 2, size / 2);
            assert!(r > 200 && g > 160 && b < 120, "{size}: the middle is {:?}", (r, g, b));
        }
    }

    /// Small icons leave the pitch ladder out: a white line of it
    /// crosses the column above the middle in the large icon only.
    #[test]
    fn small_icons_leave_the_ladder_out() {
        let white_above = |size: u32| {
            let p = render(LOGO, size, true).unwrap();
            (0..size * 2 / 5).any(|y| {
                let (r, g, b, _) = rgb(&p, size / 2, y);
                r > 200 && g > 200 && b > 200
            })
        };
        assert!(white_above(512));
        assert!(!white_above(32));
    }

    /// An ICO's directory names each image's size, length and place.
    #[test]
    fn ico_directory() {
        let ico = ico(&[(16, vec![1, 2, 3]), (256, vec![4, 5])]);
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 2, 0]);
        assert_eq!(&ico[6..10], &[16, 16, 0, 0]);
        assert_eq!(u32::from_le_bytes(ico[14..18].try_into().unwrap()), 3);
        assert_eq!(u32::from_le_bytes(ico[18..22].try_into().unwrap()), 38);
        assert_eq!(ico[22], 0);
        assert_eq!(&ico[38..], &[1, 2, 3, 4, 5]);
    }
}
