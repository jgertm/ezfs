//! A platform-independent GPU overlay. Scene capture is below all UI; the
//! pause blur is made once per opening and never reads a previous UI frame.
mod font;
pub use font::Font;

use wgpu::util::DeviceExt;

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Vertex {
    position: [f32; 3],
    color: [f32; 4],
    stroke: [f32; 4],
}

/// Triangles that a frame drew (`Frame::part`), kept to draw again. The
/// overlay keeps a part's triangles on the GPU while each frame puts it:
/// the pause menu's map is sent once, not each frame.
#[derive(Clone)]
pub struct Part {
    id: u64,
    size: (u32, u32),
    vertices: std::sync::Arc<[Vertex]>,
}

impl Part {
    /// Whether `put` takes it into this frame.
    pub fn fits(&self, frame: &Frame) -> bool {
        self.size == frame.size
    }
    /// Whether two parts draw the same, for tests.
    pub fn same(&self, other: &Part) -> bool {
        self.size == other.size && bytemuck::cast_slice::<Vertex, u8>(&self.vertices) == bytemuck::cast_slice::<Vertex, u8>(&other.vertices)
    }
}

/// A part drawn elsewhere and larger or smaller (`Frame::put_moved`): each of
/// its pixels times `scale`, and `by` on; and the rectangle (x, y, width,
/// height, pixels) that it is cut to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moved {
    pub scale: f32,
    pub by: [f32; 2],
    pub within: [f32; 4],
}

impl Moved {
    /// The scale and the offset in clip space of a frame of a size.
    fn clip_space(&self, size: (u32, u32)) -> [f32; 4] {
        let [x, y] = self.by;
        [self.scale, self.scale, self.scale - 1.0 + 2.0 * x / size.0 as f32, 1.0 - self.scale - 2.0 * y / size.1 as f32]
    }
}

/// `Moved::clip_space` of what is not moved.
const STILL: [f32; 4] = [1.0, 1.0, 0.0, 0.0];

/// Where a part lies that turns and moves on a panel (`Frame::put_sheet`),
/// as the shader has it: from the part's clip x and y to the panel's
/// pixels, and to the frame's clip x, y and w; the rectangle of the panel
/// (its left, top, right and bottom, pixels) that it is cut to; how bright
/// it is; and how much of its colour is gone.
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Sheet {
    /// Two columns and an offset, x and y each.
    panel: [f32; 6],
    light: f32,
    grey: f32,
    /// Three columns, each clip x, y and w.
    clip: [[f32; 4]; 3],
    within: [f32; 4],
}

impl Sheet {
    fn on_panel(&self, [x, y, _]: [f32; 3]) -> [f32; 2] {
        let m = &self.panel;
        [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
    }
    fn lit(&self, v: &Vertex) -> Vertex {
        let [r, g, b, a] = v.color;
        Vertex { color: drained([r * self.light, g * self.light, b * self.light, a], self.grey), ..*v }
    }
}

/// `color` with a share of its colour gone. Rec. 709 luma.
fn drained([r, g, b, a]: [f32; 4], grey: f32) -> [f32; 4] {
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let to = |c: f32| c + (luma - c) * grey;
    [to(r), to(g), to(b), a]
}

/// How a part is put on a panel: turned by `angle` (radians, clockwise) about
/// its pixel `pivot`, `scale` times as large, that pixel at `at` on the
/// panel; cut to the panel's rectangle `within` (x, y, width, height,
/// pixels); `light` times as bright.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turned {
    pub pivot: [f32; 2],
    pub angle: f32,
    pub scale: f32,
    pub at: [f32; 2],
    pub within: [f32; 4],
    pub light: f32,
}

#[derive(Default)]
pub struct Frame {
    vertices: Vec<Vertex>,
    /// Parts put (`put`), each drawn before the corner at its index.
    parts: Vec<(usize, Part, Option<Moved>)>,
    /// Parts put on a panel (`put_sheet`), likewise.
    sheets: Vec<(usize, Part, Sheet)>,
    images: Vec<(u64, [f32; 4])>,
    pub paused: bool,
    pub size: (u32, u32),
    /// The one text size of the menus and labels, renderer pixels of cap
    /// height (the app's `pause::text_size`); 0 until it is set, and
    /// then the Actions list's own scale's.
    pub text_size: f32,
}
/// The two sides of an on-off switch (`Frame::switch`).
const SWITCH: [&str; 2] = ["ON", "OFF"];

/// How wide a switch of letters `size` tall is.
pub fn switch_width(size: f32) -> f32 {
    SWITCH.map(|side| Font::DepartureMono.width(side, size) + size).iter().sum()
}

impl Frame {
    pub fn new(size: (u32, u32), paused: bool) -> Self {
        Self {
            // Most frames' and panels': they do not grow, corner by corner.
            vertices: Vec::with_capacity(1 << 14),
            size,
            paused,
            ..Self::default()
        }
    }
    /// Takes a share of its colour, 0 to 1, from all that is drawn so far.
    pub fn drain(&mut self, grey: f32) {
        self.inline();
        self.vertices.iter_mut().for_each(|v| v.color = drained(v.color, grey));
        self.sheets.iter_mut().for_each(|(.., sheet)| sheet.grey = grey);
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let point = |x, y| Vertex {
            position: [
                2.0 * x / self.size.0 as f32 - 1.0,
                1.0 - 2.0 * y / self.size.1 as f32,
                1.0,
            ],
            color,
            stroke: [0., 0., 0., -1.],
        };
        self.vertices.extend([
            point(x, y),
            point(x + w, y),
            point(x, y + h),
            point(x, y + h),
            point(x + w, y),
            point(x + w, y + h),
        ]);
    }
    /// Project a panel drawn in local pixels into the current cockpit view.
    /// Preserve homogeneous W so the GPU clips the panel during a head turn.
    pub fn project_panel(
        &mut self,
        panel: Frame,
        origin: glam::Vec3,
        rotation: glam::Quat,
        metres_per_pixel: f32,
        fov_y: f32,
    ) {
        let focal = 1.0 / (0.5 * fov_y).tan();
        let aspect = self.size.0 as f32 / self.size.1 as f32;
        let half_extent = glam::vec3(panel.size.0 as f32, panel.size.1 as f32, 0.0)
            * (0.5 * metres_per_pixel);
        let mut panel = panel;
        let project = |at: [f32; 3]| {
            let p = rotation * (origin + glam::Vec3::from_array(at) * half_extent);
            [p.x * focal / aspect, p.y * focal, -p.z]
        };
        // The sheets keep their triangles: only where they lie is projected.
        let first = self.vertices.len();
        for (at, part, sheet) in std::mem::take(&mut panel.sheets) {
            let flat = |x: f32, y: f32| {
                let [x, y] = sheet.on_panel([x, y, 1.0]);
                project([2.0 * x / panel.size.0 as f32 - 1.0, 1.0 - 2.0 * y / panel.size.1 as f32, 1.0])
            };
            let (o, x, y) = (flat(0.0, 0.0), flat(1.0, 0.0), flat(0.0, 1.0));
            let column = |q: [f32; 3]| [q[0] - o[0], q[1] - o[1], q[2] - o[2], 0.0];
            self.sheets.push((first + at, part, Sheet { clip: [column(x), column(y), [o[0], o[1], o[2], 0.0]], ..sheet }));
        }
        if panel.parts.iter().any(|(.., moved)| moved.is_some()) {
            panel.inline();
        }
        // The panel's corners in drawing order, its parts' among them.
        self.vertices.reserve(panel.vertices.len() + panel.parts.iter().map(|(_, part, _)| part.vertices.len()).sum::<usize>());
        let mut projected = |corners: &[Vertex]| self.vertices.extend(corners.iter().map(|vertex| Vertex { position: project(vertex.position), ..*vertex }));
        let mut from = 0;
        for (at, part, _) in &panel.parts {
            projected(&panel.vertices[from..*at]);
            projected(&part.vertices);
            from = *at;
        }
        projected(&panel.vertices[from..]);
    }
    /// Whether any of a rectangle (x, y, width, height, pixels) of a panel
    /// of `size` is in the picture, where `project_panel` puts it.
    pub fn shows_panel(&self, size: (u32, u32), [x, y, w, h]: [f32; 4], origin: glam::Vec3, rotation: glam::Quat, metres_per_pixel: f32, fov_y: f32) -> bool {
        let mut corners = Frame::new(size, false);
        corners.polygon(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], [0.0; 4]);
        let mut there = Frame::new(self.size, false);
        there.project_panel(corners, origin, rotation, metres_per_pixel, fov_y);
        let out = |beyond: &dyn Fn([f32; 3]) -> bool| there.vertices.iter().all(|v| beyond(v.position));
        !(out(&|[x, _, w]| x > w) || out(&|[x, _, w]| x < -w) || out(&|[_, y, w]| y > w) || out(&|[_, y, w]| y < -w) || out(&|[.., w]| w <= 0.0))
    }
    /// Rotate the flat artwork produced by `draw` around a pixel-space pivot.
    /// Transform in place so nested printed cards need no temporary frames.
    pub fn rotated(&mut self, pivot: [f32; 2], angle: f32, draw: impl FnOnce(&mut Self)) {
        self.inline();
        let first = self.vertices.len();
        draw(self);
        self.inline();
        let (sin, cos) = angle.sin_cos();
        for vertex in &mut self.vertices[first..] {
            let x = (vertex.position[0] + 1.) * self.size.0 as f32 * 0.5 - pivot[0];
            let y = (1. - vertex.position[1]) * self.size.1 as f32 * 0.5 - pivot[1];
            vertex.position[0] = 2. * (pivot[0] + cos * x - sin * y) / self.size.0 as f32 - 1.;
            vertex.position[1] = 1. - 2. * (pivot[1] + sin * x + cos * y) / self.size.1 as f32;
        }
    }

    /// The triangles in drawing order: for each corner, its clip x, y
    /// and w, and the colour. A test rasterises them in software.
    pub fn triangles(&self) -> Vec<([[f32; 3]; 3], [f32; 4])> {
        self.flat().chunks_exact(3).map(|t| ([t[0].position, t[1].position, t[2].position], t[0].color)).collect()
    }

    /// Each corner of each triangle in drawing order: its clip x, y and
    /// w, its colour, and its stroke (`smooth_line`: along, across, half
    /// length, half width; a w below 0 for none). A test rasterises them.
    pub fn corners(&self) -> Vec<([f32; 3], [f32; 4], [f32; 4])> {
        self.flat().iter().map(|v| (v.position, v.color, v.stroke)).collect()
    }

    /// Every corner in drawing order, the parts' among them, and the
    /// sheets' of a frame that a panel was projected into.
    fn flat(&self) -> std::borrow::Cow<'_, [Vertex]> {
        if !self.sheets.is_empty() {
            assert!(self.parts.is_empty(), "a frame of a panel's sheets has no parts beside them");
            let mut out = Vec::new();
            let mut from = 0;
            for (at, part, sheet) in &self.sheets {
                out.extend_from_slice(&self.vertices[from..*at]);
                from = *at;
                // Cut on the panel, in a frame of its rectangle, then
                // projected.
                let [x0, y0, x1, y1] = sheet.within;
                let mut cut = Frame { size: ((x1 - x0).ceil() as u32, (y1 - y0).ceil() as u32), ..Frame::default() };
                let (w, h) = (cut.size.0 as f32, cut.size.1 as f32);
                let own: Vec<Vertex> = part.vertices.iter().map(|v| sheet.lit(v)).collect();
                for t in own.chunks_exact(3) {
                    let mark = cut.vertices.len();
                    cut.vertices.extend(t.iter().map(|v| {
                        let [x, y] = sheet.on_panel(v.position);
                        Vertex { position: [2.0 * (x - x0) / w - 1.0, 1.0 - 2.0 * (y - y0) / h, 1.0], ..*v }
                    }));
                    cut.clip(mark, [0.0, 0.0, x1 - x0, y1 - y0]);
                }
                let m = &sheet.panel;
                let det = m[0] * m[3] - m[2] * m[1];
                out.extend(cut.vertices.into_iter().map(|v| {
                    let (dx, dy) = ((v.position[0] + 1.0) * 0.5 * w + x0 - m[4], (1.0 - v.position[1]) * 0.5 * h + y0 - m[5]);
                    let (x, y) = ((m[3] * dx - m[2] * dy) / det, (m[0] * dy - m[1] * dx) / det);
                    let c = &sheet.clip;
                    Vertex { position: std::array::from_fn(|i| c[0][i] * x + c[1][i] * y + c[2][i]), ..v }
                }));
            }
            out.extend_from_slice(&self.vertices[from..]);
            return std::borrow::Cow::Owned(out);
        }
        if self.parts.is_empty() {
            return std::borrow::Cow::Borrowed(&self.vertices);
        }
        let mut out = Vec::with_capacity(self.vertices.len() + self.parts.iter().map(|(_, p, _)| p.vertices.len()).sum::<usize>());
        let mut from = 0;
        for (at, part, moved) in &self.parts {
            out.extend_from_slice(&self.vertices[from..*at]);
            match moved {
                None => out.extend_from_slice(&part.vertices),
                Some(moved) => {
                    let [sx, sy, x, y] = moved.clip_space(self.size);
                    let to = |v: &Vertex| Vertex { position: [v.position[0] * sx + x * v.position[2], v.position[1] * sy + y * v.position[2], v.position[2]], ..*v };
                    let mut cut = Frame { size: self.size, vertices: part.vertices.iter().map(to).collect(), ..Frame::default() };
                    cut.clip(0, moved.within);
                    out.extend(cut.vertices);
                }
            }
            from = *at;
        }
        out.extend_from_slice(&self.vertices[from..]);
        std::borrow::Cow::Owned(out)
    }

    /// Puts the parts' corners among the frame's own, for a change to
    /// all of them.
    fn inline(&mut self) {
        if !self.parts.is_empty() {
            self.vertices = self.flat().into_owned();
            self.parts.clear();
        }
    }

    pub fn image(&mut self, key: u64, rect: [f32; 4]) {
        self.images.push((key, rect));
    }

    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: [f32; 4]) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy).max(0.001);
        let (nx, ny) = (-dy * width / length / 2.0, dx * width / length / 2.0);
        let vertex = |x: f32, y: f32| Vertex {
            position: [
                2.0 * x / self.size.0 as f32 - 1.0,
                1.0 - 2.0 * y / self.size.1 as f32,
                1.0,
            ],
            color,
            stroke: [0., 0., 0., -1.],
        };
        let points = [
            vertex(a[0] + nx, a[1] + ny),
            vertex(b[0] + nx, b[1] + ny),
            vertex(a[0] - nx, a[1] - ny),
            vertex(b[0] - nx, b[1] - ny),
        ];
        self.vertices.extend([
            points[0], points[1], points[2], points[2], points[1], points[3],
        ]);
    }
    /// A simple polygon filled, in pixels, its corners in order either
    /// way round: a runway, an arrow's head, an envelope. Triangulated by
    /// ear clipping (`ears`), so a concave one is filled as it is.
    pub fn polygon(&mut self, corners: &[[f32; 2]], color: [f32; 4]) {
        let point = |p: [f32; 2]| Vertex {
            position: [2.0 * p[0] / self.size.0 as f32 - 1.0, 1.0 - 2.0 * p[1] / self.size.1 as f32, 1.0],
            color,
            stroke: [0., 0., 0., -1.],
        };
        let triangles = ears(corners);
        self.vertices.extend(triangles.iter().flat_map(|t| t.map(|i| point(corners[i]))));
    }
    /// How many corners the frame has: a mark for `clip` and `part`.
    pub fn mark(&mut self) -> usize {
        self.inline();
        self.vertices.len()
    }
    /// A copy of what was drawn since `mark`, to draw again with `put`
    /// into a frame of the same size.
    pub fn part(&mut self, mark: usize) -> Part {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        self.inline();
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Part { id, size: self.size, vertices: self.vertices[mark..].into() }
    }
    /// Draws a `part` again. A part from a frame of another size is
    /// refused: its corners are in that frame's clip space.
    pub fn put(&mut self, part: &Part) -> bool {
        self.place(part, None)
    }
    /// Puts what `draw` draws, which is always the same for its `name` and
    /// `marks` in a frame of this size: drawn once, and kept until the name
    /// has other marks or another size.
    pub fn put_kept(&mut self, name: &'static str, marks: &[u32], draw: impl FnOnce(&mut Self)) {
        KEPT.with_borrow_mut(|kept| {
            let held = kept.get(name).filter(|(of, part)| of == marks && part.fits(self));
            let part = held.map(|(_, part)| part.clone()).unwrap_or_else(|| {
                let mut own = Frame::new(self.size, false);
                draw(&mut own);
                own.part(0)
            });
            self.put(&part);
            kept.insert(name, (marks.to_vec(), part));
        });
    }
    /// `put`, moved: what the GPU holds of the part stays there, so a map
    /// is dragged and zoomed at no cost until it is drawn again.
    pub fn put_moved(&mut self, part: &Part, moved: Moved) -> bool {
        self.place(part, Some(moved))
    }
    /// Puts a part of any size on this panel, turned: what the GPU holds of
    /// it stays there, and only where it lies is sent (`project_panel`).
    pub fn put_sheet(&mut self, part: &Part, t: Turned) {
        if part.vertices.is_empty() {
            return;
        }
        let (w, h) = (part.size.0 as f32, part.size.1 as f32);
        let (sin, cos) = t.angle.sin_cos();
        // The part's pixel, x right and y down, onto the panel's.
        let on = |x: f32, y: f32| {
            let (dx, dy) = ((x - t.pivot[0]) * t.scale, (y - t.pivot[1]) * t.scale);
            [t.at[0] + cos * dx - sin * dy, t.at[1] + sin * dx + cos * dy]
        };
        let (o, x, y) = (on(0.5 * w, 0.5 * h), on(w, 0.5 * h), on(0.5 * w, 0.0));
        let [left, top, wide, high] = t.within;
        let sheet = Sheet {
            panel: [x[0] - o[0], x[1] - o[1], y[0] - o[0], y[1] - o[1], o[0], o[1]],
            light: t.light,
            within: [left, top, left + wide, top + high],
            ..Sheet::default()
        };
        self.sheets.push((self.vertices.len(), part.clone(), sheet));
    }
    fn place(&mut self, part: &Part, moved: Option<Moved>) -> bool {
        if !part.fits(self) {
            return false;
        }
        self.parts.push((self.vertices.len(), part.clone(), moved));
        true
    }

    /// Cuts the triangles drawn since `mark` to the rectangle `rect`
    /// (x, y, width, height, pixels). A cut corner's colour and stroke
    /// are interpolated linearly, as the rasteriser does, so a cut
    /// shape looks as before inside the rectangle.
    pub fn clip(&mut self, mark: usize, rect: [f32; 4]) {
        self.inline();
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let [x, y, rw, rh] = rect;
        // The rectangle's edges in clip space: (axis, bound, keep above).
        let planes = [(0, 2.0 * x / w - 1.0, true), (0, 2.0 * (x + rw) / w - 1.0, false), (1, 1.0 - 2.0 * (y + rh) / h, true), (1, 1.0 - 2.0 * y / h, false)];
        let lerp = |a: &Vertex, b: &Vertex, t: f32| {
            let mix = |p: f32, q: f32| p + (q - p) * t;
            Vertex {
                position: std::array::from_fn(|i| mix(a.position[i], b.position[i])),
                color: std::array::from_fn(|i| mix(a.color[i], b.color[i])),
                stroke: std::array::from_fn(|i| mix(a.stroke[i], b.stroke[i])),
            }
        };
        let tail = self.vertices.split_off(mark);
        let within = |v: &Vertex| planes.iter().all(|&(axis, bound, above)| if above { v.position[axis] >= bound } else { v.position[axis] <= bound });
        for t in tail.chunks_exact(3) {
            // A triangle wholly inside is kept as it is.
            if t.iter().all(within) {
                self.vertices.extend_from_slice(t);
                continue;
            }
            let mut poly: Vec<Vertex> = t.to_vec();
            for &(axis, bound, above) in &planes {
                let inside = |v: &Vertex| if above { v.position[axis] >= bound } else { v.position[axis] <= bound };
                let mut out = Vec::with_capacity(poly.len() + 1);
                for i in 0..poly.len() {
                    let (a, b) = (&poly[i], &poly[(i + 1) % poly.len()]);
                    if inside(a) {
                        out.push(*a);
                    }
                    if inside(a) != inside(b) {
                        out.push(lerp(a, b, (bound - a.position[axis]) / (b.position[axis] - a.position[axis])));
                    }
                }
                poly = out;
                if poly.len() < 3 {
                    break;
                }
            }
            for i in 1..poly.len().saturating_sub(1) {
                self.vertices.extend([poly[0], poly[i], poly[i + 1]]);
            }
        }
    }

    /// Triangles with a colour at each corner, blended between them: the
    /// pause menu's map's ground. Corners in pixels, three a triangle.
    pub fn mesh(&mut self, corners: impl IntoIterator<Item = ([f32; 2], [f32; 4])>) {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        self.vertices.extend(corners.into_iter().map(|(p, color)| Vertex {
            position: [2.0 * p[0] / w - 1.0, 1.0 - 2.0 * p[1] / h, 1.0],
            color,
            stroke: [0., 0., 0., -1.],
        }));
    }
    /// Capsule stroke with analytic pixel coverage, used by the instrument fonts.
    /// Derivatives in the fragment shader keep the fringe one screen pixel wide
    /// after rotation and perspective projection. No extra render target is needed.
    pub fn smooth_line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: [f32; 4]) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy).max(0.001);
        let (ux, uy) = (dx / length, dy / length);
        let half = width * 0.5;
        let extent = half + 1.5;
        let point = |along: f32, across: f32| Vertex {
            position: [
                2. * ((a[0] + b[0]) * 0.5 + ux * along - uy * across) / self.size.0 as f32 - 1.,
                1. - 2. * ((a[1] + b[1]) * 0.5 + uy * along + ux * across) / self.size.1 as f32,
                1.,
            ],
            color,
            stroke: [along, across, length * 0.5, half],
        };
        let corners = [point(-length * 0.5 - extent, -extent),
            point(length * 0.5 + extent, -extent),
            point(-length * 0.5 - extent, extent),
            point(length * 0.5 + extent, extent)];
        self.vertices.extend([corners[0], corners[1], corners[2], corners[2], corners[1], corners[3]]);
    }

    /// Compact live Aircraft Actions panel. The caller adapts shared session
    /// rows to `ActionRow`; pause screens always take precedence.
    pub fn actions(&mut self, rows: &[ActionRow], selected: usize, crumbs: &str) {
        let scale = (self.size.1 as f32 / 800.0).clamp(0.65, 1.5);
        self.actions_at(rows, selected, crumbs, 24.0 * scale, 66.0 * scale, 360.0 * scale, scale, false);
    }

    /// The Aircraft Actions list at a place, width and scale of the
    /// caller's: the page's touch controls keep it between them. Its
    /// title, ACTIONS and `crumbs`, where the list is; a row each, half a row
    /// between groups; labels and values in ink, the focused row's value
    /// amber. `ends`: the rows are tapped (`actions_hit`), a ◄ and a ►
    /// at the ends of each row whose value is a number, the label and the
    /// value inside them; a switch's ON and OFF are tapped as they are.
    #[allow(clippy::too_many_arguments)]
    pub fn actions_at(&mut self, rows: &[ActionRow], selected: usize, crumbs: &str, x: f32, y: f32, width: f32, scale: f32, ends: bool) {
        if self.paused || rows.is_empty() {
            return;
        }
        let line = 30.0 * scale;
        // One text size, labels, values and the title alike.
        let ts = if self.text_size > 0.0 { self.text_size } else { 8.0 * scale };
        let advance = 7.0 * ts / 8.0;
        const INK: [f32; 4] = [0.91, 0.94, 0.97, 1.0];
        const DIM: [f32; 4] = [0.58, 0.67, 0.75, 1.0];
        const GOLD: [f32; 4] = [1.0, 0.73, 0.34, 1.0];
        self.rect(x, y, width, actions_lines(rows) * line, [0.035, 0.055, 0.078, 0.92]);
        self.text(x + 16.0 * scale, y + 14.0 * scale, ts, "ACTIONS", INK);
        let crumb = format!("/ {}", lang::say(crumbs));
        self.said(x + 16.0 * scale + Font::DepartureMono.width("ACTIONS", ts) + advance, y + 14.0 * scale, ts, &crumb, DIM);
        for (i, at) in actions_tops(rows, y, scale).into_iter().enumerate() {
            let ActionRow { label, value, note, dim, .. } = rows[i];
            let (label, shown, note) = (lang::say(label), lang::say(value), lang::say(note));
            // Inside the ends' ◄ and ►, where they are drawn.
            let arrows = ends && !matches!(value, "on" | "off" | "");
            let inset = if arrows { 2.0 * advance } else { 0.0 };
            let (x, width) = (x + inset, width - 2.0 * inset);
            if i == selected {
                self.rect(x - inset + 6.0 * scale, at - 7.0 * scale, width + 2.0 * inset - 12.0 * scale, line - 2.0 * scale, [0.118, 0.169, 0.22, 1.0]);
                self.rect(x - inset + 6.0 * scale, at - 7.0 * scale, 3.0 * scale, line - 2.0 * scale, GOLD);
            }
            if arrows {
                self.text(x - inset + 16.0 * scale, at, ts, "◄", DIM);
                self.text(x + width + inset - 16.0 * scale - advance, at, ts, "►", DIM);
            }
            // A label that would run into its value is cut short: only in
            // a list narrower than its labels and values need.
            // On and off as a switch; anything else as it reads.
            let switch = matches!(value, "on" | "off");
            let value_width = if switch { switch_width(ts) } else { font::display_chars(&shown).count() as f32 * advance };
            let room = width - 41.0 * scale - value_width;
            let fits = (room / advance).max(0.0) as usize;
            let label: String = font::display_chars(&label).take(fits).collect();
            self.said(x + 16.0 * scale, at, ts, &label, INK);
            if switch {
                self.switch(x + width - 16.0 * scale, at, ts, value == "on");
            } else {
                self.said(x + width - 16.0 * scale - value_width, at, ts, &shown, if i == selected { GOLD } else if dim { DIM } else { INK });
            }
            // The word stands between them, where there is room for it.
            let wide = font::display_chars(&note).count() as f32 * advance;
            let room = width - 32.0 * scale - value_width - (label.chars().count() + 1) as f32 * advance;
            if !note.is_empty() && wide + advance <= room {
                self.said(x + width - 16.0 * scale - value_width - advance - wide, at, ts, &note, DIM);
            }
        }
    }
    /// An on-off switch, ON | OFF, ending at `right`, its letters' top
    /// at `y`, `size` their cap height: the side it is on lit, dark
    /// letters on ink, the other dim, in a thin outline. Its width.
    pub fn switch(&mut self, right: f32, y: f32, size: f32, on: bool) -> f32 {
        let u = size / 8.0;
        let pad = 4.0 * u;
        let [w_on, w_off] = SWITCH.map(|side| Font::DepartureMono.width(side, size) + 2.0 * pad);
        let (x, top, h) = (right - w_on - w_off, y - 2.0 * u, size + 4.0 * u);
        let edge = [0.227, 0.29, 0.353, 1.0];
        let (lit_x, lit_w) = if on { (x, w_on) } else { (x + w_on, w_off) };
        self.rect(lit_x, top, lit_w, h, [0.91, 0.94, 0.97, 1.0]);
        for [a, b] in [[[x, top], [right, top]], [[x, top + h], [right, top + h]], [[x, top], [x, top + h]], [[right, top], [right, top + h]]] {
            self.line(a, b, u, edge);
        }
        let (dark, dim) = ([0.043, 0.067, 0.094, 1.0], [0.42, 0.49, 0.56, 1.0]);
        self.text(x + pad, y, size, SWITCH[0], if on { dark } else { dim });
        self.text(x + w_on + pad, y, size, SWITCH[1], if on { dim } else { dark });
        w_on + w_off
    }
    pub fn text(&mut self, x: f32, y: f32, size: f32, text: &str, color: [f32; 4]) {
        Font::DepartureMono.draw(self, x, y, size, text, color);
    }

    /// Draws a text that is in the player's language, as a word or a line of one is (`lang::say`).
    pub fn said(&mut self, x: f32, y: f32, size: f32, text: &str, color: [f32; 4]) {
        // At 11 ppem Departure Mono has an eight-pixel cap and seven-pixel advance.
        let pixel = size / 8.0;
        let mut at = x;
        for c in font::display_chars(text) {
            for (y_offset, bytes) in glyph(c).chunks_exact(2).enumerate() {
                let mut row = u16::from_le_bytes([bytes[0], bytes[1]]);
                while row != 0 {
                    let start = row.trailing_zeros();
                    let length = (row >> start).trailing_ones();
                    self.rect(at + start as f32 * pixel, y + (y_offset as f32 - 3.0) * pixel,
                              length as f32 * pixel, pixel, color);
                    row &= !(((1u32 << length) - 1) << start) as u16;
                }
            }
            at += 7.0 * pixel;
        }
    }
}

/// Departure Mono's glyph for `c`, as `font/rasterize.py` wrote it; `?`
/// for a character the font has none of, which `missing_glyphs` and the
/// build (`//render:glyphs_checked`) keep from being drawn.
fn glyph(c: char) -> &'static [u8] {
    let records = glyph_records();
    let index = glyph_index(c).unwrap_or_else(|| glyph_index('?').unwrap());
    &records[index][4..]
}

fn glyph_records() -> &'static [[u8; 34]] {
    const FONT: &[u8] = include_bytes!("../font/glyphs.bin");
    FONT.as_chunks::<34>().0
}

fn glyph_index(c: char) -> Option<usize> {
    glyph_records()
        .binary_search_by_key(&(c as u32), |r| u32::from_le_bytes(r[..4].try_into().unwrap()))
        .ok()
}

/// The characters of `text` that the menus' font (`Frame::text`) has no
/// glyph for, as they are drawn: upper case. A space or a line's end is
/// not drawn and never missing.
pub fn missing_glyphs(text: &str) -> Vec<char> {
    let mut missing: Vec<char> = font::display_chars(text)
        .filter(|&c| c != '\n' && glyph_index(c).is_none())
        .collect();
    missing.dedup();
    missing
}

pub(crate) struct Overlay {
    pipeline: wgpu::RenderPipeline,
    image_pipeline: wgpu::RenderPipeline,
    images: std::collections::HashMap<u64, wgpu::BindGroup>,
    /// Draws a panel's sheets.
    sheet_pipeline: wgpu::RenderPipeline,
    background: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    scene: Option<(
        wgpu::TextureView,
        wgpu::BindGroup,
        wgpu::TextureView,
        wgpu::BindGroup,
        (u32, u32),
    )>,
    pub(crate) frozen: bool,
    frame: Frame,
    /// The triangles of a frame on the GPU, and whether they are those of
    /// `frame`: a menu at rest, with its map, is not sent again each frame.
    buffer: Option<wgpu::Buffer>,
    sent: bool,
    /// The parts' triangles on the GPU, by the part: those the last
    /// frame put.
    parts: std::collections::HashMap<u64, wgpu::Buffer>,
    /// Where what is drawn goes, an instance each: the frame's own, which
    /// stays, then each of its parts; and what the buffer has.
    places: Option<(Vec<[f32; 4]>, wgpu::Buffer)>,
}
impl Overlay {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shared UI"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("UI scene"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let bg_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("UI background"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let ui_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("UI"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x4,2=>Float32x4];
        let place = wgpu::vertex_attr_array![3=>Float32x4];
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        }), Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<[f32; 4]>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &place,
        })];
        let make = |entry: &str, ui: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(if ui { &ui_layout } else { &bg_layout }),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(if ui { "text_vertex" } else { "screen" }),
                    compilation_options: Default::default(),
                    buffers: if ui { &buffers } else { &[] },
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: ui.then_some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let image_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("UI image"),
            layout: Some(&bg_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("text_vertex"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("image_pixel"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sheet_place = wgpu::vertex_attr_array![3=>Float32x4,4=>Float32x4,5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4];
        let sheet_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        }), Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Sheet>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &sheet_place,
        })];
        let sheet_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("UI sheet"),
            layout: Some(&ui_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("sheet_vertex"),
                compilation_options: Default::default(),
                buffers: &sheet_buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("sheet_ink"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            sheet_pipeline,
            pipeline: make("ink", true),
            image_pipeline,
            images: Default::default(),
            background: make("copy_scene", false),
            blur: make("blur_scene", false),
            layout,
            scene: None,
            frozen: false,
            frame: Frame::default(),
            buffer: None,
            sent: false,
            parts: std::collections::HashMap::new(),
            places: None,
        }
    }
    pub fn image(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: u64,
        size: (u32, u32),
        rgba: &[u8],
    ) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("UI thumbnail"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.0 * 4),
                rows_per_image: Some(size.1),
            },
            texture.size(),
        );
        let view = texture.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("UI thumbnail"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        self.images.insert(key, group);
    }
    pub fn scene(
        &mut self,
        device: &wgpu::Device,
        size: (u32, u32),
        format: wgpu::TextureFormat,
    ) -> wgpu::TextureView {
        if self.scene.as_ref().is_none_or(|s| s.4 != size) {
            let texture = || {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("UI scene capture"),
                        size: wgpu::Extent3d {
                            width: size.0,
                            height: size.1,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            let group = |view: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &self.layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    }],
                })
            };
            let (scene, blurred) = (texture(), texture());
            self.scene = Some((
                scene.clone(),
                group(&scene),
                blurred.clone(),
                group(&blurred),
                size,
            ));
            self.frozen = false;
        }
        self.scene.as_ref().unwrap().0.clone()
    }
    /// Takes the next frame to draw. Its triangles go to the GPU again
    /// only if they differ from the last frame's.
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    pub fn set_frame(&mut self, frame: Frame) {
        let last = std::mem::replace(&mut self.frame, frame);
        if bytemuck::cast_slice::<Vertex, u8>(&last.vertices) != bytemuck::cast_slice::<Vertex, u8>(&self.frame.vertices) {
            self.sent = false;
        }
    }

    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
    ) {
        let Some((_, scene, blurred, frozen, _)) = &self.scene else {
            return;
        };
        let background = |encoder: &mut wgpu::CommandEncoder,
                          target,
                          pipeline: &wgpu::RenderPipeline,
                          group: &wgpu::BindGroup| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("UI backdrop"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        };
        if self.frame.paused && !self.frozen {
            background(encoder, blurred, &self.blur, scene);
        }
        background(
            encoder,
            output,
            &self.background,
            if self.frame.paused { frozen } else { scene },
        );
        self.frozen = self.frame.paused;
        let put = || self.frame.parts.iter().map(|(_, p, _)| p).chain(self.frame.sheets.iter().map(|(_, p, _)| p));
        self.parts.retain(|id, _| put().any(|p| p.id == *id));
        for part in put() {
            self.parts.entry(part.id).or_insert_with(|| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("UI part"),
                    contents: bytemuck::cast_slice(&part.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                })
            });
        }
        let size = self.frame.size;
        let wanted: Vec<[f32; 4]> = std::iter::once(STILL).chain(self.frame.parts.iter().map(|(_, _, moved)| moved.map_or(STILL, |m| m.clip_space(size)))).collect();
        if self.places.as_ref().is_none_or(|(had, _)| *had != wanted) {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("UI places"),
                contents: bytemuck::cast_slice(&wanted),
                usage: wgpu::BufferUsages::VERTEX,
            });
            self.places = Some((wanted, buffer));
        }
        let places = &self.places.as_ref().unwrap().1;
        let sheets = (!self.frame.sheets.is_empty()).then(|| {
            let lie: Vec<Sheet> = self.frame.sheets.iter().map(|(.., s)| *s).collect();
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("UI sheets"),
                contents: bytemuck::cast_slice(&lie),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        if !self.frame.vertices.is_empty() || !self.frame.parts.is_empty() {
            let own = (!self.frame.vertices.is_empty()).then(|| {
                let bytes: &[u8] = bytemuck::cast_slice(&self.frame.vertices);
                self.buffer.take_if(|buffer| buffer.size() < bytes.len() as u64);
                let buffer = &*self.buffer.get_or_insert_with(|| {
                    self.sent = false;
                    device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("UI text"),
                        size: (bytes.len() as u64).next_power_of_two(),
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                });
                if !std::mem::replace(&mut self.sent, true) {
                    queue.write_buffer(buffer, 0, bytes);
                }
                buffer
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("UI"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: output,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(1, places.slice(..));
            // The frame's own corners, with each part drawn in its place.
            let mut from = 0;
            if let Some(sheets) = &sheets {
                for (n, (at, part, _)) in self.frame.sheets.iter().enumerate() {
                    if let Some(own) = own
                        && *at > from
                    {
                        pass.set_pipeline(&self.pipeline);
                        pass.set_vertex_buffer(0, own.slice(..));
                        pass.set_vertex_buffer(1, places.slice(..));
                        pass.draw(from as u32..*at as u32, 0..1);
                    }
                    if n == 0 || *at > from {
                        pass.set_pipeline(&self.sheet_pipeline);
                        pass.set_vertex_buffer(1, sheets.slice(..));
                    }
                    from = *at;
                    pass.set_vertex_buffer(0, self.parts[&part.id].slice(..));
                    pass.draw(0..part.vertices.len() as u32, n as u32..n as u32 + 1);
                }
                pass.set_pipeline(&self.pipeline);
                pass.set_vertex_buffer(1, places.slice(..));
            }
            for (n, (at, part)) in self.frame.parts.iter().map(|(at, p, m)| (*at, Some((p, m)))).chain([(self.frame.vertices.len(), None)]).enumerate() {
                if let Some(own) = own
                    && at > from
                {
                    pass.set_vertex_buffer(0, own.slice(..));
                    pass.draw(from as u32..at as u32, 0..1);
                }
                from = at;
                if let Some((part, moved)) = part {
                    let n = n as u32 + 1;
                    if let Some(Moved { within: [x, y, w, h], .. }) = *moved {
                        // Whole pixels, and none off the frame.
                        let (x0, y0) = (x.max(0.0).round().min(size.0 as f32) as u32, y.max(0.0).round().min(size.1 as f32) as u32);
                        let (x1, y1) = ((x + w).round().clamp(x0 as f32, size.0 as f32) as u32, (y + h).round().clamp(y0 as f32, size.1 as f32) as u32);
                        pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
                    }
                    pass.set_vertex_buffer(0, self.parts[&part.id].slice(..));
                    pass.draw(0..part.vertices.len() as u32, n..n + 1);
                    if moved.is_some() {
                        pass.set_scissor_rect(0, 0, size.0, size.1);
                    }
                }
            }
        }
        for (key, [x, y, w, h]) in &self.frame.images {
            let Some(group) = self.images.get(key) else {
                continue;
            };
            let v = |x: f32, y: f32, u: f32, v: f32| Vertex {
                position: [
                    2.0 * x / self.frame.size.0 as f32 - 1.0,
                    1.0 - 2.0 * y / self.frame.size.1 as f32,
                    1.0,
                ],
                color: [u, v, 0.0, 1.0],
                stroke: [0., 0., 0., -1.],
            };
            let vertices = [
                v(*x, *y, 0.0, 0.0),
                v(x + w, *y, 1.0, 0.0),
                v(*x, y + h, 0.0, 1.0),
                v(*x, y + h, 0.0, 1.0),
                v(x + w, *y, 1.0, 0.0),
                v(x + w, y + h, 1.0, 1.0),
            ];
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("UI image rectangle"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("UI thumbnail"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: output,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.image_pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.set_vertex_buffer(1, places.slice(..));
            pass.draw(0..6, 0..1);
        }
    }
}
const SHADER: &str = r#"
struct Text { @builtin(position) position: vec4f, @location(0) color: vec4f, @location(1) stroke: vec4f }
@vertex fn text_vertex(@location(0) at: vec3f, @location(1) color: vec4f, @location(2) stroke: vec4f, @location(3) place: vec4f) -> Text { return Text(vec4f(at.xy*place.xy+place.zw*at.z,0,at.z),color,stroke); }
@fragment fn image_pixel(in: Text) -> @location(0) vec4f { return read(vec2i(in.color.xy*vec2f(textureDimensions(scene)))); }
@fragment fn ink(in: Text) -> @location(0) vec4f {
    let d = length(vec2f(max(abs(in.stroke.x) - in.stroke.z, 0.), in.stroke.y)) - in.stroke.w;
    let coverage = clamp(0.5 - d / max(fwidth(d), 0.0001), 0., 1.);
    return vec4f(in.color.rgb, in.color.a * select(1., coverage, in.stroke.w >= 0.));
}
struct Laid { @builtin(position) position: vec4f, @location(0) color: vec4f, @location(1) stroke: vec4f, @location(2) at: vec2f, @location(3) @interpolate(flat) within: vec4f }
@vertex fn sheet_vertex(@location(0) at: vec3f, @location(1) color: vec4f, @location(2) stroke: vec4f,
    @location(3) turn: vec4f, @location(4) off: vec4f, @location(5) x: vec4f, @location(6) y: vec4f, @location(7) o: vec4f, @location(8) within: vec4f) -> Laid {
    let p = x.xyz * at.x + y.xyz * at.y + o.xyz;
    let lit = color.rgb * off.z;
    let ink = mix(lit, vec3f(dot(lit, vec3f(0.2126, 0.7152, 0.0722))), off.w);
    return Laid(vec4f(p.xy, 0., p.z), vec4f(ink, color.a), stroke, turn.xy * at.x + turn.zw * at.y + off.xy, within);
}
@fragment fn sheet_ink(in: Laid) -> @location(0) vec4f {
    let d = length(vec2f(max(abs(in.stroke.x) - in.stroke.z, 0.), in.stroke.y)) - in.stroke.w;
    let coverage = clamp(0.5 - d / max(fwidth(d), 0.0001), 0., 1.);
    let inside = all(in.at >= in.within.xy) && all(in.at <= in.within.zw);
    return vec4f(in.color.rgb, select(0., in.color.a * select(1., coverage, in.stroke.w >= 0.), inside));
}
@group(0) @binding(0) var scene: texture_2d<f32>;
@vertex fn screen(@builtin(vertex_index) i: u32)->@builtin(position) vec4f { let p=array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3)); return vec4f(p[i],0,1); }
fn read(at: vec2i)->vec4f { return textureLoad(scene,clamp(at,vec2i(0),vec2i(textureDimensions(scene))-1),0); }
@fragment fn copy_scene(@builtin(position) at: vec4f)->@location(0) vec4f { return read(vec2i(at.xy)); }
@fragment fn blur_scene(@builtin(position) at: vec4f)->@location(0) vec4f {
 var color=vec4f(0); var weight=0.0;
 for(var y=-4;y<=4;y++) { for(var x=-4;x<=4;x++) { let w=exp(-f32(x*x+y*y)/8.0); color+=w*read(vec2i(at.xy)+vec2i(x,y)*2); weight+=w; } }
 return color/weight;
}
"#;

/// A row of the Aircraft Actions list.
#[derive(Clone, Copy, Debug)]
pub struct ActionRow<'a> {
    pub label: &'a str,
    pub value: &'a str,
    /// A small word before the value: how it stands.
    pub note: &'a str,
    /// The value is not in use now.
    pub dim: bool,
    /// Half a row stands between groups.
    pub group: u8,
}

/// The Aircraft Actions list's height in rows (`Frame::actions_at`):
/// its rows, the title's two, and half a row between groups.
/// Where each row of the Aircraft Actions list drawn at `y` and `scale`
/// (`Frame::actions_at`) has its text's top: under the title, a row
/// each, half a row between groups.
pub fn actions_tops(rows: &[ActionRow], y: f32, scale: f32) -> Vec<f32> {
    let line = 30.0 * scale;
    let mut at = y + 1.5 * line;
    let mut out = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        if i > 0 && rows[i - 1].group != row.group {
            at += 0.5 * line;
        }
        out.push(at);
        at += line;
    }
    out
}

/// What a tap at (`px`, `py`) does to the Aircraft Actions list drawn at
/// `x`, `y`, `width` and `scale`, its text `ts` high (`Frame::actions_at`):
/// the row it is on, and which way. On a switch's ON 1, on its OFF -1;
/// on a number's row its left quarter (its ◄) -1, its right quarter (its
/// ►) 1; else 0. A row is as tall as its highlight.
pub fn actions_hit(rows: &[ActionRow], (x, y, width, scale): (f32, f32, f32, f32), ts: f32, (px, py): (f32, f32)) -> Option<(usize, i32)> {
    if px < x || px >= x + width {
        return None;
    }
    let line = 30.0 * scale;
    let row = actions_tops(rows, y, scale).iter().position(|&at| py >= at - 7.0 * scale && py < at - 7.0 * scale + line)?;
    if matches!(rows[row].value, "on" | "off") {
        // The switch's two halves, as `Frame::switch` draws them.
        let right = x + width - 16.0 * scale;
        let off = right - Font::DepartureMono.width(SWITCH[1], ts) - ts;
        let on = right - switch_width(ts);
        let way = if (on..off).contains(&px) {
            1
        } else if (off..right).contains(&px) {
            -1
        } else {
            0
        };
        return Some((row, way));
    }
    let way = if px < x + width / 4.0 {
        -1
    } else if px >= x + 3.0 * width / 4.0 {
        1
    } else {
        0
    };
    Some((row, way))
}

pub fn actions_lines(rows: &[ActionRow]) -> f32 {
    let gaps = rows.windows(2).filter(|w| w[0].group != w[1].group).count();
    rows.len() as f32 + 2.0 + 0.5 * gaps as f32
}

/// A simple polygon's triangles, as indices of its corners: ear
/// clipping, which cuts off, one at a time, a corner whose triangle turns
/// the polygon's way and holds no other corner. A polygon of n corners
/// gives n - 2; a degenerate one (fewer than three corners, or all in a
/// line) what it can.
pub fn ears(corners: &[[f32; 2]]) -> Vec<[usize; 3]> {
    let n = corners.len();
    // A round face, the most of what is drawn: every corner is an ear, and
    // the first is cut off each time.
    if n > 3 && convex(corners) {
        return (0..n - 3).map(|i| [n - 1, i, i + 1]).chain([[n - 3, n - 2, n - 1]]).collect();
    }
    // The same few outlines in every frame.
    CUT.with_borrow_mut(|cut| {
        if let Some((_, triangles)) = cut.iter().find(|(of, _)| of == corners) {
            return triangles.clone();
        }
        let triangles = clipped(corners);
        if cut.len() == OUTLINES {
            cut.pop_front();
        }
        cut.push_back((corners.to_vec(), triangles.clone()));
        triangles
    })
}

thread_local! {
    /// What `Frame::put_kept` holds by name, each with its marks.
    static KEPT: std::cell::RefCell<std::collections::HashMap<&'static str, (Vec<u32>, Part)>> = std::cell::RefCell::default();
}

/// How many outlines that are not convex are kept with their triangles:
/// chosen, more than an instrument panel has.
const OUTLINES: usize = 16;

thread_local! {
    /// The outlines cut last, and their triangles (`ears`).
    static CUT: std::cell::RefCell<std::collections::VecDeque<(Vec<[f32; 2]>, Vec<[usize; 3]>)>> = const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

/// Whether the corners turn one way only, once round.
fn convex(corners: &[[f32; 2]]) -> bool {
    let n = corners.len();
    let side = |i: usize| {
        let (a, b) = (corners[i % n], corners[(i + 1) % n]);
        [b[0] - a[0], b[1] - a[1]]
    };
    let turn = |i: usize| {
        let (a, b) = (side(i), side(i + 1));
        a[0] * b[1] - a[1] * b[0]
    };
    let way = turn(0);
    // Once round, the sides go from left to right once.
    let right = |i: usize| side(i)[0] > 0.0 || (side(i)[0] == 0.0 && side(i)[1] > 0.0);
    (0..n).all(|i| turn(i) * way > 0.0) && (0..n).filter(|&i| !right(i) && right(i + 1)).count() == 1
}

/// `ears` of any polygon.
fn clipped(corners: &[[f32; 2]]) -> Vec<[usize; 3]> {
    let cross = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    // Twice the signed area: which way round the corners go.
    let area: f32 = (0..corners.len()).map(|i| {
        let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
        a[0] * b[1] - b[0] * a[1]
    }).sum();
    let way = if area < 0.0 { -1.0 } else { 1.0 };
    let mut left: Vec<usize> = (0..corners.len()).collect();
    let mut out = Vec::new();
    while left.len() > 3 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (corners[left[(i + n - 1) % n]], corners[left[i]], corners[left[(i + 1) % n]]);
            if cross(a, b, c) * way <= 0.0 {
                return false;
            }
            // No other corner within it, edges included.
            left.iter().all(|&j| {
                let p = corners[j];
                p == a || p == b || p == c || !(cross(a, b, p) * way >= 0.0 && cross(b, c, p) * way >= 0.0 && cross(c, a, p) * way >= 0.0)
            })
        });
        // None: corners in a line, or a polygon that crosses itself.
        let i = ear.unwrap_or(0);
        out.push([left[(i + n - 1) % n], left[i], left[(i + 1) % n]]);
        left.remove(i);
    }
    if left.len() == 3 {
        out.push([left[0], left[1], left[2]]);
    }
    out
}

#[cfg(test)]
mod polygon_tests {
    /// A round face is cut as any polygon is, and so is a star, whose sides
    /// go round twice.
    #[test]
    fn a_convex_polygon_is_cut_the_same_at_once() {
        for n in [4, 5, 24, 64] {
            for way in [1.0, -1.0_f32] {
                let around = |turns: usize| (0..n).map(move |i| (way * (i * turns) as f32 / n as f32 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| [80.0 + 31.0 * c, 90.0 + 31.0 * s]).collect::<Vec<_>>();
                assert!(super::convex(&around(1)), "{n}");
                assert_eq!(super::ears(&around(1)), super::clipped(&around(1)), "{n}");
                assert!(n != 5 || !super::convex(&around(2)));
            }
        }
    }

    /// The area of the triangles is the polygon's, a concave L and a
    /// convex envelope either way round.
    #[test]
    fn ears_cover_the_polygon() {
        let area = |c: &[[f32; 2]]| (0..c.len()).map(|i| c[i][0] * c[(i + 1) % c.len()][1] - c[(i + 1) % c.len()][0] * c[i][1]).sum::<f32>().abs() / 2.0;
        let shape_l = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]];
        let envelope = [[35.0, 1500.0], [35.0, 1950.0], [41.0, 2550.0], [47.3, 2550.0], [47.3, 1500.0]];
        let mut reversed = shape_l;
        reversed.reverse();
        for corners in [&shape_l[..], &reversed[..], &envelope[..]] {
            let triangles = super::ears(corners);
            assert_eq!(triangles.len(), corners.len() - 2);
            let sum: f32 = triangles.iter().map(|t| area(&t.map(|i| corners[i]))).sum();
            assert!((sum - area(corners)).abs() < 1e-3 * area(corners), "{sum} for {}", area(corners));
        }
    }
}

#[cfg(test)]
mod glyph_tests {
    /// The glyphs drawn by hand into the font (`font/rasterize.py`,
    /// `EXTRA`) are there, and drawn: no `?` in their place.
    #[test]
    fn the_controls_glyphs_are_in_the_font() {
        assert!(super::missing_glyphs("↔ ↺ ○ ● ≡ '").is_empty());
        for c in ['↔', '↺', '○', '●', '≡', '\''] {
            assert_ne!(super::glyph(c), super::glyph('?'), "{c}");
        }
    }
}

#[cfg(all(test, feature = "naga"))]
mod tests {
    #[test]
    fn uppercase_labels_have_the_same_geometry_and_width_as_uppercase_input() {
        use super::{Font, Frame};
        for font in [Font::DepartureMono, Font::Dial, Font::Display] {
            let draw = |label| {
                let mut frame = Frame::default();
                font.centered(&mut frame, 80., 10., 12., label, [1.; 4]);
                frame.vertices.into_iter().map(|v| v.position).collect::<Vec<_>>()
            };
            for (label, expected) in [("Flight actions", "FLIGHT ACTIONS"), ("Straße", "STRASSE")] {
                assert_eq!(font.width(label, 12.), font.width(expected, 12.));
                assert_eq!(draw(label), draw(expected));
            }
        }
    }

    /// What is kept is drawn once for its marks and size, between what is
    /// drawn before and after it, and a panel of it projects as if drawn.
    #[test]
    fn what_is_kept_is_drawn_once() {
        use super::Frame;
        let drawn = std::cell::Cell::new(0);
        let square = |f: &mut Frame, x: f32| f.rect(x, 20., 30., 10., [x / 100., 1., 1., 1.]);
        let panel = |size, mark: u32, kept: bool| {
            let mut f = Frame::new(size, false);
            square(&mut f, 5.);
            let still = |f: &mut Frame| square(f, mark as f32);
            if kept {
                f.put_kept("square", &[mark], |f| {
                    drawn.set(drawn.get() + 1);
                    still(f);
                });
            } else {
                still(&mut f);
            }
            square(&mut f, 60.);
            let mut out = Frame::new((640, 480), false);
            out.project_panel(f, glam::vec3(0.1, 0.0, -1.0), glam::Quat::from_rotation_y(0.2), 0.01, 1.2);
            out.corners()
        };
        for (size, mark, times) in [((200, 100), 40, 1), ((200, 100), 40, 1), ((200, 100), 50, 2), ((300, 100), 50, 3), ((300, 100), 50, 3)] {
            assert_eq!(panel(size, mark, true), panel(size, mark, false));
            assert_eq!(drawn.get(), times);
        }
    }

    /// A part moved goes where its pixels would, and is cut to its rectangle.
    #[test]
    fn a_part_is_drawn_moved_scaled_and_cut() {
        use super::{Frame, Moved};
        let frame = || Frame { size: (200, 100), ..Frame::default() };
        let of = |x, y, w, h| {
            let mut f = frame();
            f.rect(x, y, w, h, [1.; 4]);
            f
        };
        let bounds = |f: &Frame| {
            let at: Vec<[f32; 2]> = f.corners().iter().map(|c| [(c.0[0] / c.0[2] + 1.0) * 100.0, (1.0 - c.0[1] / c.0[2]) * 50.0]).collect();
            [0, 1].map(|i| (at.iter().map(|p| p[i]).fold(f32::INFINITY, f32::min).round(), at.iter().map(|p| p[i]).fold(f32::NEG_INFINITY, f32::max).round()))
        };
        let part = of(10., 20., 30., 10.).part(0);
        let mut moved = frame();
        assert!(moved.put_moved(&part, Moved { scale: 2.0, by: [5.0, -10.0], within: [0., 0., 70., 100.] }));
        assert_eq!(bounds(&moved), bounds(&of(25., 30., 45., 20.)));
    }

    #[test]
    fn shared_overlay_shader_validates() {
        let module = naga::front::wgsl::parse_str(super::SHADER).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
    }
}
