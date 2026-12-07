//! Gamepads, through gilrs, as the browser's Gamepad API gives them to
//! the page: the standard layout (W3C Gamepad, "Remapping"), sticks
//! right and down positive, buttons 0 to 1. The page's bindings
//! (`input::bindings`) then work unchanged, the Steam Deck's controls
//! among them: Steam presents them as an Xbox pad.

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
    }
}

/// Every pad connected, read from gilrs after it has taken its events.
pub struct Pads {
    gilrs: Option<Gilrs>,
}

impl Pads {
    /// Pads, or none where the system gives none (no udev, say).
    pub fn new() -> Pads {
        let gilrs = Gilrs::new().map_err(|e| eprintln!("ezfs: no gamepads: {e}")).ok();
        Pads { gilrs }
    }

    pub fn read(&mut self, now: f64) -> Vec<input::Pad> {
        let Some(gilrs) = self.gilrs.as_mut() else { return Vec::new() };
        while gilrs.next_event().is_some() {}
        gilrs
            .gamepads()
            .map(|(id, gamepad)| {
                let buttons: Vec<f32> = BUTTONS.iter().map(|&b| gamepad.button_data(b).map_or(0.0, |d| d.value())).collect();
                let axes: Vec<f32> = AXES.iter().map(|&(a, _)| gamepad.axis_data(a).map_or(0.0, |d| d.value())).collect();
                let ids = gamepad.vendor_id().zip(gamepad.product_id());
                pad(usize::from(id) as u32, gamepad.name(), ids, gamepad.mapping_source() != gilrs::MappingSource::None, now, &buttons, &axes)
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
