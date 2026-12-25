//! Where the labels go: each in the first of its places that is inside
//! the map and clear of every label, symbol and mark before it. The
//! order of the calls sets the priority, so the placement is the same
//! for the same data.

use crate::{Display, Label};

/// A rectangle, pixels: its top left corner and size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }

    fn grown(&self, by: f32) -> Rect {
        Rect { x: self.x - by, y: self.y - by, w: self.w + 2.0 * by, h: self.h + 2.0 * by }
    }

    fn within(&self, o: &Rect) -> bool {
        self.x >= o.x && self.y >= o.y && self.x + self.w <= o.x + o.w && self.y + self.h <= o.y + o.h
    }
}

/// A text's width, pixels, at a cap height, its letters `advance` cap
/// heights apart and `letter` wide. In this order: an eighth or a quarter loses nothing.
pub fn width(text: &str, size: f32, [advance, letter]: [f32; 2]) -> f32 {
    let more = text.chars().count().saturating_sub(1) as f32;
    (if text.is_empty() { 0.0 } else { more * (8.0 * advance) + 8.0 * letter }) * size / 8.0
}

pub struct Placer {
    bounds: Rect,
    /// The cap height, pixels, and from a letter to the next, cap heights.
    pub size: f32,
    letters: [f32; 2],
    /// What labels and symbols keep clear of: symbols.
    clear: Vec<Rect>,
    /// What labels alone keep clear of: the aircraft and the north mark.
    marks: Vec<Rect>,
    /// The labels placed.
    pub placed: Vec<Rect>,
}

impl Placer {
    pub fn new(bounds: Rect, size: f32, letters: [f32; 2]) -> Placer {
        Placer { bounds, size, letters, clear: Vec::new(), marks: Vec::new(), placed: Vec::new() }
    }

    /// A text's width, pixels.
    pub fn width(&self, text: &str) -> f32 {
        width(text, self.size, self.letters)
    }

    pub fn keep_clear(&mut self, r: Rect) {
        self.clear.push(r);
    }

    /// A mark that labels keep clear of and symbols may lie under.
    pub fn keep_mark_clear(&mut self, r: Rect) {
        self.marks.push(r);
    }

    fn free(&self, r: &Rect) -> bool {
        let pad = self.size / 2.0;
        let g = r.grown(pad);
        r.within(&self.bounds) && !self.placed.iter().chain(&self.clear).chain(&self.marks).any(|o| o.overlaps(&g))
    }

    /// Whether a symbol there is clear of every label and symbol so far.
    pub fn clear_of(&self, r: &Rect) -> bool {
        !self.placed.iter().chain(&self.clear).any(|o| o.overlaps(r))
    }

    fn push(&mut self, d: &mut Display, text: &str, r: Rect, color: [f32; 4]) {
        d.labels.push(Label { text: text.to_string(), at: [r.x, r.y], color });
        self.placed.push(r);
    }

    /// A label beside a symbol: right, left, above, below, or nowhere.
    /// Whether it was placed.
    pub fn place(&mut self, d: &mut Display, text: &str, symbol: Rect, color: [f32; 4]) -> bool {
        let (w, h) = (self.width(text), self.size);
        // Beside it, then a little farther out, then at its corners.
        for gap in [self.size / 2.0, 2.0 * self.size] {
            let cy = symbol.y + symbol.h / 2.0 - h / 2.0;
            let cx = symbol.x + symbol.w / 2.0 - w / 2.0;
            let (left, right) = (symbol.x - gap - w, symbol.x + symbol.w + gap);
            let (above, below) = (symbol.y - gap - h, symbol.y + symbol.h + gap);
            for [x, y] in [[right, cy], [left, cy], [cx, above], [cx, below], [right, above], [right, below], [left, above], [left, below]] {
                let r = Rect { x, y, w, h };
                if self.free(&r) {
                    self.push(d, text, r, color);
                    return true;
                }
            }
        }
        false
    }

    /// A label at a place, if it is free there.
    pub fn fixed_if_free(&mut self, d: &mut Display, text: &str, at: [f32; 2], color: [f32; 4]) -> bool {
        let r = Rect { x: at[0], y: at[1], w: self.width(text), h: self.size };
        let ok = self.free(&r);
        if ok {
            self.push(d, text, r, color);
        }
        ok
    }

    /// A label at a place, whatever is there: the map's own marks.
    pub fn fixed(&mut self, d: &mut Display, text: &str, at: [f32; 2], color: [f32; 4]) {
        let r = Rect { x: at[0], y: at[1], w: self.width(text), h: self.size };
        self.push(d, text, r, color);
    }
}

/// Whether a point is inside rings, even and odd: holes are outside.
pub fn contains(rings: &[Vec<[f32; 2]>], q: [f32; 2]) -> bool {
    let mut inside = false;
    for ring in rings {
        let n = ring.len();
        for k in 0..n {
            let (a, b) = (ring[k], ring[(k + 1) % n]);
            if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                inside = !inside;
            }
        }
    }
    inside
}

fn distance_to_edges(rings: &[Vec<[f32; 2]>], q: [f32; 2]) -> f32 {
    let mut best = f32::INFINITY;
    for ring in rings {
        for pair in ring.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = (dx * dx + dy * dy).max(1e-6);
            let s = (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
            best = best.min((q[0] - a[0] - s * dx).hypot(q[1] - a[1] - s * dy));
        }
    }
    best
}

/// The top left of a `w` by `h` label inside rings and the map, as far
/// from the rings' edges as a coarse search finds: None where none fits.
pub fn inside_spot(rings: &[Vec<[f32; 2]>], bounds: &Rect, w: f32, h: f32) -> Option<[f32; 2]> {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for q in rings.iter().flatten() {
        (x0, y0, x1, y1) = (x0.min(q[0]), y0.min(q[1]), x1.max(q[0]), y1.max(q[1]));
    }
    // Only the part on the map.
    let (x0, y0) = (x0.max(bounds.x + w / 2.0), y0.max(bounds.y + h / 2.0));
    let (x1, y1) = (x1.min(bounds.x + bounds.w - w / 2.0), y1.min(bounds.y + bounds.h - h / 2.0));
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    const N: usize = 12;
    let mut best: Option<([f32; 2], f32)> = None;
    for j in 0..N {
        for i in 0..N {
            let q = [x0 + (x1 - x0) * (i as f32 + 0.5) / N as f32, y0 + (y1 - y0) * (j as f32 + 0.5) / N as f32];
            if !contains(rings, q) {
                continue;
            }
            let room = distance_to_edges(rings, q);
            if room > h && best.is_none_or(|(_, r)| room > r) {
                best = Some((q, room));
            }
        }
    }
    best.filter(|(_, room)| *room >= (w / 2.0).min(3.0 * h)).map(|(q, _)| [q[0] - w / 2.0, q[1] - h / 2.0])
}
