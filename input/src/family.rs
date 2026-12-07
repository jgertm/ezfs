//! Which family a pad is of, from the id the browser reports, and what
//! that family prints on each button of the standard layout: the
//! controls page draws the pad in hand with its own names
//! (`app/src/readout.rs`).
//!
//! The id carries the USB vendor: Chrome writes "… (STANDARD GAMEPAD
//! Vendor: 28de Product: 11ff)", Firefox "28de-11ff-…", and the native
//! program as Chrome does (`native/src/pads.rs`). The vendors are the
//! USB-IF's: Valve 28de, Microsoft 045e, Sony 054c, Nintendo 057e.

/// A family of pads, by the layout of its controls and their names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Valve: the Steam Deck, as Steam presents it.
    Deck,
    Xbox,
    PlayStation,
    /// Nintendo: the bottom face button is B, the right A.
    Nintendo,
    /// Any other: named as the standard layout's places are.
    Generic,
}

/// The vendor's four hexadecimal digits in a pad's id, in either
/// browser's way of writing it.
fn vendor(id: &str) -> Option<String> {
    if let Some(at) = id.find("Vendor: ") {
        return id.get(at + 8..at + 12).map(str::to_ascii_lowercase);
    }
    let mut parts = id.splitn(3, '-');
    match (parts.next(), parts.next()) {
        (Some(v), Some(p)) if v.len() == 4 && p.len() == 4 && v.chars().chain(p.chars()).all(|c| c.is_ascii_hexdigit()) => {
            Some(v.to_ascii_lowercase())
        }
        _ => None,
    }
}

impl Family {
    pub fn of(id: &str) -> Family {
        match vendor(id).as_deref() {
            Some("28de") => Family::Deck,
            Some("045e") => Family::Xbox,
            Some("054c") => Family::PlayStation,
            Some("057e") => Family::Nintendo,
            _ => Family::Generic,
        }
    }

    /// What the family prints on button `index` of the standard layout.
    pub fn name(self, index: usize) -> &'static str {
        const COMMON: [&str; 17] = ["A", "B", "X", "Y", "L1", "R1", "L2", "R2", "VIEW", "MENU", "L3", "R3", "↑", "↓", "←", "→", "HOME"];
        let own: &[(usize, &str)] = match self {
            Family::Deck => &[(9, "≡"), (16, "STEAM")],
            Family::Xbox => &[(4, "LB"), (5, "RB"), (6, "LT"), (7, "RT"), (16, "XBOX")],
            // Cross, circle, square, triangle: the font has a cross of box
            // drawing, the rest as shapes.
            Family::PlayStation => &[(0, "╳"), (1, "○"), (2, "□"), (3, "△"), (8, "CREATE"), (9, "OPTIONS"), (16, "PS")],
            Family::Nintendo => &[(0, "B"), (1, "A"), (2, "Y"), (3, "X"), (4, "L"), (5, "R"), (6, "ZL"), (7, "ZR"), (8, "−"), (9, "+")],
            Family::Generic => &[],
        };
        own.iter().find(|(i, _)| *i == index).map_or_else(|| COMMON.get(index).copied().unwrap_or("?"), |(_, n)| n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_from_either_browser() {
        assert_eq!(Family::of("Microsoft X-Box 360 pad 0 (STANDARD GAMEPAD Vendor: 28de Product: 11ff)"), Family::Deck);
        assert_eq!(Family::of("Xbox Wireless Controller (STANDARD GAMEPAD Vendor: 045e Product: 0b13)"), Family::Xbox);
        assert_eq!(Family::of("054c-0ce6-DualSense Wireless Controller"), Family::PlayStation);
        assert_eq!(Family::of("Pro Controller (STANDARD GAMEPAD Vendor: 057e Product: 2009)"), Family::Nintendo);
        assert_eq!(Family::of("8BitDo Pro 2 (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)"), Family::Generic);
        assert_eq!(Family::of("touch"), Family::Generic);
    }

    #[test]
    fn names_by_place() {
        assert_eq!(Family::Nintendo.name(0), "B");
        assert_eq!(Family::Xbox.name(0), "A");
        assert_eq!(Family::PlayStation.name(3), "△");
        assert_eq!(Family::Xbox.name(7), "RT");
        assert_eq!(Family::Deck.name(9), "≡");
        // Every name can be drawn.
        for f in [Family::Deck, Family::Xbox, Family::PlayStation, Family::Nintendo, Family::Generic] {
            for i in 0..17 {
                assert_ne!(f.name(i), "?");
            }
        }
    }
}
