//! The weather at an airport at a past hour, from its reports (METAR):
//! what to ask the archive of the Iowa Environmental Mesonet for, and the
//! reader of what it answers.
//!
//! The archive: <https://mesonet.agron.iastate.edu/cgi-bin/request/asos.py?help>.
//! The groups: WMO-No. 306, Manual on Codes, volume I.1, FM 15 METAR, and
//! for statute miles and inches of mercury the U.S. Federal Meteorological
//! Handbook No. 1, chapter 12.

use crate::fetch::Get;
use crate::{FOOT, KNOT};

/// The most an answer takes, bytes: eight airports for four hours are
/// below 20 kB.
const MOST: u64 = 1 << 20;
/// The most airports asked about at once.
pub const STATIONS: usize = 8;
/// How old the report of an hour may be, seconds.
const NEAR: f64 = 5400.0;

const HOUR: f64 = 3600.0;
/// One statute mile, m, and one inch of mercury, Pa: NIST SP 811, B.8.
const MILE: f64 = 1609.344;
const INCH: f64 = 3386.389;

/// The amount of a layer of cloud and its base, m above the airport.
#[derive(Clone, Debug, PartialEq)]
pub struct Cloud {
    /// `FEW`, `SCT`, `BKN` or `OVC`.
    pub amount: &'static str,
    pub base: f64,
    /// Whether it towers: a `CB` or a `TCU`.
    pub towers: bool,
}

/// One report. What it does not say is None.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// The airport, by its ICAO code.
    pub station: String,
    /// UTC, POSIX seconds.
    pub utc: f64,
    /// The airport's height above mean sea level, m.
    pub elevation: f64,
    /// Where the wind is from, degrees true, None if it varies, and its
    /// speed, m/s.
    pub wind: Option<(Option<f64>, f64)>,
    /// °C, at the airport.
    pub temperature: Option<f64>,
    /// The altimeter setting, Pa.
    pub qnh: Option<f64>,
    /// m, and whether it is that or more.
    pub visibility: Option<(f64, bool)>,
    pub clouds: Vec<Cloud>,
}

/// An ICAO code: four letters or digits.
pub fn station(code: &str) -> Option<String> {
    (code.len() == 4 && code.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| code.to_ascii_uppercase())
}

/// The archive's name for an airport: without the K in the 48 states.
fn named(station: &str) -> &str {
    station.strip_prefix('K').unwrap_or(station)
}

/// `2024-07-04T07:00Z`.
fn text(utc: f64) -> String {
    let (year, month, day) = civil::civil_from_days((utc / crate::DAY).floor() as i64);
    let minutes = (utc.rem_euclid(crate::DAY) / 60.0) as u32;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}Z", minutes / 60, minutes % 60)
}

/// The start of the hour of a time.
pub fn hour(utc: f64) -> f64 {
    (utc / HOUR).floor() * HOUR
}

/// What to ask for the reports of `stations` about an hour.
pub fn request(host: &str, stations: &[String], hour: f64) -> Get {
    let stations: String = stations.iter().take(STATIONS).map(|s| format!("station={}&", named(s))).collect();
    let (from, to) = (text(hour - HOUR), text(hour + 2.0 * HOUR));
    Get {
        // Report types 3 and 4: the hour's own, and those between.
        url: format!("{host}/cgi-bin/request/asos.py?{stations}data=metar&sts={from}&ets={to}&tz=UTC&format=onlycomma&latlon=no&elev=yes&missing=empty&report_type=3&report_type=4"),
        range: None,
        most: MOST,
    }
}

/// `05`, `M05`: °C.
fn celsius(text: &str) -> Option<f64> {
    let (sign, digits) = text.strip_prefix('M').map_or((1.0, text), |d| (-1.0, d));
    (digits.len() == 2).then(|| digits.parse::<u32>().ok()).flatten().map(|t| sign * f64::from(t))
}

/// `27015G25KT`, `VRB03KT`, `09004MPS`.
fn wind(group: &str) -> Option<(Option<f64>, f64)> {
    let (rest, unit) = [("KT", KNOT), ("MPS", 1.0), ("KMH", 1.0 / 3.6)].into_iter().find_map(|(end, unit)| Some((group.strip_suffix(end)?, unit)))?;
    let mean = rest.split('G').next()?;
    let (from, speed) = (mean.get(..3)?, mean.get(3..).filter(|s| matches!(s.len(), 2 | 3))?);
    let from = if from == "VRB" { None } else { Some(from.parse::<u32>().ok().filter(|&d| d <= 360)?) };
    Some((from.map(f64::from), f64::from(speed.parse::<u32>().ok()?) * unit))
}

/// `10SM`, `1/4SM`, `M1/4SM`, `P6SM`, in miles, and whether it is more.
fn miles(group: &str) -> Option<(f64, bool)> {
    let text = group.strip_suffix("SM")?;
    let number = text.trim_start_matches(['M', 'P']);
    let value = match number.split_once('/') {
        Some((a, b)) => a.parse::<f64>().ok()? / b.parse::<f64>().ok().filter(|b| *b > 0.0)?,
        None => number.parse().ok()?,
    };
    // An automatic station says 10 for that and all above.
    Some((value, text.starts_with('P') || value >= 10.0))
}

fn cloud(group: &str) -> Option<Cloud> {
    let amount = ["FEW", "SCT", "BKN", "OVC"].into_iter().find(|a| group.starts_with(a));
    let (amount, rest) = match amount {
        Some(amount) => (amount, &group[3..]),
        // The sky cannot be seen: how far up one sees.
        None => ("OVC", group.strip_prefix("VV")?),
    };
    let hundreds: u32 = rest.get(..3)?.parse().ok()?;
    Some(Cloud { amount, base: f64::from(hundreds) * 100.0 * FOOT, towers: matches!(&rest[3..], "CB" | "TCU") })
}

/// Reads the body of a report, without the time that comes before.
fn report(station: &str, utc: f64, elevation: f64, metar: &str) -> Report {
    let mut report = Report { station: station.into(), utc, elevation, wind: None, temperature: None, qnh: None, visibility: None, clouds: vec![] };
    let mut whole = None;
    // After these come forecasts and remarks.
    for group in metar.split_whitespace().take_while(|g| !matches!(*g, "RMK" | "TEMPO" | "BECMG" | "NOSIG")) {
        if let Some(w) = wind(group) {
            report.wind = Some(w);
        } else if let Some((m, more)) = miles(group) {
            // `1 1/2SM` is two groups.
            report.visibility = Some(((m + whole.unwrap_or(0.0)) * MILE, more));
        } else if group == "CAVOK" {
            report.visibility = Some((10_000.0, true));
        } else if let Some(c) = cloud(group) {
            report.clouds.push(c);
        } else if let Some((t, _)) = group.split_once('/').filter(|(t, _)| celsius(t).is_some()) {
            report.temperature = celsius(t);
        } else if let Some(inches) = group.strip_prefix('A').filter(|d| d.len() == 4).and_then(|d| d.parse::<f64>().ok()) {
            report.qnh = Some(inches / 100.0 * INCH);
        } else if let Some(hpa) = group.strip_prefix('Q').filter(|d| d.len() == 4).and_then(|d| d.parse::<f64>().ok()) {
            report.qnh = Some(hpa * 100.0);
        } else if let Some(metres) = group.parse::<f64>().ok().filter(|_| group.len() == 4) {
            report.visibility.get_or_insert((metres, metres >= 9999.0));
        }
        whole = group.parse::<f64>().ok().filter(|_| group.len() == 1);
    }
    report
}

/// Reads the archive's answer: a line of names, and a line for each report,
/// `SFO,2024-07-04 08:56,2.4,KSFO 040856Z ...`.
pub fn read(csv: &str) -> Result<Vec<Report>, String> {
    let mut lines = csv.lines();
    let names: Vec<&str> = lines.next().unwrap_or("").split(',').collect();
    let column = |name: &str| names.iter().position(|n| *n == name).ok_or_else(|| format!("the reports have no {name}"));
    let (at, height, metar) = (column("valid")?, column("elevation")?, column("metar")?);
    let line = |line: &str| {
        let fields: Vec<&str> = line.splitn(names.len(), ',').collect();
        let (day, time) = fields.get(at)?.split_once(' ')?;
        let (h, m) = time.split_once(':')?;
        let utc = crate::link::day(day)? + h.parse::<f64>().ok()? * HOUR + m.parse::<f64>().ok()? * 60.0;
        let body = fields.get(metar)?.trim_start_matches("METAR ").trim_start_matches("SPECI ");
        let (code, body) = body.split_once(' ')?;
        Some(report(&station(code)?, utc, fields.get(height)?.parse().ok()?, body))
    };
    Ok(lines.filter_map(line).collect())
}

/// The report to fly in: of the first of `stations` that has one with a
/// wind, a temperature and a pressure, the one closest in time.
pub fn at<'a>(reports: &'a [Report], stations: &[String], utc: f64) -> Option<&'a Report> {
    let whole = |r: &&Report| r.wind.is_some() && r.temperature.is_some() && r.qnh.is_some() && (r.utc - utc).abs() <= NEAR;
    stations.iter().find_map(|s| reports.iter().filter(whole).filter(|r| r.station == *s).min_by(|a, b| (a.utc - utc).abs().total_cmp(&(b.utc - utc).abs())))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "station,valid,elevation,metar\n\
        SFO,2024-07-04 07:56,2.0,KSFO 040756Z 28015G22KT 10SM FEW008 SCT200 17/11 A2992 RMK AO2 SLP131 T01720111\n\
        SFO,2024-07-04 08:56,2.0,KSFO 040856Z 29012KT 1 1/2SM BR OVC006 14/12 A2995\n\
        SFO,2024-07-04 09:20,2.0,KSFO 040920Z AUTO 10SM\n\
        LFPG,2024-07-04 08:30,119.0,LFPG 040830Z VRB02KT 200V260 0800 R27/1000 FG VV002 M03/M04 Q1021 TEMPO 27030KT 9999\n\
        PHNL,2024-07-04 08:53,2.0,PHNL 040853Z 07004MPS CAVOK BKN030CB 27/ Q0998\n";

    #[test]
    fn reports_are_read() {
        let day = crate::link::day("2024-07-04").unwrap();
        let reports = read(CSV).unwrap();
        assert_eq!(reports.len(), 5);
        let [first, low, _, fog, sea] = reports.as_slice() else { panic!() };
        assert_eq!((first.utc, first.wind), (day + 28_560.0, Some((Some(280.0), 15.0 * KNOT))));
        assert_eq!((first.temperature, first.visibility), (Some(17.0), Some((10.0 * MILE, true))));
        assert!((first.qnh.unwrap() - 101_320.8).abs() < 0.1, "{first:?}");
        assert_eq!(first.clouds, [Cloud { amount: "FEW", base: 800.0 * FOOT, towers: false }, Cloud { amount: "SCT", base: 20_000.0 * FOOT, towers: false }]);
        assert_eq!(low.visibility, Some((1.5 * MILE, false)));
        assert_eq!((fog.wind, fog.temperature, fog.visibility, fog.qnh), (Some((None, 2.0 * KNOT)), Some(-3.0), Some((800.0, false)), Some(102_100.0)));
        assert_eq!(fog.clouds, [Cloud { amount: "OVC", base: 200.0 * FOOT, towers: false }]);
        assert_eq!((sea.wind, sea.temperature, sea.visibility), (Some((Some(70.0), 4.0)), Some(27.0), Some((10_000.0, true))));
        assert!(sea.clouds[0].towers);
        assert!(read("ERROR: something").is_err());
    }

    #[test]
    fn the_nearest_whole_report_is_flown() {
        let reports = read(CSV).unwrap();
        let utc = crate::link::day("2024-07-04").unwrap() + 9.3 * HOUR;
        let at = |codes: &[&str], utc| at(&reports, &codes.iter().map(|c| c.to_string()).collect::<Vec<_>>(), utc).map(|r| (r.station.clone(), r.utc));
        assert_eq!(at(&["KOAK", "KSFO", "PHNL"], utc), Some(("KSFO".into(), reports[1].utc)));
        assert_eq!(at(&["KSFO"], utc + 7200.0), None, "too old");
    }

    #[test]
    fn the_archive_is_asked_for_some_hours() {
        let utc = crate::link::day("2024-07-04").unwrap() + 100.0;
        let get = request("https://example.org", &["KSFO".into(), "PHNL".into()], hour(utc));
        assert!(get.url.contains("?station=SFO&station=PHNL&data=metar&sts=2024-07-03T23:00Z&ets=2024-07-04T02:00Z&"), "{}", get.url);
        assert_eq!((station("ksfo").as_deref(), station("K&FO"), station("SFO")), (Some("KSFO"), None, None));
    }
}
