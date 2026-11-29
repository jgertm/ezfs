//! Join the member ways of a multipolygon at shared end nodes.
pub fn rings_of(ways: Vec<Vec<i64>>) -> Vec<Vec<i64>> {
    let mut open: Vec<Vec<i64>> = Vec::new();
    let mut rings = Vec::new();
    for way in ways {
        if way.len() >= 4 && way.first() == way.last() {
            rings.push(way);
        } else if way.len() >= 2 {
            open.push(way);
        }
    }
    while let Some(mut ring) = open.pop() {
        loop {
            if ring.len() >= 4 && ring.first() == ring.last() {
                rings.push(ring);
                break;
            }
            let end = *ring.last().unwrap();
            let Some(i) = open
                .iter()
                .position(|w| w[0] == end || *w.last().unwrap() == end)
            else {
                break;
            };
            let mut next = open.swap_remove(i);
            if next[0] != end {
                next.reverse();
            }
            ring.extend_from_slice(&next[1..]);
        }
    }
    rings
}
