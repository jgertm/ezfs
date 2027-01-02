//! The playable aircraft as they stand parked: README.md.

#[cfg(test)]
mod closed;
mod foil;
#[cfg(test)]
mod outline;
mod rod;
mod simplify;
mod soup;
mod surface;

use std::collections::BTreeMap;

use glam::{Vec2, Vec3};
use landmark_format::mesh::{FaceVertex, Faces, Section};
use serde::{Deserialize, Serialize};

use foil::{Foil, Way};
use simplify::{Mesh, simplified};
use soup::{Face, Soup, bounds};
use surface::{Body, Builder, Intake, Painted, Windows, joined};

/// The finishes of a shape: `landmark_format::mesh::material`. A livery
/// replaces the first six (`Livery::paint`).
pub mod finish {
    use landmark_format::mesh::material;

    pub const BASE: u8 = material::AIRLINER_WHITE;
    pub const ACCENT: u8 = material::AIRLINER_RED;
    pub const TRIM: u8 = material::AIRLINER_NAVY;
    pub const BELLY: u8 = material::AIRLINER_TEAL;
    pub const CABIN: u8 = material::AIRLINER_CABIN;
    pub const REGIONAL: u8 = material::REGIONAL_CABIN;
    pub const GREY: u8 = material::AIRLINER_GREY;
    pub const METAL: u8 = material::AIRCRAFT_METAL;
    pub const STEEL: u8 = material::GALVANIZED_STEEL;
    pub const GLASS: u8 = material::UNLIT_GLAZING;
    pub const DARK: u8 = material::REGIONAL_ROOF + 5;
}

/// How far the finest level of an aircraft as wide as a 737 is from the
/// playable model, m. A narrower one's are as much finer.
const FINEST: f64 = 0.02;

/// A level that is a skin over the parts, for an aircraft as wide as a 737.
struct Skin {
    /// How far it is from the playable model, m.
    tolerance: f64,
    /// The places round an engine, 0 where it is measured (`whole`), and round
    /// a thin part.
    engine: usize,
    rod: usize,
    /// Those round a wheel, if it has wheels; and whether each has a hub.
    wheel: usize,
    hubs: bool,
    /// Those round the fuselage where it is a few rings, without paint finer
    /// than its glass. 0 for its measured surface, with windows and stripes.
    rings: usize,
    /// How wide paint is that the fuselage shows, of the tolerance, and how
    /// much its lines count for against the surface: a stripe that is gone
    /// from one level to the next is seen, also where it is thinner than a
    /// pixel.
    paint: f32,
    lines: f64,
    /// Whether the engines and the fairings are measured surfaces too, with
    /// the wheels in the fairings.
    whole: bool,
    /// Whether an engine has a throat.
    throat: bool,
    /// The places along a wing's chord between its edges: where the slat
    /// ends, and the thickest place.
    chord: &'static [f32],
}

/// The levels after the finest: choices, by how many pixels a part has
/// where the level is drawn.
const SKINS: [Skin; 5] = [
    Skin { tolerance: 0.05, engine: 0, rod: 6, wheel: 8, hubs: true, rings: 0, paint: 0.35, lines: 1.5, whole: true, throat: true, chord: &[0.13, 0.5] },
    Skin { tolerance: 0.12, engine: 0, rod: 4, wheel: 6, hubs: false, rings: 0, paint: 0.35, lines: 1.5, whole: true, throat: true, chord: &[0.13, 0.5] },
    Skin { tolerance: 0.3, engine: 0, rod: 4, wheel: 4, hubs: false, rings: 0, paint: 0.35, lines: 1.5, whole: true, throat: false, chord: &[0.13] },
    Skin { tolerance: 0.8, engine: 6, rod: 4, wheel: 4, hubs: false, rings: 0, paint: 0.2, lines: 3.0, whole: false, throat: false, chord: &[0.3] },
    Skin { tolerance: 2.0, engine: 4, rod: 4, wheel: 0, hubs: false, rings: 4, paint: 0.8, lines: 0.5, whole: false, throat: false, chord: &[0.3] },
];
const WIDE: f64 = 3.76;

/// How far the finest level's triangles may be from the playable model's, as
/// a share of the level's tolerance: the simplifier's measure is a mean.
const FINE: f64 = 0.35;
/// The same for the rings and the wings' sections of the other levels, and
/// for their fuselage.
const SMOOTH: f64 = 0.4;
const BODY: f64 = 0.5;
/// How much the lines between two finishes count for at the finest level.
const LINES: f64 = 0.5;

/// What a side sees of the sky, by how much its normal points up: chosen.
pub fn sky(up: f32) -> f32 {
    (0.6 + 0.4 * up).clamp(0.25, 1.0)
}

/// The paint of a parked aircraft: a finish for the body, the tail and the
/// stripes, the lower stripes, and the belly; and whether its cabin is lit.
#[derive(Clone, Copy, Debug)]
pub struct Livery {
    pub base: u8,
    pub accent: u8,
    pub trim: u8,
    pub belly: u8,
    pub lit: bool,
}

impl Livery {
    /// The finish of each paint of a shape, in place of the shape's own.
    pub fn paint(&self) -> Vec<[u8; 2]> {
        let lit = |cabin: u8| [cabin, cabin + u8::from(self.lit)];
        let paints = [[finish::BASE, self.base], [finish::ACCENT, self.accent], [finish::TRIM, self.trim], [finish::BELLY, self.belly], lit(finish::CABIN), lit(finish::REGIONAL)];
        paints.into_iter().filter(|[from, to]| from != to).collect()
    }
}

/// What a stand needs to know of an aircraft. Lengths are along the ground,
/// forward of the main wheels, m.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Size {
    pub length: f32,
    pub span: f32,
    pub height: f32,
    /// The tip of the nose, and the nose wheel.
    pub nose: f32,
    pub nose_gear: f32,
    /// Between the main wheels.
    pub track: f32,
    /// Of the fuselage.
    pub width: f32,
    /// The first door on the left that people use, if it has one: how far
    /// forward its middle is, and the height of its sill.
    pub door: Option<[f32; 2]>,
    /// What it covers of the ground, as convex outlines: forward and left.
    pub outline: Vec<Vec<[f32; 2]>>,
}

/// An aircraft at each level, in the paint that a livery replaces.
pub struct Shape {
    pub size: Size,
    pub levels: Vec<(f64, Faces)>,
}

/// The finish of a playable model's material, by its name.
fn finish_of(node: &str, material: &str) -> u8 {
    let has = |words: &[&str]| words.iter().any(|w| material.contains(w));
    match material {
        "grey" if node == "fuselage" => finish::BELLY,
        _ if has(&["accent", "tail"]) => finish::ACCENT,
        _ if has(&["trim_grey"]) => finish::DARK,
        _ if has(&["trim"]) => finish::TRIM,
        _ if has(&["white", "light", "clear"]) => finish::BASE,
        _ if has(&["glass"]) => finish::GLASS,
        _ if has(&["metal", "aluminium"]) => finish::METAL,
        _ if has(&["steel"]) => finish::STEEL,
        "grey" | "duct" => finish::GREY,
        _ => finish::DARK,
    }
}

/// A connected surface of the model.
struct Island {
    faces: Vec<Painted>,
    node: String,
    material: String,
    low: Vec3,
    high: Vec3,
}

impl Island {
    fn size(&self) -> Vec3 {
        self.high - self.low
    }

    fn middle(&self) -> Vec3 {
        (self.low + self.high) / 2.0
    }
}

fn islands(soup: &Soup) -> Vec<Island> {
    let mut held: BTreeMap<u32, Vec<&Face>> = BTreeMap::new();
    for face in &soup.faces {
        held.entry(face.island).or_default().push(face);
    }
    held.into_values().map(|faces| {
        let [low, high] = bounds(faces.iter().flat_map(|f| f.at));
        let node = soup.node(faces[0]).to_string();
        let faces: Vec<Painted> = faces.into_iter().map(|f| (*f, finish_of(&node, soup.material(f)))).collect();
        Island { material: soup.material(&faces[0].0).to_string(), node, faces, low, high }
    }).collect()
}

/// The fewest like panes in a row that are a cabin's windows.
const ROW: usize = 8;
/// The share of their belt's height that the panes of a cabin's finish take
/// (`FINISHES`, materials.wgsl).
const PANE: f32 = 0.72;
/// The pitch of the windows from which they are `REGIONAL_CABIN`'s, whose
/// panes are a third of it wide and not a half: between the two cabins'.
const APART: f32 = 0.65;

/// The windows of a cabin: panes of one size, one height and many.
fn windows(islands: &[Island]) -> (Option<Windows>, Vec<usize>) {
    let panes: Vec<usize> = (0..islands.len()).filter(|&n| {
        let i = &islands[n];
        let like = |o: &Island| o.node == i.node && o.material == i.material && (o.middle().z - i.middle().z).abs() < 0.05 + 0.05 * (o.middle().x - i.middle().x).abs() && (o.size() - i.size()).abs().max_element() < 0.03;
        i.node == "fuselage" && i.material == "glass" && islands.iter().filter(|o| like(o) && o.middle().y > 0.0).count() >= ROW
    }).collect();
    let mut row: Vec<&Island> = panes.iter().map(|&n| &islands[n]).filter(|i| i.middle().y > 0.0).collect();
    row.sort_by(|a, b| b.middle().x.total_cmp(&a.middle().x));
    let made = row.first().map(|first| {
        let last = row[row.len() - 1];
        let mut gaps: Vec<f32> = row.windows(2).map(|p| p[0].middle().x - p[1].middle().x).collect();
        gaps.sort_by(f32::total_cmp);
        // One may be missing, which the median does not see.
        let long = first.middle().x - last.middle().x;
        let pitch = long / (long / gaps[gaps.len() / 2]).round();
        let place = |i: &Island| Vec2::new(i.middle().x, i.middle().z);
        Windows { first: place(first), last: place(last), pitch, belt: first.size().z / PANE, finish: if pitch > APART { finish::REGIONAL } else { finish::CABIN } }
    });
    (made, panes)
}

/// The parts of an aircraft, each made of the islands that it is of.
struct Parts {
    windows: Option<Windows>,
    body: Vec<Painted>,
    engines: Vec<(Vec2, Vec<Painted>)>,
    foils: Vec<Foil>,
    /// The fairing of each wheel that has one, and its axis.
    fairings: Vec<(Vec2, Vec<Painted>)>,
    /// What is long and thin or small: struts, legs, blades.
    rods: Vec<Vec<Painted>>,
    /// The wheels of each leg.
    wheels: Vec<Wheels>,
}

struct Wheels {
    islands: Vec<Island>,
    /// Whether a fairing is about them.
    faired: bool,
}

const WING: [&str; 7] = ["wing", "slat", "krueger", "aileron", "flap", "flight_spoiler", "ground_spoiler"];
const TAIL: [&str; 3] = ["stabilizer", "elevator", "horizontal_tail"];
const FIN: [&str; 2] = ["fin", "rudder"];

/// Those that are `which`, out of the others.
fn taken(all: &mut Vec<Island>, which: &dyn Fn(&Island) -> bool) -> Vec<Island> {
    let (taken, left) = std::mem::take(all).into_iter().partition(which);
    *all = left;
    taken
}

fn parts(soup: &Soup) -> Parts {
    let mut all = islands(soup);
    let (windows, panes) = windows(&all);
    let mut n = 0;
    // The belt of the fuselage stands for them.
    all.retain(|_| { n += 1; !panes.contains(&(n - 1)) });
    let own = |i: &Island, names: &[&str]| names.iter().any(|n| i.node.starts_with(n));
    let painted = |islands: Vec<Island>| islands.into_iter().flat_map(|i| i.faces).collect::<Vec<Painted>>();
    let mut rods: Vec<Vec<Painted>> = Vec::new();

    let mut fans: BTreeMap<String, [Vec3; 2]> = BTreeMap::new();
    let mut wheels: BTreeMap<String, Vec<Island>> = BTreeMap::new();
    let mut fairings: BTreeMap<String, Vec<Island>> = BTreeMap::new();
    for i in taken(&mut all, &|i| i.node.contains("wheel_left") || i.node.contains("wheel_right") || i.node.ends_with("_wheel") || i.node.contains("wheel_fairing")) {
        if i.node.contains("fairing") {
            fairings.entry(i.node.clone()).or_default().push(i);
        } else {
            wheels.entry(i.node.clone()).or_default().push(i);
        }
    }
    for face in soup.faces.iter().filter(|f| soup.node(f).starts_with("fan")) {
        let [low, high] = bounds(face.at.into_iter());
        let held = fans.entry(soup.node(face).to_string()).or_insert([low, high]);
        *held = [held[0].min(low), held[1].max(high)];
    }
    let wheels = wheels.into_iter().map(|(node, islands)| Wheels { faired: soup.faces.iter().any(|f| soup.node(f) == node.replace("wheel", "wheel_fairing")), islands }).collect();
    let fairings: Vec<(Vec2, Vec<Painted>)> = fairings.into_values().map(|islands| {
        let [low, high] = bounds(islands.iter().flat_map(|i| [i.low, i.high]));
        let middle = (low + high) / 2.0;
        (Vec2::new(middle.y, middle.z), painted(islands))
    }).collect();
    let engines: Vec<(Vec2, Vec<Painted>)> = fans.values().map(|[low, high]| {
        let (axis, radius) = ((*low + *high) / 2.0, (high.z - low.z) / 2.0);
        // What is round about the fan: the cowl, the duct and the core.
        let about = |i: &Island| {
            let off = i.middle() - axis;
            own(i, &["wing", "fan", "reverser"]) && Vec2::new(off.y, off.z).length() < 0.35 * radius && i.size().y.max(i.size().z) < 3.6 * radius
        };
        (Vec2::new(axis.y, axis.z), painted(taken(&mut all, &about)))
    }).collect();

    let mut foils = Vec::new();
    for side in [1.0, -1.0] {
        let here = |i: &Island| i.middle().y * side > 0.0 || i.low.y * side < 0.0 && i.high.y * side > 0.0 && i.low.y.abs() > 0.5;
        // The largest surface, and what lies along it. A strut is under it,
        // and a pylon or a track's fairing is not as wide as long.
        let main = all.iter().filter(|i| own(i, &["wing"]) && here(i)).max_by(|a, b| a.size().y.total_cmp(&b.size().y)).expect("a wing").faces.clone();
        let mut mains: Vec<Island> = Vec::new();
        for i in taken(&mut all, &|i| own(i, &WING) && here(i)) {
            let at = i.middle();
            let thick = surface::Slice::of(main.iter(), 1, at.y, [0, 2]);
            let level = !thick.is_empty() && { let [low, high] = thick.bounds(); i.high.z > low.y - 0.1 && at.z > low.y - (high.y - low.y) && at.z < high.y + 0.1 };
            if i.size().y > 0.8 * i.size().x && level || i.faces.len() == main.len() {
                mains.push(i);
            } else {
                rods.push(i.faces);
            }
        }
        foils.push(Foil::of(&WING, painted(mains), Way::Side(side)));
        // A tailplane can be one piece from tip to tip.
        let tail: Vec<Painted> = all.iter().filter(|i| own(i, &TAIL)).flat_map(|i| &i.faces).filter(|(f, _)| f.at.iter().any(|p| p.y * side > 0.0)).copied().collect();
        if !tail.is_empty() {
            foils.push(Foil::of(&TAIL, tail, Way::Side(side)));
        }
    }
    taken(&mut all, &|i| own(i, &TAIL));
    let fin = taken(&mut all, &|i| own(i, &FIN));
    let (fin, small): (Vec<_>, Vec<_>) = fin.into_iter().partition(|i| i.size().max_element() > 0.4);
    rods.extend(small.into_iter().map(|i| i.faces));
    if !fin.is_empty() {
        foils.push(Foil::of(&FIN, painted(fin), Way::Up));
    }
    // A propeller's hub is the tip of the fuselage; its blades are apart.
    let shaft = bounds(soup.faces.iter().filter(|f| soup.node(f).starts_with("propeller")).flat_map(|f| f.at));
    let middle = (shaft[0] + shaft[1]) / 2.0;
    let hub = |i: &Island| own(i, &["propeller"]) && i.low.y < 0.0 && i.high.y > 0.0 && (i.middle().z - middle.z).abs() < 0.05;
    // The lines about the doors are as thin as the skin: the finest level has
    // them.
    let seam = |i: &Island| ["seam", "seam_grey"].contains(&i.material.as_str());
    taken(&mut all, &seam);
    let body = painted(taken(&mut all, &|i| own(i, &["fuselage", "cabin_top", "tail_light"]) || hub(i)));
    rods.extend(taken(&mut all, &|_| true).into_iter().map(|i| i.faces));
    // The skin of an engine is closed over what is in it, as the vanes of a
    // reverser.
    let cowls: Vec<(Vec2, Vec<(f32, f32)>)> = engines.iter().map(|(axis, faces)| {
        (*axis, Body::of(faces, Some(*axis), None, None, 0.0).plan().map(|(x, [right, left])| (x, (left - right) / 2.0)).collect())
    }).collect();
    let within = |p: Vec3| cowls.iter().any(|(axis, cowl)| {
        cowl.windows(2).any(|w| (w[0].0.min(w[1].0)..=w[0].0.max(w[1].0)).contains(&p.x) && Vec2::new(p.y, p.z).distance(*axis) < w[0].1.min(w[1].1))
    });
    // Nor is a fork seen that is in a fairing.
    let covers: Vec<[Vec3; 2]> = fairings.iter().map(|(_, faces)| bounds(faces.iter().flat_map(|(f, _)| f.at))).collect();
    let covered = |p: Vec3| covers.iter().any(|[low, high]| p.cmpge(*low).all() && p.cmple(*high).all());
    rods.retain(|rod| !rod.iter().all(|(f, _)| f.at.iter().all(|&p| within(p) || covered(p))));
    Parts { windows, body, engines, foils, fairings, rods, wheels }
}

/// A coarser level: a skin over each part.
fn skin(parts: &Parts, kind: &Skin, tolerance: f64) -> Faces {
    let near = tolerance as f32;
    let smooth = (tolerance * SMOOTH) as f32;
    let of = |faces, axis, windows, intake| Body::of(faces, axis, windows, intake, kind.paint * near);
    let measured = |part: Body| part.faces(tolerance * BODY, kind.lines);
    let body = if kind.rings == 0 { measured(of(&parts.body, None, parts.windows, None)) } else { of(&parts.body, None, None, None).rings(smooth, kind.rings) };
    let intake = if kind.throat { Intake::Deep } else { Intake::Flat };
    let engines = parts.engines.iter().map(|(axis, faces)| {
        let engine = of(faces, Some(*axis), None, Some(intake));
        if kind.whole { measured(engine) } else { engine.rings(smooth, kind.engine) }
    });
    // Coarser, a fairing is a thin part.
    let fairings = parts.fairings.iter().filter_map(|(axis, faces)| if kind.whole { Some(measured(of(faces, Some(*axis), None, None))) } else { rod::rod(faces, kind.rod, near) });
    let foils = parts.foils.iter().map(|foil| foil.faces(&foil.picked(smooth, kind.rings == 0), kind.chord));
    let rods = parts.rods.iter().filter_map(|faces| rod::rod(faces, kind.rod, near));
    // Those in a fairing are seen under it where the rest is whole.
    let wheels = parts.wheels.iter().filter(|w| kind.wheel > 0 && (kind.whole || !w.faired)).map(|leg| {
        let places = || leg.islands.iter().filter(|i| i.material == "rubber").flat_map(|i| [i.low, i.high]);
        let [low, high] = bounds(places());
        // Within its fairing is what is less than a third of it wide, and
        // over its middle nothing of it is seen.
        let (inset, top) = if leg.faired { (0.3 * (high.y - low.y), (low.z + high.z) / 2.0) } else { (0.0, f32::INFINITY) };
        rod::drum([low + Vec3::Y * inset, high - Vec3::Y * inset], top, kind.wheel, kind.hubs && !leg.faired)
    });
    joined([body].into_iter().chain(engines).chain(foils).chain(fairings).chain(rods).chain(wheels))
}

/// The finest level: the model's own triangles, without what is not seen from
/// outside and without those that are flat enough to do without.
///
/// Each wing, the tail and the fin have a core, which fills their gaps.
///
/// Without the lines about the doors: they are thinner than a pixel where an
/// aircraft is passed, and were dots that came and went.
fn fine(soup: &Soup, parts: &Parts, tolerance: f64, deep: f32) -> Faces {
    let windows = parts.windows;
    let mut all = islands(soup);
    all.retain(|i| !i.material.starts_with("seam"));
    let made = laps::parallel::map_range(all.len(), |n| {
        let island = &all[n];
        let mesh = simplified(&Mesh::of(island.faces.iter().map(|(f, finish)| (f.at, *finish))), tolerance, LINES);
        // A pane of the cabin: all of it is glass, of the window that it is.
        let middle = island.middle();
        let pane = windows.filter(|w| island.material == "glass" && (w.height(middle.x) - middle.z).abs() < 0.1 && (w.last.x - 0.1..w.first.x + 0.1).contains(&middle.x) && island.size().x < w.pitch);
        let mut out = Builder::default();
        let whole = out.section(Section { right: Vec3::Y, up: Vec3::Z, reach: 1.0 });
        for ((t, finish), normals) in mesh.triangles.iter().zip(mesh.normals(CREASE)) {
            let at = mesh.corners(*t);
            let middle = (at[0] + at[1] + at[2]) / 3.0;
            let foil = parts.foils.iter().find(|foil| foil.has(&island.node, middle));
            let normals = foil.and_then(|foil| step(foil, at, middle)).map_or(normals, |normal| [normal; 3]);
            // Not of a mark on it, such as a walkway.
            let finish = &foil.filter(|_| *finish != finish::DARK).and_then(|foil| foil.finish(middle)).unwrap_or(*finish);
            let corners = [0, 1, 2].map(|k| {
                let (c, normal) = (t[k], normals[k]);
                let (material, texture) = match pane {
                    Some(w) => (w.finish, [((w.first.x - middle.x) / w.pitch).round() + 0.5, 0.5]),
                    None => (*finish, [0.0; 2]),
                };
                out.vertex(FaceVertex { position: mesh.places[c as usize], uv: [0.0; 2], section: whole, normal, material, light: sky(normal.z), texture })
            });
            out.triangle(corners);
        }
        out.faces
    });
    joined(made.into_iter().chain(parts.foils.iter().filter_map(|foil| foil.core(deep))))
}

/// Which way the surface of a wing faces about a triangle that stands across
/// it: the end of a panel, of which the top shows in the gap over the core.
/// Shaded as it stands, it is a line of dots, thinner than a pixel.
fn step(foil: &Foil, at: [Vec3; 3], middle: Vec3) -> Option<Vec3> {
    let square = (at[1] - at[0]).cross(at[2] - at[0]).normalize_or_zero();
    let (share, normal) = foil.about(middle)?;
    ((0.1..0.98).contains(&share) && square.dot(normal) < 0.5).then_some(normal)
}

/// The cosine of the sharpest angle that is shaded round: 40 degrees.
const CREASE: f32 = 0.766;

/// How far back the fuselage is measured, of the length: a choice.
const AHEAD: f32 = 0.28;

/// Shapes the playable model `glb`.
pub fn shape(glb: &[u8]) -> Result<Shape, String> {
    let mut soup = soup::read(&model::load(glb)?)?;
    let [low, high] = bounds(soup.faces.iter().flat_map(|f| f.at));
    laps::lap("read the model");
    let parts = parts(&soup);
    let body = Body::of(&parts.body, None, None, None, 0.0);
    // Between the wings' root and the nose, clear of what is about the root.
    let ahead = high.x - (high.x - low.x) * AHEAD;
    let half = body.plan().min_by(|a, b| (a.0 - ahead).abs().total_cmp(&(b.0 - ahead).abs())).map_or(0.0, |(_, [right, left])| (left - right) / 2.0);
    let size = size(&soup, &parts, &body, [low, high], half);
    soup.outside();
    laps::lap("take out what is not seen");
    let scale = f64::from(2.0 * half) / WIDE;
    // To the millimetre: it is a number of the site's list.
    let own = |tolerance: f64| (tolerance * scale * 1000.0).round() / 1000.0;
    let mut levels = vec![(own(FINEST), fine(&soup, &parts, own(FINEST) * FINE, own(FINEST) as f32))];
    levels.extend(SKINS.iter().map(|kind| (own(kind.tolerance), skin(&parts, kind, own(kind.tolerance)))));
    laps::lap("shape the levels");
    Ok(Shape { size, levels })
}

fn size(soup: &Soup, parts: &Parts, body: &Body, [low, high]: [Vec3; 2], half: f32) -> Size {
    let hull = |plan: Vec<(f32, [f32; 2])>| convex(plan.into_iter().flat_map(|(x, [right, left])| [Vec2::new(x, right), Vec2::new(x, left)]).collect());
    let mut outline = vec![hull(body.plan().collect())];
    outline.extend(parts.engines.iter().map(|(axis, faces)| hull(Body::of(faces, Some(*axis), None, None, 0.0).plan().collect())));
    let sides = parts.foils.iter().filter_map(|foil| foil.side().map(|side| (side, foil.picked(0.1, false))));
    for (side, chords) in sides {
        let ends = |c: &foil::Chord| [Vec2::new(c.lead.x, side * c.out), Vec2::new(c.trail.x, side * c.out)];
        outline.extend(chords.windows(2).map(|pair| convex(pair.iter().flat_map(ends).collect())));
    }
    let wheel = |name: &str| bounds(soup.faces.iter().filter(|f| soup.node(f).starts_with(name) && !soup.node(f).contains("fairing")).flat_map(|f| f.at));
    let [left, right, nose] = ["main_wheel_left", "main_wheel_right", "nose_wheel"].map(|name| { let [a, b] = wheel(name); (a + b) / 2.0 });
    // A door for people is as high as they are; one for bags is not.
    let door = islands(soup).iter().filter(|i| i.material.starts_with("seam") && i.middle().y > 0.0 && i.size().z > 1.5).max_by(|a, b| a.high.x.total_cmp(&b.high.x)).map(|i| [i.middle().x, i.low.z]);
    Size { door, length: high.x - low.x, span: high.y - low.y, height: high.z - low.z.min(0.0), nose: high.x, nose_gear: nose.x, track: left.y - right.y, width: 2.0 * half, outline }
}

/// The levels of an aircraft as the build shaped them for the page, each with
/// its tolerance.
#[cfg(test)]
fn built(id: &str) -> Vec<(f64, Faces)> {
    (0..=SKINS.len()).map(|n| {
        let file = format!("assets/landmarks/parked/{id}/{n}.lmk");
        let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{file}: {e}"));
        let level = landmark_format::mesh::PlacedLevel::decode(&bytes).unwrap_or_else(|e| panic!("{file}: {e}"));
        (f64::from(level.model.tolerance), level.faces)
    }).collect()
}

/// The convex outline about some places, anticlockwise: Andrew's monotone
/// chain.
fn convex(mut places: Vec<Vec2>) -> Vec<[f32; 2]> {
    places.sort_by(|a, b| a.to_array().partial_cmp(&b.to_array()).expect("finite"));
    let half = |places: &mut dyn Iterator<Item = &Vec2>| {
        let mut out: Vec<Vec2> = Vec::new();
        for &p in places {
            while out.len() > 1 && (out[out.len() - 1] - out[out.len() - 2]).perp_dot(p - out[out.len() - 1]) <= 1e-5 {
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let (under, over) = (half(&mut places.iter()), half(&mut places.iter().rev()));
    under.into_iter().chain(over).map(|p| p.to_array()).collect()
}
