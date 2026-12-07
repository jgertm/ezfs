//! The pause menu's editors, as pure functions of plain values: how left
//! and right step a field, the parts of a date and a time and how each
//! steps, and the key grid a value is typed on with a pad, a mouse or a
//! thumb (`pause`).

// Its test is a crate of its own with the settings it steps within.
#[cfg(test)]
#[path = "settings.rs"]
#[allow(dead_code)]
mod settings;

use crate::settings::{MAX_HAZE_HEIGHT, MAX_VISIBILITY, MIN_HAZE_HEIGHT, MIN_VISIBILITY, PRESSURE, TEMPERATURE};

/// `value` a step up (`up`) or down, to the next multiple of `by` that
/// way: 5.3 up by 1 is 6, down 5.
fn next(value: f64, by: f64, up: bool) -> f64 {
    // A hair's tolerance, so that 6.0000000001 down is 5, not 6.
    let x = value / by;
    let at = if up { (x + 1e-9).floor() + 1.0 } else { (x - 1e-9).ceil() - 1.0 };
    at * by
}

/// A weather field stepped by left or right, within what the settings
/// take (`settings`): the wind's direction by 10° round the compass,
/// its speed by a knot, the temperature by a degree, the pressure by a
/// hectopascal, the visibility by 1 km under 10, 5 under 50 and 10
/// above, the haze's height by 100 m. None for a field that is not a
/// number stepped so.
pub(crate) fn step(id: &str, value: f64, up: bool) -> Option<f64> {
    Some(match id {
        "wind-from" => next(value, 10.0, up).rem_euclid(360.0),
        "wind-speed" => next(value, 1.0, up).max(0.0),
        "temperature" => next(value, 1.0, up).clamp(TEMPERATURE.0, TEMPERATURE.1),
        "pressure" => next(value, 1.0, up).clamp(PRESSURE.0, PRESSURE.1),
        "visibility" => {
            // The rung the step is taken on: where the value is, going
            // up, and where it goes, going down.
            let on = |v: f64| if v < 10.0 { 1.0 } else if v < 50.0 { 5.0 } else { 10.0 };
            let by = if up { on(value) } else { on(value - 1e-9) };
            next(value, by, up).clamp(MIN_VISIBILITY, MAX_VISIBILITY)
        }
        "haze-height" => next(value, 100.0, up).clamp(MIN_HAZE_HEIGHT, MAX_HAZE_HEIGHT),
        _ => return None,
    })
}

/// A loading station's value stepped: by `by`, from none to its limit.
pub(crate) fn step_load(value: f64, by: f64, max: Option<f64>, up: bool) -> f64 {
    next(value, by, up).clamp(0.0, max.unwrap_or(f64::INFINITY))
}

/// The parts of a field edited part by part, as byte ranges of its text:
/// a date's year, month and day (2026-04-20), a time's hour and minute
/// (17:30). None for any other field.
pub(crate) fn parts(id: &str) -> &'static [(usize, usize)] {
    match id {
        "date" => &[(0, 4), (5, 7), (8, 10)],
        "time" => &[(0, 2), (3, 5)],
        _ => &[],
    }
}

/// The days in a month of the proleptic Gregorian calendar.
fn month_days(year: i64, month: u32) -> u32 {
    let (y, m) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    (sky::time::days_from_civil(y, m, 1) - sky::time::days_from_civil(year, month, 1)) as u32
}

/// A date's or a time's text with one part stepped: a day carries into
/// the month and the year, a month into the year, the day then kept
/// within its month (31 January a month on is 28 or 29 February); the
/// hour and the minute go round, without carrying. None where the text
/// is not yet a whole date or time.
pub(crate) fn step_part(id: &str, text: &str, part: usize, up: bool) -> Option<String> {
    let d = if up { 1 } else { -1 };
    match id {
        "date" => {
            let (y, m, day) = crate::settings::date(text)?;
            let (y, m, day) = match part {
                0 => (y + d, m, day),
                1 => {
                    let months = y * 12 + m as i64 - 1 + d;
                    (months.div_euclid(12), (months.rem_euclid(12) + 1) as u32, day)
                }
                _ => sky::time::civil_from_days(sky::time::days_from_civil(y, m, day) + d),
            };
            Some(format!("{y:04}-{m:02}-{:02}", day.min(month_days(y, m))))
        }
        "time" => {
            let seconds = crate::settings::time_of_day(text)?.round() as i64;
            let (h, min) = (seconds / 3600, seconds / 60 % 60);
            let (h, min) = if part == 0 { ((h + d).rem_euclid(24), min) } else { (h, (min + d).rem_euclid(60)) };
            Some(format!("{h:02}:{min:02}"))
        }
        _ => None,
    }
}

/// The key grid's columns.
pub(crate) const COLUMNS: usize = 11;

/// A key of the grid: a character it types, or erase, or done.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Key {
    Char(char),
    Erase,
    Done,
}
impl Key {
    pub(crate) fn label(self) -> String {
        match self {
            Key::Char(' ') => "Space".into(),
            Key::Char(c) => c.to_string(),
            Key::Erase => "←".into(),
            Key::Done => "↵".into(),
        }
    }
}

/// The grid: each key, its column and row, and how many columns it
/// takes. Five rows of eleven: the letters, the digits, what a field's
/// syntax uses (. , : / - +), erase, and a long space and done.
pub(crate) fn grid() -> Vec<(Key, usize, usize, usize)> {
    let mut keys = Vec::new();
    for (row, chars) in ["ABCDEFGHIJK", "LMNOPQRSTUV", "WXYZ0123456", "789.,:/-+"].iter().enumerate() {
        keys.extend(chars.chars().enumerate().map(|(col, c)| (Key::Char(c), col, row, 1)));
    }
    keys.push((Key::Erase, 9, 3, 2));
    keys.push((Key::Char(' '), 0, 4, 6));
    keys.push((Key::Done, 6, 4, 5));
    keys
}

/// The key a step from key `i` comes to: along the grid, round from the
/// last to the first (`vertical` false), or to the key of the row above
/// or below under the middle of this one, round from the bottom to the
/// top.
pub(crate) fn grid_move(i: usize, delta: isize, vertical: bool) -> usize {
    let keys = grid();
    let n = keys.len() as isize;
    if !vertical {
        return (i as isize + delta).rem_euclid(n) as usize;
    }
    let (_, col, row, span) = keys[i.min(keys.len() - 1)];
    let rows = keys.iter().map(|k| k.2).max().unwrap_or(0) as isize + 1;
    let to = (row as isize + delta).rem_euclid(rows) as usize;
    let middle = 2 * col + span;
    keys.iter()
        .position(|&(_, c, r, s)| r == to && 2 * c <= middle && middle < 2 * (c + s))
        .or_else(|| keys.iter().rposition(|k| k.2 == to))
        .unwrap_or(i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_snap_and_stay_within_limits() {
        assert_eq!(step("wind-from", 300.0, true), Some(310.0));
        assert_eq!(step("wind-from", 355.0, true), Some(0.0));
        assert_eq!(step("wind-from", 0.0, false), Some(350.0));
        assert_eq!(step("wind-speed", 0.0, false), Some(0.0));
        assert_eq!(step("visibility", 9.0, true), Some(10.0));
        assert_eq!(step("visibility", 10.0, true), Some(15.0));
        assert_eq!(step("visibility", 10.0, false), Some(9.0));
        assert_eq!(step("visibility", 50.0, false), Some(45.0));
        assert_eq!(step("visibility", 1.0, false), Some(MIN_VISIBILITY));
        assert_eq!(step("pressure", 1013.25, true), Some(1014.0));
        assert_eq!(step("clouds", 1.0, true), None);
    }

    #[test]
    fn date_and_time_parts_step_with_the_calendar() {
        assert_eq!(step_part("date", "2026-01-31", 1, true).as_deref(), Some("2026-02-28"));
        assert_eq!(step_part("date", "2028-01-31", 1, true).as_deref(), Some("2028-02-29"));
        assert_eq!(step_part("date", "2026-12-31", 2, true).as_deref(), Some("2027-01-01"));
        assert_eq!(step_part("date", "2026-01-15", 1, false).as_deref(), Some("2025-12-15"));
        assert_eq!(step_part("date", "2028-02-29", 0, true).as_deref(), Some("2029-02-28"));
        assert_eq!(step_part("time", "23:30", 0, true).as_deref(), Some("00:30"));
        assert_eq!(step_part("time", "17:00", 1, false).as_deref(), Some("17:59"));
        assert_eq!(step_part("date", "2026-0", 0, true), None);
    }

    #[test]
    fn the_grid_is_five_rows_of_eleven() {
        let keys = grid();
        for row in 0..5 {
            let used: usize = keys.iter().filter(|k| k.2 == row).map(|k| k.3).sum();
            assert_eq!(used, COLUMNS, "row {row}");
        }
        let at = |k: Key| keys.iter().position(|x| x.0 == k).unwrap();
        // Down from A is L; down from 9 (row 4) the space; up from done
        // the + over its middle.
        assert_eq!(keys[grid_move(at(Key::Char('A')), 1, true)].0, Key::Char('L'));
        assert_eq!(keys[grid_move(at(Key::Char('9')), 1, true)].0, Key::Char(' '));
        assert_eq!(keys[grid_move(at(Key::Done), -1, true)].0, Key::Char('+'));
        assert_eq!(keys[grid_move(at(Key::Char('A')), -1, true)].0, Key::Char(' '));
        assert_eq!(grid_move(keys.len() - 1, 1, false), 0);
    }
}
