//! No shadow appears late: every tile of buildings drawn in sight, or
//! its ancestor at the cascade's level, is chosen for each cascade of the
//! shadow maps that its shadow in the picture is read from
//! (`render::shadow::needs`); every cell of a tile chosen is drawn into
//! that cascade; and every landmark into each cascade it casts into at
//! all. A tile of bridges, and a cell's houses, do the same in the
//! cascades they cast into. In the coarse cascades a tile of blocks
//! casts by its far casters (`buildings::far_key`), which are held where
//! chosen.
//!
//! The flight is the one where the user saw the shadows of downtown's
//! towers come in late: 750 ft over the east of San Francisco, heading
//! 084 across SoMa to the Bay Bridge, at noon on 10 December. It is
//! flown at the 172's slowest, at the PC-21's fastest and at Mach 2, and
//! at sunrise in June, when the shadows are long.
//!
//! The renderer's choice of casters is checked, not the picture: the
//! no-op device draws nothing. A cascade's map holds exactly what is
//! drawn into it, and the shader reads a point from the finest cascade
//! that holds it (`landmark_shadow`, common.wgsl), so a tile not drawn
//! into that cascade casts no shadow there.

use headless::Sim;
use render::shadow::CASCADES;

/// Solar noon in San Francisco on the day the user flew: 12:02 PST.
const NOON: &str = "date=2026-12-10&time=20:02";
/// `page::SUNRISE`: the sun 10 degrees up in the east north east.
const SUNRISE: &str = "date=2026-06-21&time=13:50";

/// West of downtown, at the Civic Center: from there heading 084 the
/// flight crosses SoMa south of the towers to Rincon Hill.
const TRACK: &str = "lat=37.7790&lon=-122.4230&agl=220&heading=84";

/// The Steam Deck's screen, which the user flies on.
const DECK: (u32, u32) = (1280, 800);

/// What a flight saw.
#[derive(Default)]
struct Seen {
    frames: u32,
    /// Tiles drawn in sight, frame by frame.
    tiles: usize,
    /// Tiles drawn in sight or chosen for a cascade without a cascade
    /// they need, and the nearest of those, m, with its cascade.
    missing: usize,
    nearest: Option<(f32, usize)>,
    /// The same of the landmarks drawn.
    landmarks: usize,
    landmarks_missing: usize,
    landmark_nearest: Option<(f32, usize)>,
    /// Which far casters were chosen and not held to be drawn, by key,
    /// and cascade.
    unheld: std::collections::BTreeSet<(u64, usize)>,
    /// The most triangles of bridges and buildings drawn into each
    /// cascade in a frame.
    triangles: [u64; CASCADES],
    /// Which landmarks, by key above the level's bits, and cascade.
    landmarks_which: std::collections::BTreeSet<(u64, usize)>,
    /// For each tile drawn: how far it was when first drawn, and when
    /// first drawn into every cascade it needs, m.
    first: std::collections::HashMap<u64, (f32, Option<f32>)>,
}

impl Seen {
    /// The tiles whose shadows came after them, and of those the
    /// farthest they were when they came, m: where a shadow pops in.
    fn late(&self) -> (usize, f32, usize) {
        let late: Vec<f32> = self.first.values().filter_map(|&(drawn, shadow)| shadow.filter(|&s| s < drawn - 1.0)).collect();
        let never = self.first.values().filter(|(_, shadow)| shadow.is_none()).count();
        (late.len(), late.iter().copied().fold(0.0, f32::max), never)
    }
}

fn check(sim: &Sim, seen: &mut Seen) {
    let Some(casting) = sim.renderer().shadow_casting() else { return };
    seen.frames += 1;
    for k in 0..CASCADES {
        seen.triangles[k] = seen.triangles[k].max(casting.triangles[k]);
    }
    for tile in casting.tiles.iter() {
        let distance = (tile.centre.length() - tile.radius).max(0.0);
        let needed = casting.needed(tile);
        let chosen = |k: usize| casting.cast[k].contains(&tile.key);
        // A tile drawn in sight is chosen for each cascade it needs, or
        // an ancestor is in its place: a coarse cascade casts from a
        // coarse level (`Selection::cascaded`). Decks cast only into the
        // finer cascades, by choice, and so do houses
        // (`render::bridges::HOUSE_CASCADES`).
        let houses = tile.thickest <= render::HOUSE_THICKNESS;
        let casts_in = |k: usize| (tile.buildings || k < Sim::DECK_CASCADES) && (k < render::bridges::HOUSE_CASCADES || !houses);
        let unchosen = |k: usize| !chosen(k) && !casting.cast[k].iter().any(|&coarse| Sim::tile_ancestor(coarse, tile.key));
        let lacks = (0..CASCADES).find(|&k| tile.drawn && needed[k] && casts_in(k) && unchosen(k))
            // And a tile chosen is drawn into the cascade where it is
            // needed, its parts thin across a texel left out.
            .or_else(|| (0..CASCADES).find(|&k| chosen(k) && needed[k] && casts_in(k) && !tile.cascades[k]));
        if tile.drawn {
            seen.tiles += 1;
            let first = seen.first.entry(tile.key).or_insert((distance, None));
            if lacks.is_none() && first.1.is_none() {
                first.1 = Some(distance);
            }
        }
        if let Some(k) = lacks {
            seen.missing += 1;
            if seen.nearest.is_none_or(|(d, _)| distance < d) {
                seen.nearest = Some((distance, k));
            }
        }
    }
    // A tile's far casters chosen for a cascade are held, to be drawn
    // into it (`buildings::far_key`).
    for k in 0..CASCADES {
        for &key in &casting.cast[k] {
            if sim.far_casters(key) && !casting.tiles.iter().any(|tile| tile.key == key) {
                seen.missing += 1;
                seen.unheld.insert((key, k));
            }
        }
    }
    // A landmark casts into every cascade it may cast into at all
    // (`Landmarks::casts_in`): trees only to 900 m, by choice.
    for landmark in &casting.landmarks {
        seen.landmarks += 1;
        let distance = (landmark.centre.length() - landmark.radius).max(0.0);
        let needed = casting.needed(landmark);
        let n = (landmark.key >> 8) as usize;
        if let Some(k) = (0..CASCADES).find(|&k| needed[k] && !landmark.cascades[k] && sim.landmark_casts_in(n, k)) {
            seen.landmarks_missing += 1;
            seen.landmarks_which.insert((landmark.key >> 8, k));
            if seen.landmark_nearest.is_none_or(|(d, _)| distance < d) {
                seen.landmark_nearest = Some((distance, k));
            }
        }
    }
}

/// Flies the track at `speed`, m/s, for `seconds`, at `rate` frames a
/// second, drawing every frame.
fn fly(when: &str, speed: f64, rate: u32, seconds: f64) -> Seen {
    let query = format!("?{TRACK}&speed={speed}&carried&hide-aircraft&stepped={rate}&{when}");
    let sim = &mut headless::loaded(&query, DECK);
    sim.draw_every_frame();
    let mut seen = Seen::default();
    for _ in 0..(seconds * rate as f64) as usize {
        sim.steps(1);
        sim.fly();
        check(sim, &mut seen);
    }
    let (late, farthest, never) = seen.late();
    eprintln!(
        "{when} at {speed} m/s: {} frames, {} tiles and cells drawn, {} without a shadow they need (nearest {:?} m, cascade); {late} tiles' shadows came after them, the farthest at {farthest:.0} m, {never} never had theirs; landmarks {} groups, {} without (nearest {:?}); heightfield adrift {:.0} m at most; shadow triangles at most {:?}",
        seen.frames, seen.tiles, seen.missing, seen.nearest, seen.landmarks, seen.landmarks_missing, seen.landmark_nearest, sim.work().most.adrift, seen.triangles
    );
    for &(key, k) in &seen.unheld {
        eprintln!("  far casters {key:x} not drawn into cascade {k}: in the renderer {}", sim.renderer().has_bridges(key));
    }
    for &(n, k) in &seen.landmarks_which {
        eprintln!("  landmark {n} {:?} lacks cascade {k}", sim.landmark_path(n as usize));
    }
    seen
}

fn holds(seen: &Seen) {
    assert!(seen.frames > 0 && seen.tiles > 0, "nothing was drawn");
    assert_eq!(seen.missing, 0, "tiles drawn in sight without their shadows, the nearest {:?} (m, cascade)", seen.nearest);
    assert_eq!(seen.landmarks_missing, 0, "landmarks drawn in sight without their shadows, the nearest {:?} (m, cascade): {:?}", seen.landmark_nearest, seen.landmarks_which);
}

/// The 172 slowly, 30 m/s, 58 kt.
#[test]
fn the_172_at_noon() {
    holds(&fly(NOON, 30.0, 30, 4.0));
}

/// The PC-21 at its fastest low down, 190 m/s, 370 kt.
#[test]
fn the_pc21_at_noon() {
    holds(&fly(NOON, 190.0, 30, 6.0));
}

/// Mach 2 at sea level, 686 m/s, at the Deck's 60 frames a second.
#[test]
fn mach_2_at_noon() {
    holds(&fly(NOON, 686.0, 60, 5.0));
}

/// Long shadows: the sun 10 degrees up.
#[test]
fn the_pc21_at_sunrise() {
    holds(&fly(SUNRISE, 190.0, 30, 6.0));
}
