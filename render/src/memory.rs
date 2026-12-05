//! What the renderer holds on the GPU, accounted before it is made, and
//! the budget a device is held to (README, "Memory").
//!
//! `account` (in `gpu`) lists every texture the renderer makes at its
//! start and as the picture is sized: by name, format, size, samples and
//! levels, for a canvas, a scale, a tuning (the samples among it) and
//! whether the sky has clouds. What comes with the ground (tiles,
//! landmarks, bridges, buildings) is counted as it comes, in the frame's
//! `Stats`. The picture's targets are the renderer's own textures:
//! `Stats::target_bytes` is held to `account`'s by `//app:memory_test`.
//!
//! **The budget.** A browser says nothing of how much a page may hold on
//! the GPU. WebKit on iOS loses the device when a command buffer fails
//! (an allocation made resident, a fault, the watchdog: WebKit commit
//! 598d8f, bug 279691, "Destroy the device when encountering command
//! buffer error"), and none of Apple's figures for what a web page may
//! hold is published. So the budget is a class's, from what the browser
//! says of the device (`Class::of`), and halved each time a device is
//! lost (app/src/recover.rs). A plan keeps the picture's targets within
//! it by its size and its samples (`plan`); nothing of the world or the
//! flight depends on it.

use crate::gpu::{SceneSamples, Tuning};

/// What a texture is for, as the budget sums them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    /// The scene's targets, the picture's size or a share of it.
    Picture,
    /// The clouds' targets, the picture's size, made when the sky has
    /// clouds.
    Clouds,
    /// The canvas the browser presents, at the canvas's size.
    Canvas,
    /// The sun's shadow maps: the cascades, the aircraft's, the hills'.
    Shadows,
    /// The atmosphere's and the water's tables, the clouds' noise, the
    /// waves' tiles and the land's atlas: the same on every device.
    Tables,
}

impl Group {
    pub const ALL: [Group; 5] = [Group::Picture, Group::Clouds, Group::Canvas, Group::Shadows, Group::Tables];

    pub fn name(self) -> &'static str {
        match self {
            Group::Picture => "picture",
            Group::Clouds => "clouds",
            Group::Canvas => "canvas",
            Group::Shadows => "shadows",
            Group::Tables => "tables",
        }
    }
}

/// A texture the renderer makes.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: &'static str,
    pub group: Group,
    pub format: wgpu::TextureFormat,
    /// Width, height and layers (or depth, for a volume).
    pub size: (u32, u32, u32),
    pub samples: u32,
    pub levels: u32,
    pub bytes: u64,
    /// Whether it is one of the renderer's render targets, the ones its
    /// frame's `Stats::target_bytes` sums.
    pub target: bool,
}

/// The bytes a texture of `format` takes: every sample of every level.
pub fn texture_bytes(format: wgpu::TextureFormat, (width, height, layers): (u32, u32, u32), samples: u32, levels: u32, volume: bool) -> u64 {
    let texel = format.block_copy_size(Some(wgpu::TextureAspect::DepthOnly)).or(format.block_copy_size(None)).unwrap_or(0) as u64;
    (0..levels)
        .map(|level| {
            let side = |n: u32| (n >> level).max(1) as u64;
            side(width) * side(height) * if volume { side(layers) } else { layers as u64 }
        })
        .sum::<u64>()
        * samples as u64
        * texel
}

/// The bytes of a group, and of all.
pub fn sum(items: &[Item], group: Option<Group>) -> u64 {
    items.iter().filter(|item| group.is_none_or(|g| item.group == g)).map(|item| item.bytes).sum()
}

/// Mebibytes, to a tenth.
pub fn mib(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1024.0 * 1024.0))
}

/// The accounting as a table to read: a line a texture, then a line a
/// group.
pub fn table(items: &[Item]) -> String {
    let mut out = format!("{:<32} {:<8} {:<14} {:>18} {:>2} {:>2} {:>8}\n", "texture", "group", "format", "size", "s", "l", "MiB");
    for item in items {
        let size = format!("{}x{}x{}", item.size.0, item.size.1, item.size.2);
        out += &format!("{:<32} {:<8} {:<14} {:>18} {:>2} {:>2} {:>8}\n", item.name, item.group.name(), format!("{:?}", item.format), size, item.samples, item.levels, mib(item.bytes));
    }
    for group in Group::ALL {
        out += &format!("{:<32} {:>56}\n", group.name(), mib(sum(items, Some(group))));
    }
    out += &format!("{:<32} {:>56}\n", "all", mib(sum(items, None)));
    out
}

/// The kind of device, as the browser describes it: what a budget is
/// chosen by. Never by the user agent's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// A touch screen first, its shorter side at most `PHONE_SIDE` CSS
    /// pixels.
    Phone,
    /// A touch screen first, larger.
    Tablet,
    /// Anything else: a mouse or a trackpad first, the Steam Deck among
    /// them in its desktop mode (its pointer is its trackpads'), and
    /// every computer. No budget: it draws as it always has.
    Desktop,
}

/// What the browser tells of the device.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Device {
    /// The screen's sides, CSS pixels.
    pub screen: (f64, f64),
    /// Whether the primary pointer is coarse and cannot hover: a finger
    /// (`(pointer: coarse) and (hover: none)`).
    pub touch_first: bool,
    /// `navigator.deviceMemory`, GB, where the browser has it (not
    /// Safari, not Firefox); a lower bound it rounds down to a power of
    /// two, 0.25 to 8.
    pub memory_gb: Option<f64>,
}

/// The shorter side of a screen a phone has at most, CSS pixels: the
/// largest phones' are 430 to 480, the smallest tablets' 744 (an iPad
/// mini).
pub const PHONE_SIDE: f64 = 600.0;

impl Class {
    pub fn of(device: &Device) -> Class {
        let short = device.screen.0.min(device.screen.1);
        match device.touch_first {
            true if short > 0.0 && short <= PHONE_SIDE => Class::Phone,
            true => Class::Tablet,
            false => Class::Desktop,
        }
    }

    /// The bytes it may hold at the start, of what `account` counts;
    /// None for no budget.
    ///
    /// All of what the page holds on the GPU, the ground's tiles,
    /// landmarks and buildings among it. A phone: 320 MiB. An iPhone
    /// (2026-12-05) lost its device with 440 to 480 MB counted, 350 of it
    /// the ground's tiles, and once held 500 for five minutes: what
    /// Safari's GPU process may hold is shared with its other tabs and
    /// published nowhere (README, "Memory"). A tablet: twice that. Where
    /// the browser says the device has less than 4 GB (`deviceMemory`),
    /// half.
    pub fn budget(self, device: &Device) -> Option<u64> {
        let mib = |n: u64| n * 1024 * 1024;
        let base = match self {
            Class::Phone => mib(320),
            Class::Tablet => mib(640),
            Class::Desktop => return None,
        };
        Some(if device.memory_gb.is_some_and(|gb| gb < 4.0) { base / 2 } else { base })
    }

    pub fn name(self) -> &'static str {
        match self {
            Class::Phone => "phone",
            Class::Tablet => "tablet",
            Class::Desktop => "desktop",
        }
    }
}

/// What a page draws within a budget: the most its picture may be, as a
/// share of the canvas across, and how many samples its scene has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// The most the picture may be; the fidelity's own bounds are kept
    /// within it.
    pub most: f32,
    pub samples: SceneSamples,
    /// The landmarks' shadow maps, texels square (`Tuning::cascade_size`):
    /// 64 MiB of maps at 2048, 16 at 1024, 4 at 512.
    pub cascades: u32,
    /// What `account` counts at `most` with clouds, bytes.
    pub bytes: u64,
}

/// The shadow maps' size within `budget`, the share of it for what the
/// start makes: 2048 from 512 MiB, 1024 from 128, else 512.
pub fn cascades_within(budget: Option<u64>) -> u32 {
    match budget {
        None => crate::shadow::CASCADE_SIZE,
        Some(b) if b >= 512 << 20 => crate::shadow::CASCADE_SIZE,
        Some(b) if b >= 128 << 20 => 1024,
        Some(_) => 512,
    }
}

/// The plan for `budget` on a canvas whose fidelity would draw at most
/// `most` (`scale::bounds`): the hybrid's samples at the largest scale
/// down to `least` that keeps within it, else one sample at the largest
/// that does, else one sample at `least`. Accounted with clouds, as a
/// sky may come to have them. None for no budget: `most`, as asked.
pub fn plan(budget: Option<u64>, least: f32, most: f32, tuning: Tuning, account: impl Fn(f32, Tuning) -> u64) -> Plan {
    let asked = tuning.scene_samples();
    let cascades = if budget.is_some() { cascades_within(budget) } else { tuning.cascade_size };
    let tuning = Tuning { cascade_size: cascades, ..tuning };
    let Some(budget) = budget else {
        return Plan { most, samples: asked, cascades, bytes: account(most, tuning) };
    };
    let steps = |from: f32| {
        let mut scale = from;
        std::iter::from_fn(move || {
            let here = scale;
            scale -= crate::scale::STEP;
            (here >= least - 1e-6).then_some(here)
        })
    };
    // The samples asked for first, then one, never more than asked.
    let modes: Vec<SceneSamples> = match asked {
        SceneSamples::One => vec![SceneSamples::One],
        other => vec![other, SceneSamples::One],
    };
    for samples in &modes {
        let tuning = samples.tuning(tuning);
        if let Some(scale) = steps(most).find(|&scale| account(scale, tuning) <= budget) {
            return Plan { most: scale, samples: *samples, cascades, bytes: account(scale, tuning) };
        }
    }
    let one = SceneSamples::One.tuning(tuning);
    Plan { most: least.min(most), samples: SceneSamples::One, cascades, bytes: account(least.min(most), one) }
}

/// How long a recovery's budget is kept for the tab's next starts, ms
/// of the wall clock: a reload by hand within it starts within it too,
/// and is not started again on its own.
pub const KEPT: f64 = 10.0 * 60_000.0;

/// Whether a failure of `kind`, on a page that `keeps` its flight, after
/// `tries` starts again on their own in this tab within `KEPT`, starts
/// the page again (app/src/recover.rs): once. A device that cannot hold
/// half is not helped by a quarter, and a loop of reloads, each a black
/// page for seconds, helps nobody.
pub fn again(kind: crate::FailureKind, keeps: bool, tries: u32) -> bool {
    kind.recoverable() && keeps && tries == 0
}

/// The terrain tiles a page may hold within `budget`, all of it counted:
/// what `account` counts at the start (`fixed`), what the landmarks,
/// bridges and buildings hold (`others`), and the tiles at `tile` bytes
/// each, with a fifth spare for what comes while old tiles are let go.
/// At least `LEAST_TILES`, which a view of the ground needs; at most
/// `most`.
pub fn tile_cap(budget: Option<u64>, fixed: u64, others: u64, tile: u64, most: usize) -> usize {
    let Some(budget) = budget else { return most };
    let left = budget.saturating_sub(fixed + others) as f64 * 0.8;
    ((left / tile.max(1) as f64) as usize).clamp(LEAST_TILES, most)
}

/// The fewest tiles a view of the ground is drawn from, whatever the
/// budget: a frame draws up to 96, and from a runway some 40.
pub const LEAST_TILES: usize = 32;

/// The budget after a failure while holding `held` bytes under
/// `budget`: half of the less, and never under `FLOOR`. A device lost
/// for something else than memory (an iPhone at its first frame,
/// holding 34 MiB, 2026-12-05) was otherwise started again within 17,
/// under what the least start the page makes holds, and then within
/// 8 after a reload.
pub fn halved(budget: Option<u64>, held: u64) -> u64 {
    (budget.map_or(held, |b| b.min(held)) / 2).max(FLOOR)
}

/// The least a start again keeps to: about what the least start the page
/// makes holds, its picture at the least size and one sample, shadow
/// maps of 512 (59.5 MiB accounted on an iPhone, 2026-12-05).
pub const FLOOR: u64 = 64 << 20;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FailureKind;

    #[test]
    fn a_lost_device_starts_again_once() {
        assert!(again(FailureKind::Lost, true, 0));
        assert!(!again(FailureKind::Lost, true, 1));
        assert!(again(FailureKind::OutOfMemory, true, 0));
        // A page that keeps no flight, and an error of the page's own, end.
        assert!(!again(FailureKind::Lost, false, 0));
        assert!(!again(FailureKind::Error, true, 0));
    }

    #[test]
    fn the_tiles_held_are_what_the_budget_leaves() {
        let mib = |n: u64| n << 20;
        assert_eq!(tile_cap(None, mib(100), 0, mib(2), 160), 160);
        // 320 MiB, 120 of it fixed, 40 the landmarks': 128 MiB for tiles of 2.
        assert_eq!(tile_cap(Some(mib(320)), mib(120), mib(40), mib(2), 160), 64);
        assert_eq!(tile_cap(Some(mib(100)), mib(120), 0, mib(2), 160), LEAST_TILES);
        assert_eq!(tile_cap(Some(mib(4000)), 0, 0, mib(2), 160), 160);
    }

    #[test]
    fn the_budget_after_a_failure_is_half_the_less() {
        let m = |n: u64| n << 20;
        assert_eq!(halved(None, m(600)), m(300));
        assert_eq!(halved(Some(m(400)), m(600)), m(200));
        assert_eq!(halved(Some(m(400)), m(100)), FLOOR);
    }

    fn phone() -> Device {
        Device { screen: (390.0, 844.0), touch_first: true, memory_gb: None }
    }

    #[test]
    fn the_class_is_the_pointer_s_and_the_screen_s() {
        assert_eq!(Class::of(&phone()), Class::Phone);
        assert_eq!(Class::of(&Device { screen: (820.0, 1180.0), ..phone() }), Class::Tablet);
        assert_eq!(Class::of(&Device { screen: (744.0, 1133.0), ..phone() }), Class::Tablet);
        // A Steam Deck: a touch screen, but its trackpad's pointer first.
        assert_eq!(Class::of(&Device { screen: (1280.0, 800.0), touch_first: false, memory_gb: None }), Class::Desktop);
        // The user's Mac.
        assert_eq!(Class::of(&Device { screen: (1512.0, 982.0), touch_first: false, memory_gb: Some(8.0) }), Class::Desktop);
        // A narrow desktop window is still a desktop.
        assert_eq!(Class::of(&Device { screen: (390.0, 844.0), touch_first: false, memory_gb: None }), Class::Desktop);
    }

    #[test]
    fn a_desktop_has_no_budget_and_a_small_phone_half() {
        assert_eq!(Class::Desktop.budget(&Device::default()), None);
        assert_eq!(Class::Phone.budget(&phone()), Some(320 << 20));
        assert_eq!(Class::Phone.budget(&Device { memory_gb: Some(2.0), ..phone() }), Some(160 << 20));
        assert_eq!(Class::Tablet.budget(&phone()), Some(640 << 20));
    }

    #[test]
    fn texture_bytes_count_every_sample_layer_and_level() {
        use wgpu::TextureFormat as F;
        assert_eq!(texture_bytes(F::Rgba16Float, (100, 50, 1), 4, 1, false), 100 * 50 * 8 * 4);
        assert_eq!(texture_bytes(F::Depth32Float, (10, 10, 1), 1, 1, false), 400);
        assert_eq!(texture_bytes(F::Depth16Unorm, (2048, 2048, 5), 1, 1, false), 2048 * 2048 * 5 * 2);
        // A volume halves its depth with each level; an array keeps its layers.
        assert_eq!(texture_bytes(F::Rgba8Unorm, (4, 4, 4), 1, 3, true), (64 + 8 + 1) * 4);
        assert_eq!(texture_bytes(F::Rgba8Unorm, (4, 4, 4), 1, 3, false), (64 + 16 + 4) * 4);
    }

    #[test]
    fn a_plan_keeps_the_hybrid_where_it_fits_and_drops_to_one_sample_where_not() {
        let tuning = Tuning::default();
        // Bytes as the picture's pixels at a cost a pixel: 150 with the
        // hybrid's samples, 60 with one; 100 MB besides.
        let canvas = (1170u32, 2097u32);
        let account = |scale: f32, t: Tuning| {
            let pixels = (canvas.0 as f64 * scale as f64).round() * (canvas.1 as f64 * scale as f64).round();
            let per = if t.scene_samples() == SceneSamples::One { 60.0 } else { 150.0 };
            (pixels * per) as u64 + 100_000_000
        };
        let none = plan(None, 0.25, 0.625, tuning, account);
        assert_eq!((none.most, none.samples), (0.625, SceneSamples::Hybrid));
        let roomy = plan(Some(400_000_000), 0.25, 0.625, tuning, account);
        assert_eq!((roomy.most, roomy.samples), (0.625, SceneSamples::Hybrid));
        let tight = plan(Some(200_000_000), 0.25, 0.625, tuning, account);
        assert_eq!(tight.samples, SceneSamples::Hybrid);
        assert!(tight.most < 0.625 && tight.bytes <= 200_000_000, "{tight:?}");
        let tighter = plan(Some(130_000_000), 0.375, 0.625, tuning, account);
        assert_eq!(tighter.samples, SceneSamples::One, "{tighter:?}");
        assert!(tighter.bytes <= 130_000_000);
        // Nothing fits: one sample at the least.
        let none_fits = plan(Some(1), 0.375, 0.625, tuning, account);
        assert_eq!((none_fits.most, none_fits.samples, none_fits.cascades), (0.375, SceneSamples::One, 512));
        assert_eq!(none.cascades, 2048);
        assert_eq!(roomy.cascades, 1024);
    }
}
