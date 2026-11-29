//! Fit ruled seating decks to the median cross-section of a structural side.
//! Each survey pick identifies one occupied metre on a deck, canopy or
//! concourse. Picks identify surfaces whose returns overlap in plan. No pick
//! supplies a rim, slope or elevation: those come from the laser trace.
use super::quantile;
use serde::Serialize;

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Finish {
    Seats,
    Roof,
    Concourse,
}

#[derive(Clone, Copy)]
pub struct Pick {
    pub kind: Finish,
    pub metre: usize,
}
impl Pick {
    pub fn parse(s: &str) -> Result<Self, String> {
        let metre = s
            .get(1..)
            .ok_or("empty tier pick")?
            .parse::<usize>()
            .map_err(|e| e.to_string())?;
        let kind = match s.as_bytes().first() {
            Some(b's') => Finish::Seats,
            Some(b'r') => Finish::Roof,
            Some(b'c') => Finish::Concourse,
            _ => return Err(format!("unknown tier surface {s}")),
        };
        Ok(Self { kind, metre })
    }
}

#[derive(Serialize)]
pub struct Band {
    pub kind: Finish,
    pub front: [f64; 2],
    pub back: [f64; 2],
}

// Theil–Sen tolerates a pole or an isolated return through the seating.
// Flat surfaces use a median elevation. Depth samples refer to bin centres.
fn line(z: &[f64], kind: Finish) -> (f64, f64) {
    let slope = if kind == Finish::Seats {
        let mut slopes = Vec::new();
        for (i, &a) in z.iter().enumerate() {
            for (j, &b) in z.iter().enumerate().skip(i + 1) {
                slopes.push((b - a) / (j - i) as f64);
            }
        }
        quantile(&mut slopes, 0.5).unwrap_or(0.).max(0.)
    } else {
        0.
    };
    let mut offsets = z
        .iter()
        .enumerate()
        .map(|(i, &h)| h - (i as f64 + 0.5) * slope)
        .collect::<Vec<_>>();
    (slope, quantile(&mut offsets, 0.5).unwrap())
}

pub fn fit(z: &[f64], picks: &[Pick]) -> Result<Vec<Band>, String> {
    if picks.is_empty()
        || picks.last().unwrap().metre >= z.len()
        || picks.windows(2).any(|p| p[0].metre >= p[1].metre)
    {
        return Err(format!(
            "tier picks outside a {} m profile or out of order",
            z.len()
        ));
    }
    // Partition the trace with minimum total absolute residual, requiring
    // each fitted band to contain its own pick. This snaps a join to a
    // measured step, also when a narrow club level occupies only a few bins.
    let mut paths = vec![(f64::INFINITY, Vec::new()); z.len() + 1];
    paths[0].0 = 0.;
    for (k, pick) in picks.iter().enumerate() {
        let mut next = vec![(f64::INFINITY, Vec::new()); z.len() + 1];
        let last = picks.get(k + 1).map_or(z.len(), |p| p.metre);
        for (a, (prior, ends)) in paths
            .iter()
            .enumerate()
            .take(pick.metre + 1)
            .filter(|(_, p)| p.0.is_finite())
        {
            for b in pick.metre + 1..=last {
                if (k + 1 == picks.len() && b != z.len()) || b - a < 2 {
                    continue;
                }
                let (s, h) = line(&z[a..b], pick.kind);
                let cost = prior
                    + z[a..b]
                        .iter()
                        .enumerate()
                        .map(|(j, &v)| (v - h - (j as f64 + 0.5) * s).abs())
                        .sum::<f64>();
                if cost < next[b].0 {
                    let mut path = ends.clone();
                    path.push(b);
                    next[b] = (cost, path);
                }
            }
        }
        paths = next;
    }
    let ends = &paths[z.len()].1;
    if ends.len() != picks.len() {
        return Err("insufficient returns to separate tier picks".into());
    }
    let mut a = 0;
    Ok(ends
        .iter()
        .zip(picks)
        .map(|(&b, p)| {
            let (s, h) = line(&z[a..b], p.kind);
            let band = Band {
                kind: p.kind,
                front: [a as f64, h],
                back: [b as f64, h + s * (b - a) as f64],
            };
            a = b;
            band
        })
        .collect())
}
