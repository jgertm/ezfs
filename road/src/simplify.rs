//! Leaving out the points of a line that a level of detail cannot show.

/// The points of `line` to keep so that no point left out is more than
/// `tolerance` from the line through those kept: Douglas and Peucker,
/// "Algorithms for the reduction of the number of points required to
/// represent a digitized line or its caricature", The Canadian
/// Cartographer 10(2), 1973. The first and the last are always kept, so
/// lines that met at their ends still do. `line` is in any plane units,
/// `tolerance` in the same. Returns indices into `line`, ascending.
pub fn keep(line: &[[f64; 2]], tolerance: f64) -> Vec<usize> {
    if line.len() < 3 {
        return (0..line.len()).collect();
    }
    let mut kept = vec![false; line.len()];
    kept[0] = true;
    kept[line.len() - 1] = true;
    let mut spans = vec![(0, line.len() - 1)];
    while let Some((from, to)) = spans.pop() {
        let (a, b) = (line[from], line[to]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let length_squared = e[0] * e[0] + e[1] * e[1];
        let distance_squared = |p: [f64; 2]| {
            let d = [p[0] - a[0], p[1] - a[1]];
            let along = if length_squared > 0.0 { ((d[0] * e[0] + d[1] * e[1]) / length_squared).clamp(0.0, 1.0) } else { 0.0 };
            let off = [d[0] - e[0] * along, d[1] - e[1] * along];
            off[0] * off[0] + off[1] * off[1]
        };
        let worst = (from + 1..to).map(|n| (n, distance_squared(line[n]))).max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((n, far)) = worst.filter(|(_, far)| *far > tolerance * tolerance) {
            let _ = far;
            kept[n] = true;
            spans.push((from, n));
            spans.push((n, to));
        }
    }
    (0..line.len()).filter(|&n| kept[n]).collect()
}

#[cfg(test)]
mod tests {
    use super::keep;

    #[test]
    fn straight_runs_lose_their_middles_and_corners_stay() {
        let line = [[0.0, 0.0], [5.0, 0.1], [10.0, 0.0], [10.0, 10.0], [10.2, 20.0]];
        assert_eq!(keep(&line, 0.5), vec![0, 2, 4]);
        assert_eq!(keep(&line, 0.05), vec![0, 1, 2, 3, 4]);
        assert_eq!(keep(&line[..2], 100.0), vec![0, 1]);
        // A loop keeps its far side.
        let ring = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0]];
        assert!(keep(&ring, 1.0).len() >= 3);
    }

    #[test]
    fn nothing_left_out_is_farther_than_the_tolerance() {
        // A sine of amplitude 3 sampled finely.
        let line: Vec<[f64; 2]> = (0..400).map(|n| [n as f64, 3.0 * (n as f64 / 20.0).sin()]).collect();
        let kept = keep(&line, 0.4);
        assert!(kept.len() < 80, "{}", kept.len());
        for pair in kept.windows(2) {
            let (a, b) = (line[pair[0]], line[pair[1]]);
            for p in &line[pair[0]..pair[1]] {
                let t = (p[0] - a[0]) / (b[0] - a[0]);
                assert!((p[1] - (a[1] + (b[1] - a[1]) * t)).abs() <= 0.41);
            }
        }
    }
}
