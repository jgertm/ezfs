//! Time scales.
//!
//! The simulation keeps time as UTC: seconds since 1970-01-01 00:00 UTC
//! counted as POSIX does, every day 86,400 seconds long, so a leap
//! second is not a second of its own. The ephemerides want Terrestrial
//! Time (TT), which runs evenly, and the earth's rotation wants UT1.
//!
//! - TT = TAI + 32.184 s exactly (IAU 1991 Resolution A4).
//! - TAI - UTC is a whole number of seconds since 1972, changed by leap
//!   seconds that the IERS announces in its Bulletin C: `LEAP_SECONDS`.
//! - UT1 - UTC is kept within 0.9 s by those leap seconds, and is taken
//!   as zero here. That turns the sky by at most 0.004 degrees.
//!
//! Before 1972 UTC was not stepped by whole seconds; TAI - UTC is taken
//! as its 1972 value, 10 s, which is wrong by up to a few seconds in the
//! 1960s and by more before. After the last leap second in the table it
//! is taken to stay as it is, as JPL Horizons does too. Either way an
//! error of a minute moves the moon by 0.008 degrees.

/// Seconds in a day.
pub const DAY: f64 = 86_400.0;

/// The Julian date of the POSIX epoch, 1970-01-01 00:00 UTC.
const JD_UNIX_EPOCH: f64 = 2_440_587.5;

/// The Julian date of J2000.0, 2000-01-01 12:00 TT.
pub const J2000: f64 = 2_451_545.0;

/// Days in a Julian century.
pub const CENTURY: f64 = 36_525.0;

/// TAI - UTC, s, from the start of each day given as a POSIX time: the
/// IERS's table of leap seconds (Bulletin C 72, July 2026, which
/// announced none for the end of 2026; also the file tai-utc.dat that
/// the US Naval Observatory published).
const LEAP_SECONDS: [(i64, f64); 28] = [
    (63_072_000, 10.0),    // 1972-01-01
    (78_796_800, 11.0),    // 1972-07-01
    (94_694_400, 12.0),    // 1973-01-01
    (126_230_400, 13.0),   // 1974-01-01
    (157_766_400, 14.0),   // 1975-01-01
    (189_302_400, 15.0),   // 1976-01-01
    (220_924_800, 16.0),   // 1977-01-01
    (252_460_800, 17.0),   // 1978-01-01
    (283_996_800, 18.0),   // 1979-01-01
    (315_532_800, 19.0),   // 1980-01-01
    (362_793_600, 20.0),   // 1981-07-01
    (394_329_600, 21.0),   // 1982-07-01
    (425_865_600, 22.0),   // 1983-07-01
    (489_024_000, 23.0),   // 1985-07-01
    (567_993_600, 24.0),   // 1988-01-01
    (631_152_000, 25.0),   // 1990-01-01
    (662_688_000, 26.0),   // 1991-01-01
    (709_948_800, 27.0),   // 1992-07-01
    (741_484_800, 28.0),   // 1993-07-01
    (773_020_800, 29.0),   // 1994-07-01
    (820_454_400, 30.0),   // 1996-01-01
    (867_715_200, 31.0),   // 1997-07-01
    (915_148_800, 32.0),   // 1999-01-01
    (1_136_073_600, 33.0), // 2006-01-01
    (1_230_768_000, 34.0), // 2009-01-01
    (1_341_100_800, 35.0), // 2012-07-01
    (1_435_708_800, 36.0), // 2015-07-01
    (1_483_228_800, 37.0), // 2017-01-01
];

/// TAI - UTC at a POSIX time, s.
pub fn tai_minus_utc(utc: f64) -> f64 {
    LEAP_SECONDS
        .iter()
        .rev()
        .find(|(from, _)| utc >= *from as f64)
        .map_or(LEAP_SECONDS[0].1, |(_, seconds)| *seconds)
}

/// TT - UTC at a POSIX time, s.
pub fn tt_minus_utc(utc: f64) -> f64 {
    tai_minus_utc(utc) + 32.184
}

/// The Julian date in UT1 (taken as UTC) of a POSIX time.
pub fn jd_ut1(utc: f64) -> f64 {
    JD_UNIX_EPOCH + utc / DAY
}

/// The Julian date in TT of a POSIX time.
pub fn jd_tt(utc: f64) -> f64 {
    jd_ut1(utc) + tt_minus_utc(utc) / DAY
}

/// Julian centuries of TT since J2000.0.
pub fn centuries_tt(utc: f64) -> f64 {
    (jd_tt(utc) - J2000) / CENTURY
}

/// Days since 1970-01-01 of a date in the proleptic Gregorian calendar:
/// Howard Hinnant's `days_from_civil`
/// (https://howardhinnant.github.io/date_algorithms.html).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = month as i64;
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day as i64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The date of a day counted from 1970-01-01: the inverse of
/// `days_from_civil`.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u32;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 } as u32;
    let year = year_of_era + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

/// A POSIX time from a UTC date and time of day.
pub fn utc(year: i64, month: u32, day: u32, hour: u32, minute: u32, second: f64) -> f64 {
    days_from_civil(year, month, day) as f64 * DAY + (hour * 3600 + minute * 60) as f64 + second
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_leap_second_table_starts_each_entry_at_midnight_of_its_date() {
        let dates = [
            (1972, 1), (1972, 7), (1973, 1), (1974, 1), (1975, 1), (1976, 1), (1977, 1),
            (1978, 1), (1979, 1), (1980, 1), (1981, 7), (1982, 7), (1983, 7), (1985, 7),
            (1988, 1), (1990, 1), (1991, 1), (1992, 7), (1993, 7), (1994, 7), (1996, 1),
            (1997, 7), (1999, 1), (2006, 1), (2009, 1), (2012, 7), (2015, 7), (2017, 1),
        ];
        for ((year, month), (from, seconds)) in dates.iter().zip(LEAP_SECONDS) {
            assert_eq!(days_from_civil(*year, *month, 1) * 86_400, from, "{year}-{month}");
            assert_eq!(tai_minus_utc(from as f64), seconds);
            assert_eq!(tai_minus_utc(from as f64 - 0.5), seconds - if seconds > 10.0 { 1.0 } else { 0.0 });
        }
    }

    #[test]
    fn julian_dates_are_the_published_ones() {
        // J2000.0 is 2000-01-01 12:00 TT, which was 11:58:55.816 UTC
        // (TAI - UTC was 32 s).
        let j2000 = utc(2000, 1, 1, 11, 58, 55.816);
        assert!((jd_tt(j2000) - J2000).abs() < 1e-9);
        // Meeus, Astronomical Algorithms, example 7.a: 1957-10-04.81 is
        // JD 2436116.31.
        assert!((jd_ut1(utc(1957, 10, 4, 0, 0, 0.0) + 0.81 * DAY) - 2_436_116.31).abs() < 1e-6);
    }

    #[test]
    fn dates_go_there_and_back() {
        for days in [-800_000, -1, 0, 1, 10_957, 20_000, 2_932_896] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
    }
}
