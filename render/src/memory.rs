//! What the renderer holds on the GPU, accounted before it is made, and
//! the budget a device is held to (README, "Memory").
//!
//! `account` (in `gpu`) lists every texture the renderer makes at its
//! start and as the picture is sized: by name, format, size, samples and
//! levels, for a canvas, a scale, a tuning (the samples among it) and
//! whether the sky has clouds. What comes with the ground (tiles,
//! landmarks, bridges, buildings) is counted as it comes, in the frame's
//! `Stats`. The picture's targets are the renderer's own textures:
//! `Stats::target_bytes` is held to `account`'s by `//app:drawing_test` (tests/memory.rs).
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

    /// Initial GPU memory budget in bytes. Return `None` for an unlimited budget.
    /// Phones use `PHONE.memory`. Tablets use `TABLET.memory`. Halve the budget if `deviceMemory` reports less than 4 GB.
    pub fn budget(self, device: &Device) -> Option<u64> {
        let base = match self {
            Class::Phone => PHONE.memory,
            Class::Tablet => TABLET.memory,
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

/// A device class the game is made to run on, and the GPU memory a
/// page may hold there. The page holds a phone or a tablet to its
/// memory at run time (`Class::budget`). The gallery holds each scene
/// to the memory of the smallest device it is made for
/// (`//render:devices`, gallery/README.md).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// The name a gallery scene uses for it: `scene(device = ...)`.
    pub name: &'static str,
    /// Bytes.
    pub memory: u64,
    /// Words that name the device in the file name of its benchmark in
    /// perf/ (`perf::slug`). Empty if no adapter name identifies it.
    pub adapters: &'static [&'static str],
}

/// A phone: 320 MiB, a choice. No browser publishes what a page may
/// hold on the GPU (see the top of this file).
pub const PHONE: Target = Target { name: "phone", memory: 320 << 20, adapters: &[] };

/// A tablet: twice a phone, a choice.
pub const TABLET: Target = Target { name: "tablet", memory: 640 << 20, adapters: &[] };

/// The Steam Deck, the first device the game is made for. Its GPU shares
/// the 16 GB of memory, and the firmware reserves 1 GiB of it for the
/// GPU (`STEAM_DECK_VRAM`). The rest of the system holds
/// `STEAM_DECK_SYSTEM` of that. A page that keeps within what is left
/// does not spill into memory the driver maps on demand (GTT).
pub const STEAM_DECK: Target = Target {
    name: "steam-deck",
    memory: STEAM_DECK_VRAM - STEAM_DECK_SYSTEM,
    // The GPU's names in libdrm's amdgpu.ids, as Chrome reports them in
    // the adapter's description: 163F is the LCD model, 1435 the OLED.
    adapters: &["custom-gpu-0405", "custom-gpu-0932"],
};

/// The Steam Deck's GPU memory: `mem_info_vram_total` of amdgpu in
/// sysfs, 1,073,741,824 bytes, read on a Steam Deck OLED (BIOS F7G0114)
/// on 2026-12-11. It is the firmware's default "UMA frame buffer size".
pub const STEAM_DECK_VRAM: u64 = 1 << 30;

/// What Gaming Mode holds of `STEAM_DECK_VRAM` with Steam open and no
/// game: `mem_info_vram_used`, 261,132,288 bytes (249.0 MiB), read on
/// the same Deck on the same day, rounded up to 250 MiB.
pub const STEAM_DECK_SYSTEM: u64 = 250 << 20;

/// The user's MacBook Pro (14-inch, M1 Pro, 16 GB), which draws the
/// gallery's scenes at its canvas (`scene(native = True)`). Its GPU
/// shares the 16 GB with the system (Apple, MacBook Pro 14-inch 2021
/// technical specifications). A page may hold a quarter of that, a
/// choice: macOS, the browser and other applications hold the rest.
pub const MAC: Target = Target { name: "mac", memory: (16 << 30) / 4, adapters: &[] };

/// Every device class, the smallest memory first.
pub const TARGETS: [Target; 4] = [PHONE, TABLET, STEAM_DECK, MAC];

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

/// The GPU memory a native program takes before it loads anything, at most,
/// where the GPU shares the computer's, bytes. The driver clears a block of
/// memory as it gives it: `BLOCK`, which wgpu asks for at a time, stopped a
/// Steam Deck for 50 to 104 ms in the middle of a flight. The most that five
/// minutes of flight over San Francisco Bay held was this (2026-12-25).
pub const AHEAD: u64 = 1792 << 20;

/// The most that wgpu's allocator asks a driver for at a time
/// (`wgpu::MemoryHints::Performance`, wgpu-hal 30), bytes.
const BLOCK: u64 = 256 << 20;

/// What a native program takes ahead of a computer's memory of `total` bytes, of
/// which `available` are free: `AHEAD`, but no more than a quarter of the
/// computer's, as for `MAC`, half of what is free, or the budget, which is for
/// all that the renderer holds.
pub fn ahead(budget: Option<u64>, (total, available): (u64, u64)) -> u64 {
    AHEAD.min(total / 4).min(available / 2).min(budget.unwrap_or(u64::MAX))
}

/// The memory of a computer with Linux, and what of it is free, bytes, from its
/// `/proc/meminfo` (proc_meminfo(5)).
pub fn of_meminfo(text: &str) -> Option<(u64, u64)> {
    let of = |name: &str| text.lines().find_map(|l| l.strip_prefix(name)?.trim().strip_suffix(" kB")?.parse::<u64>().ok()).map(|kb| kb << 10);
    Some((of("MemTotal:")?, of("MemAvailable:")?))
}

/// Takes pieces until the allocator has `held` as many bytes as another block
/// would bring over `bytes`, and gives what keeps its blocks: a small piece in
/// each new one, for the allocator gives an empty block back. It stops where a
/// piece is refused, where the allocator does not say what it holds, and where
/// two blocks' worth of pieces brought no block.
pub fn take_ahead<P>(bytes: u64, held: impl Fn() -> Option<u64>, piece: impl Fn(u64) -> Option<P>) -> Vec<P> {
    /// Less than any block, so that none is made for a piece alone.
    const PIECE: u64 = 32 << 20;
    let (mut pieces, mut kept, mut since) = (Vec::new(), Vec::new(), 0);
    let Some(mut before) = held() else { return kept };
    while before + BLOCK <= bytes && since < 2 * BLOCK {
        let (Some(one), Some(now)) = (piece(PIECE), held()) else { break };
        pieces.push(one);
        since += PIECE;
        if now > before {
            // The allocator looks for room in the newest block first.
            let Some(small) = piece(256) else { break };
            kept.push(small);
            since = 0;
        }
        before = now;
    }
    kept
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

/// For a retry, halve the smaller of the previous budget and accounted GPU memory. Keep at least `FLOOR` bytes.
pub fn halved(budget: Option<u64>, held: u64) -> u64 {
    (budget.map_or(held, |b| b.min(held)) / 2).max(FLOOR)
}

/// Minimum retry budget for the smallest frame, one sample, and 512-pixel shadow maps.
pub const FLOOR: u64 = 64 << 20;

#[cfg(test)]
mod tests {
    use super::*;

    /// An allocator as wgpu's: blocks of `BLOCK` with what each has in use, of
    /// a driver that gives `most` of them.
    struct Driver {
        most: usize,
        blocks: std::cell::RefCell<Vec<u64>>,
        asked: std::cell::Cell<u32>,
    }

    impl Driver {
        fn piece(&self, size: u64) -> Option<u64> {
            self.asked.set(self.asked.get() + 1);
            assert!(self.asked.get() < 1000, "it asks without end");
            let mut blocks = self.blocks.borrow_mut();
            if !blocks.iter().any(|used| used + size <= BLOCK) {
                (blocks.len() < self.most).then(|| blocks.push(0))?;
            }
            *blocks.iter_mut().rev().find(|used| **used + size <= BLOCK)? += size;
            Some(size)
        }
        fn take(most: usize, bytes: u64) -> (u64, usize) {
            let driver = Driver { most, blocks: vec![BLOCK / 2].into(), asked: 0.into() };
            let held = || Some(driver.blocks.borrow().len() as u64 * BLOCK);
            let kept = take_ahead(bytes, held, |size| driver.piece(size));
            assert!(kept.iter().all(|&size| size == 256), "only what is small is kept");
            (held().unwrap(), kept.len())
        }
    }

    #[test]
    fn memory_is_taken_ahead_as_far_as_the_driver_gives_it() {
        assert_eq!(Driver::take(100, AHEAD), (AHEAD, 6));
        // Never over what was asked for.
        assert_eq!(Driver::take(100, AHEAD - 1), (AHEAD - BLOCK, 5));
        assert_eq!(Driver::take(100, 0), (BLOCK, 0));
        // A driver that refuses the fourth block: the start goes on with three.
        assert_eq!(Driver::take(3, AHEAD), (3 * BLOCK, 2));
        assert_eq!(Driver::take(1, AHEAD), (BLOCK, 0));
    }

    #[test]
    fn an_allocator_that_does_not_grow_or_say_is_not_asked_for_ever() {
        let asked = std::cell::Cell::new(0);
        let piece = |size: u64| {
            asked.set(asked.get() + 1);
            Some(size)
        };
        assert!(take_ahead(AHEAD, || Some(0), piece).is_empty());
        assert_eq!(asked.get(), 16, "two blocks' worth");
        assert!(take_ahead(AHEAD, || None, piece).is_empty());
        assert_eq!(asked.get(), 16);
    }

    #[test]
    fn memory_ahead_is_a_fair_share() {
        // A Steam Deck in flight.
        let deck = of_meminfo("MemTotal:       15153388 kB\nMemFree:         4077520 kB\nMemAvailable:    8289076 kB\n").expect("both lines");
        assert_eq!(deck, (15153388 << 10, 8289076 << 10));
        assert_eq!(ahead(None, deck), AHEAD);
        assert_eq!(ahead(Some(640 << 20), deck), 640 << 20);
        // A laptop of 4 GiB, and one of 8 with little free.
        assert_eq!(ahead(None, (4 << 30, 3 << 30)), 1 << 30);
        assert_eq!(ahead(None, (8 << 30, 600 << 20)), 300 << 20);
        assert_eq!(of_meminfo("MemTotal: 1 kB\n"), None);
    }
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
    fn the_targets_go_from_the_least_memory_to_the_most() {
        assert!(TARGETS.windows(2).all(|pair| pair[0].memory < pair[1].memory), "{TARGETS:?}");
        assert_eq!(STEAM_DECK.memory, 774 << 20);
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
