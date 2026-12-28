//! A link to a recorded flight on a map of tar1090, the page that ADS-B
//! Exchange, adsb.lol and others show: its `README-query.md`, "showTrace",
//! <https://github.com/wiedehopf/tar1090/blob/master/README-query.md>.
//!
//! The link says only which aircraft, and when. Its host is not used, and
//! nothing is ever asked of an address that a link gives.
//!
//! | Key | Value |
//! |---|---|
//! | `icao` | the aircraft's address, hex; the first of several |
//! | `showTrace` | the UTC day, as `2024-07-04` |
//! | `startTime`, `endTime` | only what is between them, UTC, as `08:31:30` |
//! | `timestamp` | a moment, POSIX seconds |
//!
//! The case of a key does not matter.

use crate::DAY;

/// Which part of a recording is to be flown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wanted {
    /// UTC, POSIX seconds.
    pub from: Option<f64>,
    pub to: Option<f64>,
    /// The moment to start at.
    pub at: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// Six hex digits, small letters, after `~` where the address is not
    /// from ICAO's list.
    pub icao: String,
    /// The start of its UTC day, POSIX seconds; None for the latest.
    pub day: Option<f64>,
    pub wanted: Wanted,
}

/// The start of a day given as `2024-07-04`, POSIX seconds.
pub fn day(value: &str) -> Option<f64> {
    let parts: Vec<&str> = value.split('-').collect();
    let [year, month, day] = parts.as_slice() else { return None };
    let (year, month, day) = (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    let in_range = (1970..=9999).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day);
    let days = in_range.then(|| civil::days_from_civil(year, month, day))?;
    (civil::civil_from_days(days) == (year, month, day)).then_some(days as f64 * DAY)
}

/// The seconds of a day at `08:31:30` or `08:31`.
fn time(value: &str) -> Option<f64> {
    let parts: Option<Vec<u32>> = value.split(':').map(|p| p.parse().ok()).collect();
    match parts?.as_slice() {
        &[h @ 0..=23, m @ 0..=59] => Some(f64::from(h * 3600 + m * 60)),
        &[h @ 0..=23, m @ 0..=59, s @ 0..=59] => Some(f64::from(h * 3600 + m * 60 + s)),
        _ => None,
    }
}

/// An aircraft's address as a link or a file has it.
pub fn icao(value: &str) -> Option<String> {
    let first = value.split(',').next()?.trim().to_ascii_lowercase();
    let digits = first.strip_prefix('~').unwrap_or(&first);
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit())).then_some(first)
}

/// A value of an address with its `%2C` and the like read. What is not
/// text after that is None.
pub fn decoded(value: &str) -> Option<String> {
    let mut rest = value.as_bytes();
    let mut bytes = Vec::new();
    while let Some((&first, after)) = rest.split_first() {
        let digits = after.get(..2).filter(|_| first == b'%').and_then(|d| u8::from_str_radix(std::str::from_utf8(d).ok()?, 16).ok());
        bytes.push(digits.unwrap_or(first));
        rest = if digits.is_some() { &after[2..] } else { after };
    }
    String::from_utf8(bytes).ok()
}

/// Text as a value of an address: all but letters, digits and `-._~` as
/// `%2C` and the like.
pub fn encoded(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Reads a link whose own `%2C` and the like are read already. It may be
/// its query alone.
pub fn read(link: &str) -> Result<Link, String> {
    let query = link.split_once('?').map_or(link, |(_, query)| query);
    let query = query.split('#').next().unwrap_or("");
    let value = |key: &str| query.split('&').filter_map(|pair| pair.split_once('=')).find(|(k, v)| k.eq_ignore_ascii_case(key) && !v.is_empty()).map(|(_, v)| v);
    let read = |key: &str, of: fn(&str) -> Option<f64>| value(key).map(|v| of(v).ok_or_else(|| format!("{key}={v} is not correct."))).transpose();
    let icao = value("icao").and_then(icao).ok_or("The link does not give an aircraft.")?;
    let at = read("timestamp", |v| v.parse().ok().filter(|t: &f64| (0.0..1e11).contains(t)))?;
    let day = read("showTrace", day)?.or(at.map(|t| (t / DAY).floor() * DAY));
    let clock = |key| Ok::<_, String>(read(key, time)?.zip(day).map(|(t, day)| day + t));
    Ok(Link { icao, day, wanted: Wanted { from: clock("startTime")?, to: clock("endTime")?, at } })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_says_which_aircraft_and_when() {
        // 2024-07-04 00:00 UTC, and the README's own moment on that day.
        let day = 1_720_051_200.0;
        let got = read("https://globe.example.org/?icao=71BE20&lat=37.5&zoom=9.1&showtrace=2024-07-04&startTime=08:31:30&endTime=08:38&timestamp=1720081992").unwrap();
        assert_eq!(got, Link { icao: "71be20".into(), day: Some(day), wanted: Wanted { from: Some(day + 30_690.0), to: Some(day + 31_080.0), at: Some(1_720_081_992.0) } });
        assert_eq!(read("?icao=~2b3d1e,71be20").unwrap(), Link { icao: "~2b3d1e".into(), day: None, wanted: Wanted::default() });
        assert_eq!(read("icao=71be20&timestamp=1720081992").unwrap().day, Some(day));
    }

    #[test]
    fn a_link_goes_through_an_address() {
        let link = "https://globe.example.org/?icao=71be20,~2b3d1e&showTrace=2024-07-04#a é%";
        assert!(!encoded(link).contains(['&', '?', '#', ' ']));
        assert_eq!(decoded(&encoded(link)).as_deref(), Some(link));
        assert_eq!(decoded("100%&%zz%").as_deref(), Some("100%&%zz%"));
        assert_eq!(decoded("%ff"), None);
    }

    #[test]
    fn a_link_that_is_none_is_refused() {
        for bad in ["", "https://example.org/", "?icao=71be2", "?icao=../../x", "?icao=71be20&showTrace=2024-02-30", "?icao=71be20&showTrace=2024-07-04&startTime=25:00"] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }
}
