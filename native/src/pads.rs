//! The gilrs adapter maps gamepads to the standard W3C Gamepad layout (see “Remapping”).
//! Stick values increase to the right and down. Button values range from zero to one.
//! The files in `input/devices/` say what each control does. Steam reports the Steam Deck controls as an Xbox gamepad.
//!
//! Under Steam, the program reads only the pads that Steam gives to games.
//! Steam lists the pads it reads itself in `SDL_GAMECONTROLLER_IGNORE_DEVICES`, as `0xVVVV/0xPPPP` USB ids.
//! Steam gives each of these pads to the game as a virtual pad. The program ignores the real pad,
//! so a press in Steam's menu does not also reach the flight.
//!
//! A joystick is read past the library and past Steam (`sticks`).
//!
//! The home button (Guide, Steam, PS) belongs to Steam and the system: its value is always zero.

use gilrs::{Axis, Button, Gilrs};

/// The standard layout's buttons, in its order.
pub const BUTTONS: [Button; 17] = [
    Button::South,
    Button::East,
    Button::West,
    Button::North,
    Button::LeftTrigger,
    Button::RightTrigger,
    Button::LeftTrigger2,
    Button::RightTrigger2,
    Button::Select,
    Button::Start,
    Button::LeftThumb,
    Button::RightThumb,
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
    Button::Mode,
];

/// The standard layout's axes, and whether gilrs has each the other
/// way: its sticks are up positive, the browser's down.
pub const AXES: [(Axis, bool); 4] = [(Axis::LeftStickX, false), (Axis::LeftStickY, true), (Axis::RightStickX, false), (Axis::RightStickY, true)];

/// A pad as the page reads it, from what gilrs says of it: its buttons'
/// values and its axes' in the orders above.
pub fn pad(index: u32, name: &str, ids: Option<(u16, u16)>, standard: bool, timestamp: f64, buttons: &[f32], axes: &[f32]) -> input::Pad {
    // As Chrome names a pad: its name and its USB ids.
    let id = match ids {
        Some((vendor, product)) => format!("{name} (STANDARD GAMEPAD Vendor: {vendor:04x} Product: {product:04x})"),
        None => name.to_string(),
    };
    input::Pad {
        index,
        id,
        mapping: if standard { "standard".into() } else { String::new() },
        timestamp,
        axes: AXES.iter().zip(axes).map(|(&(_, flip), &v)| if flip { -f64::from(v) } else { f64::from(v) }).collect(),
        buttons: buttons.iter().map(|&v| f64::from(v).clamp(0.0, 1.0)).collect(),
        tuning: Default::default(),
        own: Default::default(),
    }
}

/// The USB ids of the pads Steam reads itself: `SDL_GAMECONTROLLER_IGNORE_DEVICES`'s
/// list, `0x28de/0x1205,0x2dc8/0x301b`, as SDL reads it (`SDL_LoadVIDPIDListFromHint`).
pub fn ignored(list: &str) -> Vec<(u16, u16)> {
    let hex = |text: &str| u16::from_str_radix(text.trim().trim_start_matches("0x").trim_start_matches("0X"), 16).ok();
    list.split(',').filter_map(|entry| {
        let (vendor, product) = entry.split_once('/')?;
        Some((hex(vendor)?, hex(product)?))
    }).collect()
}

/// Every pad connected, read from gilrs after it has taken its events.
pub struct Pads {
    gilrs: Option<Gilrs>,
    /// The pads Steam reads itself (`ignored`).
    ignored: Vec<(u16, u16)>,
    #[cfg(target_os = "linux")]
    sticks: Option<crate::sticks::Sticks>,
    #[cfg(target_os = "linux")]
    awake: crate::awake::Awake,
}

impl Pads {
    /// No pads: a replay's inputs are the record's.
    pub fn none() -> Pads {
        Pads {
            gilrs: None,
            ignored: Vec::new(),
            #[cfg(target_os = "linux")]
            sticks: None,
            #[cfg(target_os = "linux")]
            awake: Default::default(),
        }
    }

    /// Pads, or none where the system gives none (no udev, say).
    pub fn new() -> Pads {
        let gilrs = Gilrs::new().map_err(|e| crate::log::line(&format!("no gamepads: {e}"))).ok();
        let ignored = ignored(&std::env::var("SDL_GAMECONTROLLER_IGNORE_DEVICES").unwrap_or_default());
        let pads = Pads {
            gilrs,
            ignored,
            #[cfg(target_os = "linux")]
            sticks: Some(Default::default()),
            #[cfg(target_os = "linux")]
            awake: Default::default(),
        };
        if let Some(gilrs) = &pads.gilrs {
            for (_, gamepad) in gilrs.gamepads() {
                crate::log::line(&format!("pad: found {}", pads.describe(&gamepad)));
            }
        }
        pads
    }

    /// A pad's name, ids, and whether Steam reads it, for the log.
    fn describe(&self, gamepad: &gilrs::Gamepad) -> String {
        let ids = gamepad.vendor_id().zip(gamepad.product_id());
        let ids = ids.map_or(String::new(), |(v, p)| format!(" {v:04x}:{p:04x}"));
        let steam = if self.steam_reads(gamepad) { ", ignored: Steam reads it" } else { "" };
        format!("{}{ids}{steam}", gamepad.name())
    }

    fn steam_reads(&self, gamepad: &gilrs::Gamepad) -> bool {
        gamepad.vendor_id().zip(gamepad.product_id()).is_some_and(|ids| self.ignored.contains(&ids))
    }

    /// The joysticks, which this program reads itself (`sticks`): Steam
    /// may read one too, but gives the game a gamepad in its place.
    #[cfg(target_os = "linux")]
    fn joysticks(&mut self, now: f64) -> Vec<(crate::sticks::Stick, u32)> {
        let Some(sticks) = self.sticks.as_mut() else { return Vec::new() };
        let sticks = sticks.read(now);
        self.awake.frame(&sticks, now);
        sticks
    }

    #[cfg(not(target_os = "linux"))]
    fn joysticks(&mut self, _: f64) -> Vec<(crate::sticks::Stick, u32)> {
        Vec::new()
    }

    pub fn read(&mut self, now: f64) -> Vec<input::Pad> {
        let sticks = self.joysticks(now);
        let mut pads = self.gamepads(now, &sticks);
        // One that we do not know but the library does is a gamepad.
        let gamepad = |stick: &crate::sticks::Stick| !stick.known() && pads.iter().any(|(ids, _)| *ids == Some((stick.vendor, stick.product)));
        let ours: Vec<_> = sticks.iter().filter(|(stick, _)| !gamepad(stick)).map(|(stick, index)| (None, stick.pad(*index, now))).collect();
        pads.extend(ours);
        pads.into_iter().map(|(_, pad)| pad).collect()
    }

    /// The gamepads the library reads, each with its USB ids; none that
    /// is one of `sticks`, but for one it has a layout for.
    fn gamepads(&mut self, now: f64, sticks: &[(crate::sticks::Stick, u32)]) -> Vec<(Option<(u16, u16)>, input::Pad)> {
        let Some(gilrs) = self.gilrs.as_mut() else { return Vec::new() };
        let mut changes = Vec::new();
        while let Some(event) = gilrs.next_event() {
            match event.event {
                gilrs::EventType::Connected => changes.push((event.id, "connected")),
                gilrs::EventType::Disconnected => changes.push((event.id, "disconnected")),
                _ => {}
            }
        }
        let gilrs = self.gilrs.as_ref().expect("checked above");
        for (id, change) in changes {
            crate::log::line(&format!("pad: {change} {}", self.describe(&gilrs.gamepad(id))));
        }
        gilrs
            .gamepads()
            .filter(|(_, gamepad)| !self.steam_reads(gamepad))
            .filter(|(_, gamepad)| {
                let ids = gamepad.vendor_id().zip(gamepad.product_id());
                let mapped = gamepad.mapping_source() == gilrs::MappingSource::SdlMappings;
                !sticks.iter().any(|(stick, _)| Some((stick.vendor, stick.product)) == ids && (stick.known() || !mapped))
            })
            .map(|(id, gamepad)| {
                let buttons: Vec<f32> = BUTTONS.iter().map(|&b| if b == Button::Mode { 0.0 } else { gamepad.button_data(b).map_or(0.0, |d| d.value()) }).collect();
                let axes: Vec<f32> = AXES.iter().map(|&(a, _)| gamepad.axis_data(a).map_or(0.0, |d| d.value())).collect();
                let ids = gamepad.vendor_id().zip(gamepad.product_id());
                (ids, pad(usize::from(id) as u32, gamepad.name(), ids, gamepad.mapping_source() != gilrs::MappingSource::None, now, &buttons, &axes))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stick pushed up and right, the bottom face button and the right
    /// trigger half pressed reach the page as the browser would give them.
    #[test]
    fn steam_s_list_of_its_pads_reads_as_sdl_reads_it() {
        assert_eq!(ignored("0x28de/0x1205,0x2dc8/0x301b"), [(0x28de, 0x1205), (0x2dc8, 0x301b)]);
        assert_eq!(ignored(" 0x045E/0x028E , junk,0x1/"), [(0x045e, 0x028e)]);
        assert!(ignored("").is_empty());
    }

    #[test]
    fn a_pad_reads_as_the_browser_s_standard_layout() {
        let mut buttons = [0.0f32; 17];
        buttons[0] = 1.0;
        buttons[7] = 0.5;
        let pad = pad(0, "Steam Deck", Some((0x28de, 0x1205)), true, 12.0, &buttons, &[0.5, 1.0, 0.0, -0.25]);
        assert_eq!(pad.mapping, "standard");
        assert_eq!(pad.id, "Steam Deck (STANDARD GAMEPAD Vendor: 28de Product: 1205)");
        assert_eq!(pad.axes, [0.5, -1.0, 0.0, 0.25]);
        assert_eq!(pad.buttons[0], 1.0);
        assert_eq!(pad.buttons[7], 0.5);
        // Flies: right trigger is throttle up, as in the page.
        let tracking = input::gamepad::poll(&input::Tracking::default(), &[pad], &input::Saved::new()).0;
        assert!(tracking.pad.is_some());
    }
}
