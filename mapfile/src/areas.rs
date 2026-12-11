//! Polygon outlines assembled from tagged ways and multipolygons.
use osmpbf::{Element, RelMemberType};
use std::collections::{HashMap, HashSet};
use std::path::Path;
type Point = (f64, f64);
pub struct Area {
    pub class: u8,
    pub lines: Vec<Vec<Point>>,
    pub bounds: [f64; 4], // south, west, north, east
}

fn closed(lines: &[Vec<i64>]) -> bool {
    let mut ends = HashMap::<i64, usize>::new();
    for line in lines {
        if line.len() < 2 {
            return false;
        }
        *ends.entry(line[0]).or_default() += 1;
        *ends.entry(*line.last().unwrap()).or_default() += 1;
    }
    !lines.is_empty() && ends.values().all(|n| n % 2 == 0)
}

pub fn read(
    path: &Path,
    classify: impl Fn(osmpbf::TagIter) -> Option<u8> + Sync,
) -> Result<Vec<Area>, String> {
    let [areas] = read_groups(path, |tags| [classify(tags)])?;
    Ok(areas)
}

/// Read independent classifications in the same passes over the PBF. An
/// outline claimed by a relation in one group remains available to the others.
pub fn read_groups<const N: usize>(
    path: &Path,
    classify: impl Fn(osmpbf::TagIter) -> [Option<u8>; N] + Sync,
) -> Result<[Vec<Area>; N], String> {
    Ok(
        read_areas(path, classify, |_| ())?
            .map(|group| group.into_iter().map(|(_, a)| a).collect()),
    )
}

/// Retain each polygon's OSM name, if present, for the landmark index.
pub fn read_named(
    path: &Path,
    classify: impl Fn(osmpbf::TagIter) -> Option<u8> + Sync,
) -> Result<Vec<(String, Area)>, String> {
    let [areas] = read_areas(
        path,
        |tags| [classify(tags)],
        |mut tags| {
            tags.find(|(k, _)| *k == "name")
                .map(|(_, v)| v.to_owned())
                .unwrap_or_default()
        },
    )?;
    Ok(areas)
}

fn read_areas<const N: usize, T: Clone + Send + Sync>(
    path: &Path,
    classify: impl Fn(osmpbf::TagIter) -> [Option<u8>; N] + Sync,
    metadata: impl Fn(osmpbf::TagIter) -> T + Sync,
) -> Result<[Vec<(T, Area)>; N], String> {
    let relations: Vec<(Vec<i64>, [Option<u8>; N], T)> = mapfile::gather(path, |e, out| {
        if let Element::Relation(r) = e
            && r.tags().any(|(k, v)| k == "type" && v == "multipolygon")
        {
            let classes = classify(r.tags());
            if classes.iter().any(Option::is_some) {
                out.push((
                    r.members()
                        .filter(|m| m.member_type == RelMemberType::Way)
                        .map(|m| m.member_id)
                        .collect(),
                    classes,
                    metadata(r.tags()),
                ));
            }
        }
    })?;
    let members: [HashSet<i64>; N] = std::array::from_fn(|group| {
        relations
            .iter()
            .filter(|(_, classes, _)| classes[group].is_some())
            .flat_map(|(ids, _, _)| ids.iter().copied())
            .collect()
    });
    let ways: Vec<(i64, Vec<i64>, [Option<u8>; N], T)> = mapfile::gather(path, |e, out| {
        if let Element::Way(w) = e {
            let selected = classify(w.tags());
            if selected.iter().any(Option::is_some)
                || members.iter().any(|group| group.contains(&w.id()))
            {
                out.push((w.id(), w.refs().collect(), selected, metadata(w.tags())));
            }
        }
    })?;
    let wanted: HashSet<_> = ways
        .iter()
        .flat_map(|(_, ns, _, _)| ns.iter().copied())
        .collect();
    let nodes: HashMap<i64, Point> = mapfile::gather(path, |e, out| {
        let mut node = |id, lat, lon| {
            if wanted.contains(&id) {
                out.push((id, (lat, lon)));
            }
        };
        match e {
            Element::Node(n) => node(n.id(), n.lat(), n.lon()),
            Element::DenseNode(n) => node(n.id(), n.lat(), n.lon()),
            _ => (),
        }
    })?
    .into_iter()
    .collect();
    let by_id: HashMap<_, _> = ways.iter().map(|(id, ns, _, _)| (*id, ns)).collect();
    Ok(std::array::from_fn(|group| {
        let mut outlines: Vec<(Vec<Vec<i64>>, u8, T)> = ways
            .iter()
            .filter(|(id, _, _, _)| !members[group].contains(id))
            .filter_map(|(_, ns, classes, name)| {
                Some((vec![ns.clone()], classes[group]?, name.clone()))
            })
            .collect();
        let mut broken = 0;
        for (ids, classes, name) in &relations {
            let Some(class) = classes[group] else {
                continue;
            };
            match ids
                .iter()
                .map(|id| by_id.get(id).map(|ns| (*ns).clone()))
                .collect::<Option<Vec<_>>>()
            {
                Some(outline) => outlines.push((outline, class, name.clone())),
                None => broken += 1,
            }
        }
        assemble(outlines, &nodes, broken)
    }))
}

fn assemble<T>(
    outlines: Vec<(Vec<Vec<i64>>, u8, T)>,
    nodes: &HashMap<i64, Point>,
    mut broken: usize,
) -> Vec<(T, Area)> {
    let mut areas = Vec::new();
    for (outline, class, name) in outlines {
        if !closed(&outline) {
            broken += 1;
            continue;
        }
        let Some(lines) = outline
            .iter()
            .map(|ns| {
                ns.iter()
                    .map(|id| nodes.get(id).copied())
                    .collect::<Option<Vec<_>>>()
            })
            .collect::<Option<Vec<_>>>()
        else {
            broken += 1;
            continue;
        };
        let bounds = lines
            .iter()
            .flatten()
            .fold([90f64, 180f64, -90f64, -180f64], |b, &(y, x)| {
                [b[0].min(y), b[1].min(x), b[2].max(y), b[3].max(x)]
            });
        areas.push((
            name,
            Area {
                lines,
                bounds,
                class,
            },
        ));
    }
    eprintln!(
        "OSM: {} areas, {broken} incomplete outlines omitted",
        areas.len()
    );
    areas
}

impl Area {
    pub fn reaches(&self, south: f64, west: f64, north: f64, east: f64) -> bool {
        let b = self.bounds;
        b[0] <= north && b[1] <= east && b[2] >= south && b[3] >= west
    }
    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        if !self.reaches(lat, lon, lat, lon) {
            return false;
        }
        // Even/odd across all edges handles disjoint outer rings and holes,
        // independent of winding or how the relation split its ways.
        self.lines
            .iter()
            .flat_map(|line| line.windows(2))
            .fold(false, |inside, pair| {
                let ((y0, x0), (y1, x1)) = (pair[0], pair[1]);
                inside ^ ((y0 > lat) != (y1 > lat) && lon < x0 + (lat - y0) / (y1 - y0) * (x1 - x0))
            })
    }
}
