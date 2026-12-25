//! The reports that can be true together. A receiver decodes a wrong
//! position or altitude now and then, and one wrong value must not make
//! the right ones that follow it look wrong. So the longest run of values
//! that agree with each other is kept, not the values that agree with the
//! one before.

/// How many values back one is compared with: a burst of wrong values
/// may be this long.
const BACK: usize = 24;
/// What a run pays to go on after a value it does not agree with: a jump
/// that this many later values confirm is a new run, not an error.
const BREAK: i64 = 24;

/// The places in `0..n` of the values to keep, and whether each begins a
/// new run: those of the best chain in which `agree(earlier, later)`
/// holds from each to the next, but at its breaks.
pub fn longest(n: usize, agree: impl Fn(usize, usize) -> bool) -> Vec<(usize, bool)> {
    // The score of the best chain that ends at each value, the value
    // before it there, and whether the chain breaks between them.
    let mut best: Vec<(i64, Option<(usize, bool)>)> = Vec::with_capacity(n);
    for i in 0..n {
        let from = (i.saturating_sub(BACK)..i).rev().map(|j| {
            let agrees = agree(j, i);
            (best[j].0 - if agrees { 0 } else { BREAK }, Some((j, !agrees)))
        });
        // Of equal ones the nearest: `rev`, and only a better one wins.
        let (score, before) = from.fold((0, None), |a, b| if b.0 > a.0 { b } else { a });
        best.push((score + 1, before));
    }
    let end = (0..n).fold(None, |a: Option<usize>, i| match a {
        Some(j) if best[j].0 >= best[i].0 => a,
        _ => Some(i),
    });
    let mut kept: Vec<(usize, bool)> = std::iter::successors(end.map(|e| (e, best[e].1)), |&(_, before)| before.map(|(j, _)| (j, best[j].1)))
        .map(|(i, before)| (i, before.is_none_or(|(_, breaks)| breaks)))
        .collect();
    kept.reverse();
    kept
}

#[cfg(test)]
mod tests {
    use super::longest;

    fn kept(values: &[f64]) -> Vec<f64> {
        longest(values.len(), |a, b| (values[a] - values[b]).abs() <= (b - a) as f64).iter().map(|&(i, _)| values[i]).collect()
    }

    #[test]
    fn a_wrong_value_goes_and_the_right_ones_stay() {
        assert_eq!(kept(&[1.0, 2.0, 90.0, 3.0, 4.0]), [1.0, 2.0, 3.0, 4.0]);
        // Also where it comes first, or several of them agree.
        assert_eq!(kept(&[90.0, 1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]);
        assert_eq!(kept(&[1.0, 2.0, 90.0, 90.0, 90.0, 3.0, 4.0, 5.0]), [1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(kept(&[]), [0.0; 0]);
    }

    #[test]
    fn a_jump_that_lasts_begins_a_new_run() {
        let values: Vec<f64> = (0..200).map(|i| if i < 100 { 0.0 } else { 1000.0 }).collect();
        let runs = longest(200, |a, b| values[a] == values[b]);
        assert_eq!(runs.len(), 200);
        assert_eq!(runs.iter().filter(|r| r.1).map(|r| r.0).collect::<Vec<_>>(), [0, 100]);
    }
}
