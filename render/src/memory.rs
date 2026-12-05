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
    /// A phone: 256 MiB. The iPhone's device was lost at the first frame
    /// with about 620 MB made (the picture's targets at the canvas's
    /// size and again at the fidelity's scale, both held, and 115 MB
    /// besides: README, "Memory"); no device has been seen to lose it
    /// below that, and the next phone session says how near the line it
    /// is. A tablet: twice that. Where the browser says the device has
    /// less than 4 GB (`deviceMemory`), half.
    pub fn budget(self, device: &Device) -> Option<u64> {
        let mib = |n: u64| n * 1024 * 1024;
        let base = match self {
            Class::Phone => mib(256),
            Class::Tablet => mib(512),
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
    /// What `account` counts at `most` with clouds, bytes.
    pub bytes: u64,
}

/// The plan for `budget` on a canvas whose fidelity would draw at most
/// `most` (`scale::bounds`): the hybrid's samples at the largest scale
/// down to `least` that keeps within it, else one sample at the largest
/// that does, else one sample at `least`. Accounted with clouds, as a
/// sky may come to have them. None for no budget: `most`, as asked.
pub fn plan(budget: Option<u64>, least: f32, most: f32, tuning: Tuning, account: impl Fn(f32, Tuning) -> u64) -> Plan {
    let asked = tuning.scene_samples();
    let Some(budget) = budget else {
        return Plan { most, samples: asked, bytes: account(most, tuning) };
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
            return Plan { most: scale, samples: *samples, bytes: account(scale, tuning) };
        }
    }
    let one = SceneSamples::One.tuning(tuning);
    Plan { most: least.min(most), samples: SceneSamples::One, bytes: account(least.min(most), one) }
}

/// A failure within this long of a recovery's start is the page's end,
/// ms of the wall clock: a device that cannot hold half is not helped by
/// a quarter, and a loop of reloads helps nobody.
pub const AGAIN: f64 = 60_000.0;

/// Whether a failure of `kind`, on a page that `keeps` its flight and
/// last began a recovery at `recovered` (ms since the epoch), at `now`,
/// starts the page again (app/src/recover.rs).
pub fn again(kind: crate::FailureKind, keeps: bool, recovered: Option<f64>, now: f64) -> bool {
    kind.recoverable() && keeps && recovered.is_none_or(|at| now - at > AGAIN)
}

/// The budget after a failure while holding `held` bytes under
/// `budget`: half of the less.
pub fn halved(budget: Option<u64>, held: u64) -> u64 {
    budget.map_or(held, |b| b.min(held)) / 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FailureKind;

    #[test]
    fn a_lost_device_starts_again_once() {
        assert!(again(FailureKind::Lost, true, None, 1e12));
        assert!(!again(FailureKind::Lost, true, Some(1e12 - 1000.0), 1e12));
        assert!(again(FailureKind::Lost, true, Some(1e12 - 2.0 * AGAIN), 1e12));
        assert!(again(FailureKind::OutOfMemory, true, None, 1e12));
        // A page that keeps no flight, and an error of the page's own, end.
        assert!(!again(FailureKind::Lost, false, None, 1e12));
        assert!(!again(FailureKind::Error, true, None, 1e12));
    }

    #[test]
    fn the_budget_after_a_failure_is_half_the_less() {
        assert_eq!(halved(None, 600), 300);
        assert_eq!(halved(Some(400), 600), 200);
        assert_eq!(halved(Some(400), 100), 50);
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
        assert_eq!(Class::Phone.budget(&phone()), Some(256 << 20));
        assert_eq!(Class::Phone.budget(&Device { memory_gb: Some(2.0), ..phone() }), Some(128 << 20));
        assert_eq!(Class::Tablet.budget(&phone()), Some(512 << 20));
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
        assert_eq!((none_fits.most, none_fits.samples), (0.375, SceneSamples::One));
    }
}
