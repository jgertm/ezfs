//! The page's icon as PNGs of the sizes a phone wants for a page added
//! to its home screen: Chrome on Android needs 192 and 512 pixels square
//! besides the SVG, and keeps an SVG as it was when it was installed
//! (https://web.dev/articles/add-manifest). The same picture serves as
//! the maskable icon: the aircraft lies within the middle 80%, the safe
//! zone a launcher's mask keeps.
//!
//!     icons --svg icon.svg --size 192 --out icon-192.png

use std::path::PathBuf;

use clap::Parser;

#[derive(Parser)]
#[command(about = "Renders the page's SVG icon as a square PNG")]
struct Cli {
    /// The icon, SVG
    #[arg(long)]
    svg: PathBuf,
    /// The PNG's width and height, pixels
    #[arg(long)]
    size: u32,
    /// Where to write the PNG
    #[arg(long)]
    out: PathBuf,
}

fn render(svg: &[u8], size: u32) -> Result<Vec<u8>, String> {
    let tree = resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default()).map_err(|e| e.to_string())?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).ok_or("an empty icon")?;
    let scale = size as f32 / tree.size().width().max(tree.size().height());
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    pixmap.encode_png().map_err(|e| e.to_string())
}

fn main() -> Result<(), String> {
    let cli = Cli::parse();
    let svg = std::fs::read(&cli.svg).map_err(|e| format!("{}: {e}", cli.svg.display()))?;
    let png = render(&svg, cli.size)?;
    std::fs::write(&cli.out, png).map_err(|e| format!("{}: {e}", cli.out.display()))
}

#[cfg(test)]
mod tests {
    /// The icon's corners are its background and its middle the
    /// aircraft, at either size.
    #[test]
    fn the_icon_is_drawn() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><rect width="512" height="512" fill="#0b1622"/><rect x="200" y="200" width="112" height="112" fill="#e8eef4"/></svg>"##;
        for size in [192, 512] {
            let png = super::render(svg, size).unwrap();
            let pixmap = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
            assert_eq!((pixmap.width(), pixmap.height()), (size, size));
            let at = |x: u32, y: u32| pixmap.pixel(x, y).unwrap();
            assert_eq!((at(0, 0).red(), at(0, 0).green(), at(0, 0).blue()), (0x0b, 0x16, 0x22));
            assert_eq!(at(size / 2, size / 2).red(), 0xe8);
        }
    }
}
