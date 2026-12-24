//! Joysticks on Linux, read from the kernel's event devices.
//!
//! The library that reads the gamepads (`pads`) drops a movement smaller
//! than 1 % and takes a dead zone from the kernel, which for a joystick
//! is an eighth of its travel: right for a thumb's stick, and nothing of
//! what a hand's is for. It also does not know where a lever is until the
//! lever moves. So this asks the kernel for each axis's position and
//! range in every frame, and takes the presses from the events, so that
//! one shorter than a frame counts. It opens the devices to read only,
//! and takes them from no one else.
//!
//! A device is a joystick here if `input::joystick::MODELS` has it, or if
//! its first button is `BTN_JOYSTICK` and it is no gamepad: then its axes
//! are given in the order of `input::joystick::GENERIC`, by their codes.
//! The code numbers are those of `linux/input-event-codes.h`.

use input::joystick;

/// The first button of a joystick, of a gamepad, and past a joystick's
/// first sixteen.
const BTN_JOYSTICK: usize = 0x120;
const BTN_GAMEPAD: usize = 0x130;
const KEYS: usize = 0x300;
/// The axes X, Y, Z, RX, RY, RZ, THROTTLE, RUDDER, and the first hat's.
const AXES: [usize; 10] = [0, 1, 2, 3, 4, 5, 6, 7, 16, 17];
const X: usize = 0;
const Y: usize = 1;
const RZ: usize = 5;
const THROTTLE: usize = 6;
const HAT_X: usize = 16;
const HAT_Y: usize = 17;

/// One axis as the kernel has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    pub code: usize,
    pub value: i32,
    pub min: i32,
    pub max: i32,
}

impl Axis {
    /// -1..1, over the whole range.
    fn position(&self) -> f64 {
        if self.max <= self.min { 0.0 } else { (2.0 * f64::from(self.value) - f64::from(self.min) - f64::from(self.max)) / (f64::from(self.max) - f64::from(self.min)) }
    }
}

/// A joystick at one moment: `buttons` are the codes of all it has, and
/// whether each is held.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stick {
    pub name: String,
    pub vendor: u16,
    pub product: u16,
    pub axes: Vec<Axis>,
    pub buttons: Vec<(usize, bool)>,
}

impl Stick {
    pub fn known(&self) -> bool {
        joystick::model(self.vendor, self.product, &self.name).is_some()
    }

    /// Where each axis is, -1..1.
    #[cfg(target_os = "linux")]
    pub fn positions(&self) -> Vec<f64> {
        self.axes.iter().map(Axis::position).collect()
    }

    fn axis(&self, code: usize) -> Option<&Axis> {
        self.axes.iter().find(|axis| axis.code == code)
    }

    /// Whether it is one of ours: a joystick we know, or one that has a
    /// stick and a joystick's buttons. A lever at an end of its travel is
    /// no stick: throttles and pedals we do not know stay out, by name.
    pub fn is_joystick(&self) -> bool {
        let has = |code| self.buttons.iter().any(|&(b, _)| b == code);
        let name = self.name.to_lowercase();
        let other = ["throttle", "quadrant", "pedal", "rudder"].iter().any(|word| name.contains(word));
        self.known() || (has(BTN_JOYSTICK) && !has(BTN_GAMEPAD) && !other && self.axis(X).is_some() && self.axis(Y).is_some())
    }

    /// As the browser's Gamepad API would give it: every axis and button
    /// in the order of its codes, as Chrome on Linux numbers them; or a
    /// stick we do not know, in the order of `joystick::GENERIC`.
    pub fn pad(&self, index: u32, timestamp: f64) -> input::Pad {
        let known = self.known();
        let ids = format!("Vendor: {:04x} Product: {:04x}", self.vendor, self.product);
        let axes = if known {
            self.axes.iter().map(Axis::position).collect()
        } else {
            [X, Y, RZ, THROTTLE, HAT_X, HAT_Y].iter().map(|&code| self.axis(code).map_or(0.0, Axis::position)).collect()
        };
        input::Pad {
            index,
            id: if known { format!("{} ({ids})", self.name) } else { format!("{} ({ids}) {}", self.name, joystick::GENERIC_ID) },
            mapping: if known { String::new() } else { joystick::GENERIC_MAPPING.into() },
            timestamp,
            axes,
            buttons: self.buttons.iter().map(|&(_, down)| down as u8 as f64).collect(),
            tuning: Default::default(),
            hand: None,
        }
    }
}

/// The numbers our joysticks have among the pads: past any of the
/// gamepads', short of the touch controls' and the mouse's.
const INDEX: u32 = 1 << 16;

#[cfg(target_os = "linux")]
pub use device::Sticks;

#[cfg(target_os = "linux")]
mod device {
    use std::collections::HashMap;
    use std::fs::File;
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::path::PathBuf;

    use super::{AXES, Axis, BTN_JOYSTICK, INDEX, KEYS, Stick};

    /// How often the devices are looked for, ms.
    const LOOK: f64 = 1000.0;
    /// `struct input_event`: the time, two longs, then type, code and
    /// value.
    const EVENT: usize = 24;
    const EV_KEY: u16 = 1;

    /// An `ioctl` that reads `N` bytes: `_IOR('E', number, N)`.
    fn ask<const N: usize>(file: &File, number: usize) -> Option<[u8; N]> {
        let mut bytes = [0u8; N];
        let request = 2 << 30 | N << 16 | (b'E' as usize) << 8 | number;
        // SAFETY: the kernel writes at most the `N` bytes that the
        // request says there are.
        let got = unsafe { libc::ioctl(file.as_raw_fd(), request as _, bytes.as_mut_ptr()) };
        (got >= 0).then_some(bytes)
    }

    fn bit(bytes: &[u8], at: usize) -> bool {
        bytes.get(at / 8).is_some_and(|b| b >> (at % 8) & 1 == 1)
    }

    /// `EVIOCGABS`: a `struct input_absinfo`, whose first three numbers
    /// are the value, the least and the most.
    fn axis(file: &File, code: usize) -> Option<Axis> {
        let info = ask::<24>(file, 0x40 + code)?;
        let number = |at: usize| i32::from_ne_bytes(info[4 * at..4 * at + 4].try_into().expect("four bytes"));
        Some(Axis { code, value: number(0), min: number(1), max: number(2) })
    }

    struct Open {
        file: File,
        stick: Stick,
        index: u32,
        path: PathBuf,
    }

    impl Open {
        /// The device at `path`, if it is a joystick.
        fn new(path: &PathBuf, index: u32) -> Option<Open> {
            let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
            // EVIOCGID, EVIOCGNAME, EVIOCGBIT of EV_KEY and of EV_ABS.
            let id = ask::<8>(&file, 0x02)?;
            let name = ask::<128>(&file, 0x06)?;
            let keys = ask::<{ KEYS / 8 }>(&file, 0x20 + EV_KEY as usize)?;
            let axes = ask::<8>(&file, 0x20 + 3)?;
            let id = |at: usize| u16::from_ne_bytes([id[at], id[at + 1]]);
            let stick = Stick {
                name: String::from_utf8_lossy(&name).trim_end_matches('\0').to_string(),
                vendor: id(2),
                product: id(4),
                axes: AXES.iter().filter(|&&code| bit(&axes, code)).filter_map(|&code| axis(&file, code)).collect(),
                buttons: (BTN_JOYSTICK..KEYS).filter(|&code| bit(&keys, code)).map(|code| (code, false)).collect(),
            };
            stick.is_joystick().then_some(Open { file, stick, index, path: path.clone() })
        }

        /// Where everything is now; nothing once the device has gone.
        fn read(&mut self) -> Option<()> {
            // The presses since the last frame, however short.
            let mut events = [0u8; 64 * EVENT];
            let mut pressed = Vec::new();
            loop {
                match self.file.read(&mut events) {
                    Ok(0) => return None,
                    Ok(n) => pressed.extend(events[..n].chunks_exact(EVENT).filter_map(|e| {
                        let number = |at: usize| u16::from_ne_bytes([e[at], e[at + 1]]);
                        (number(16) == EV_KEY && number(20) == 1).then_some(number(18) as usize)
                    })),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => return None,
                }
            }
            for at in &mut self.stick.axes {
                *at = axis(&self.file, at.code)?;
            }
            // EVIOCGKEY.
            let keys = ask::<{ KEYS / 8 }>(&self.file, 0x18)?;
            for (code, down) in &mut self.stick.buttons {
                *down = bit(&keys, *code) || pressed.contains(code);
            }
            Some(())
        }
    }

    /// Every joystick connected.
    #[derive(Default)]
    pub struct Sticks {
        open: Vec<Open>,
        /// The devices looked at, by path, each by its inode and when it
        /// last changed: a device that is not ours is not opened again.
        seen: HashMap<PathBuf, (u64, i64, i64)>,
        looked: Option<f64>,
    }

    impl Sticks {
        fn look(&mut self) {
            let Ok(entries) = std::fs::read_dir("/dev/input") else { return };
            let mut there = HashMap::new();
            for path in entries.filter_map(|e| Some(e.ok()?.path())) {
                let event = path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("event"));
                let Some(meta) = std::fs::metadata(&path).ok().filter(|_| event) else { continue };
                // Its permissions are given to the player a moment after
                // it appears, which changes its time.
                let now = (meta.ino(), meta.ctime(), meta.ctime_nsec());
                let new = self.seen.get(&path) != Some(&now);
                there.insert(path.clone(), now);
                if !new || self.open.iter().any(|open| open.path == path) {
                    continue;
                }
                let index = (INDEX..).find(|i| self.open.iter().all(|o| o.index != *i)).expect("a free number");
                if let Some(open) = Open::new(&path, index) {
                    crate::log::line(&format!("pad: joystick {} {:04x}:{:04x}", open.stick.name, open.stick.vendor, open.stick.product));
                    self.open.push(open);
                }
            }
            self.seen = there;
        }

        /// The joysticks at `now`, ms.
        pub fn read(&mut self, now: f64) -> Vec<(Stick, u32)> {
            if self.looked.is_none_or(|then| now - then >= LOOK) {
                self.looked = Some(now);
                self.look();
            }
            self.open.retain_mut(|open| {
                let there = open.read().is_some();
                if !there {
                    crate::log::line(&format!("pad: joystick gone {}", open.stick.name));
                }
                there
            });
            self.open.iter().map(|open| (open.stick.clone(), open.index)).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(code: usize, value: i32, max: i32) -> Axis {
        Axis { code, value, min: 0, max }
    }

    fn stick(name: &str, (vendor, product): (u16, u16), axes: &[Axis], buttons: &[usize]) -> Stick {
        Stick { name: name.into(), vendor, product, axes: axes.to_vec(), buttons: buttons.iter().map(|&b| (b, b == BTN_JOYSTICK)).collect() }
    }

    /// The pad as the simulator takes it.
    fn taken(stick: &Stick) -> input::Pad {
        input::gamepad::poll(&input::Tracking::default(), &[stick.pad(INDEX, 1.0)], &input::Saved::new()).0.pad.expect("it flies")
    }

    #[test]
    fn a_stick_we_know_keeps_the_kernel_s_order() {
        let axes = [axis(0, 4095, 4095), axis(1, 0, 4095), axis(2, 2047, 2047), axis(3, 512, 1023), axis(4, 512, 1023), axis(RZ, 0, 2047)];
        let evo = stick("VKBsim Gladiator EVO R", (0x231d, 0x0200), &axes, &[BTN_JOYSTICK, BTN_JOYSTICK + 1]);
        assert!(evo.known() && evo.is_joystick());
        let pad = taken(&evo);
        // Right, forward, twisted right, the lever at full, the trigger.
        assert_eq!((pad.axes[0], pad.axes[1], pad.axes[joystick::TWIST], pad.buttons[0]), (1.0, -1.0, 1.0, 1.0));
        assert_eq!(pad.hand.and_then(|hand| hand.lever), Some(1.0));
    }

    #[test]
    fn a_stick_we_do_not_know_flies_by_its_codes() {
        // A rudder and a second slider that ours does not use, between.
        let axes = [axis(0, 0, 1023), axis(1, 1023, 1023), axis(RZ, 255, 255), axis(THROTTLE, 0, 255), axis(7, 9, 255), Axis { code: HAT_X, value: 1, min: -1, max: 1 }, Axis { code: HAT_Y, value: 0, min: -1, max: 1 }];
        let some = stick("Some Joystick", (0x1234, 0x5678), &axes, &[BTN_JOYSTICK]);
        assert!(!some.known() && some.is_joystick());
        let pad = taken(&some);
        assert_eq!((pad.axes[0], pad.axes[1], pad.axes[joystick::TWIST]), (-1.0, 1.0, 1.0));
        assert_eq!((pad.buttons[0], pad.buttons[joystick::HAT_RIGHT]), (1.0, 1.0));
        assert_eq!(pad.hand.and_then(|hand| hand.lever), Some(1.0));
    }

    #[test]
    fn gamepads_and_throttles_we_do_not_know_are_not_ours() {
        let axes = [axis(0, 0, 255), axis(1, 0, 255)];
        assert!(!stick("Some Pad", (1, 2), &axes, &[BTN_GAMEPAD]).is_joystick());
        assert!(!stick("Some Throttle Quadrant", (1, 2), &axes, &[BTN_JOYSTICK]).is_joystick());
        assert!(!stick("A mouse", (1, 2), &axes, &[]).is_joystick());
    }
}
