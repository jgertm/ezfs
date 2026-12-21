//! Polygon outlines assembled from tagged ways and multipolygons.
use osmpbf::{Element, RelMemberType};
use std::collections::{HashMap, HashSet};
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
    map: &mapfile::Map,
    classify: impl Fn(osmpbf::TagIter) -> Option<u8> + Sync,
) -> Result<Vec<Area>, String> {
    let [areas] = read_groups(map, |tags| [classify(tags)])?;
    Ok(areas)
}

/// Read independent classifications in the same passes over the map. An
/// outline claimed by a relation in one group remains available to the others.
pub fn read_groups<const N: usize>(
    map: &mapfile::Map,
    classify: impl Fn(osmpbf::TagIter) -> [Option<u8>; N] + Sync,
) -> Result<[Vec<Area>; N], String> {
    let outlines = outlines(map, classify)?;
    let nodes = outlines.nodes(map)?;
    Ok(outlines.areas(nodes))
}

/// Retain each polygon's OSM name, if present, for the landmark index.
pub fn read_named(
    map: &mapfile::Map,
    classify: impl Fn(osmpbf::TagIter) -> Option<u8> + Sync,
) -> Result<Vec<(String, Area)>, String> {
    let outlines = outlines_with(
        map,
        |tags| [classify(tags)],
        |mut tags| {
            tags.find(|(k, _)| *k == "name")
                .map(|(_, v)| v.to_owned())
                .unwrap_or_default()
        },
    )?;
    let nodes = outlines.nodes(map)?;
    let [areas] = outlines.areas_with(nodes);
    Ok(areas)
}

/// The outlines of areas by their nodes' numbers: what the map's
/// relations and ways give, before a pass over its nodes. A tool with
/// its own pass over the nodes gathers what `node` gives in it and
/// hands that to `areas`; `read_groups` makes the pass itself.
pub struct Outlines<const N: usize, T = ()> {
    relations: Vec<(Vec<i64>, [Option<u8>; N], T)>,
    members: [HashSet<i64>; N],
    ways: Vec<(i64, Vec<i64>, [Option<u8>; N], T)>,
    /// The numbers of the nodes of `ways`, sorted.
    wanted: Vec<i64>,
}

pub fn outlines<const N: usize>(
    map: &mapfile::Map,
    classify: impl Fn(osmpbf::TagIter) -> [Option<u8>; N] + Sync,
) -> Result<Outlines<N>, String> {
    outlines_with(map, classify, |_| ())
}

fn outlines_with<const N: usize, T: Clone + Send + Sync>(
    map: &mapfile::Map,
    classify: impl Fn(osmpbf::TagIter) -> [Option<u8>; N] + Sync,
    metadata: impl Fn(osmpbf::TagIter) -> T + Sync,
) -> Result<Outlines<N, T>, String> {
    let relations: Vec<(Vec<i64>, [Option<u8>; N], T)> = map.gather(mapfile::RELATIONS, |e, out| {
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
    let ways: Vec<(i64, Vec<i64>, [Option<u8>; N], T)> = map.gather(mapfile::WAYS, |e, out| {
        if let Element::Way(w) = e {
            let selected = classify(w.tags());
            if selected.iter().any(Option::is_some)
                || members.iter().any(|group| group.contains(&w.id()))
            {
                out.push((w.id(), w.refs().collect(), selected, metadata(w.tags())));
            }
        }
    })?;
    // A sorted list, searched: a hash map of some millions of nodes is
    // filled on one core.
    let mut wanted: Vec<i64> = ways
        .iter()
        .flat_map(|(_, ns, _, _)| ns.iter().copied())
        .collect();
    laps::parallel::sort_by(&mut wanted, i64::cmp);
    wanted.dedup();
    laps::lap("areas: relations and ways");
    Ok(Outlines { relations, members, ways, wanted })
}

impl<const N: usize> Outlines<N> {
    /// The areas, from what `node` gave for every node of the map.
    pub fn areas(self, nodes: Vec<(i64, Point)>) -> [Vec<Area>; N] {
        self.areas_with(nodes).map(|group| group.into_iter().map(|(_, area)| area).collect())
    }
}

impl<const N: usize, T: Clone + Send + Sync> Outlines<N, T> {
    /// A node of the map with where it is, if an outline has it.
    pub fn node(&self, id: i64, lat: f64, lon: f64) -> Option<(i64, Point)> {
        self.wanted.binary_search(&id).is_ok().then_some((id, (lat, lon)))
    }

    /// What `node` gives for every node of the map: a pass over them.
    fn nodes(&self, map: &mapfile::Map) -> Result<Vec<(i64, Point)>, String> {
        map.gather(mapfile::NODES, |e, out| match e {
            Element::Node(n) => out.extend(self.node(n.id(), n.lat(), n.lon())),
            Element::DenseNode(n) => out.extend(self.node(n.id(), n.lat(), n.lon())),
            _ => (),
        })
    }

    fn areas_with(self, mut nodes: Vec<(i64, Point)>) -> [Vec<(T, Area)>; N] {
        let Outlines { relations, members, ways, .. } = self;
        if !nodes.is_sorted_by_key(|node| node.0) {
            laps::parallel::sort_by(&mut nodes, |a, b| a.0.cmp(&b.0));
        }
        let by_id: HashMap<_, _> = ways.iter().map(|(id, ns, _, _)| (*id, ns)).collect();
        let areas = std::array::from_fn(|group| {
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
        });
        laps::lap("areas: outlines");
        areas
    }
}

fn assemble<T: Clone + Send + Sync>(
    outlines: Vec<(Vec<Vec<i64>>, u8, T)>,
    nodes: &[(i64, Point)],
    mut broken: usize,
) -> Vec<(T, Area)> {
    // Each outline's nodes are looked up among millions: on every core.
    let made = laps::parallel::map(&outlines, |_, (outline, class, name)| {
        if !closed(outline) {
            return None;
        }
        let lines = outline
            .iter()
            .map(|ns| {
                ns.iter()
                    .map(|id| nodes.binary_search_by_key(id, |node| node.0).ok().map(|n| nodes[n].1))
                    .collect::<Option<Vec<_>>>()
            })
            .collect::<Option<Vec<_>>>()?;
        let bounds = lines
            .iter()
            .flatten()
            .fold([90f64, 180f64, -90f64, -180f64], |b, &(y, x)| {
                [b[0].min(y), b[1].min(x), b[2].max(y), b[3].max(x)]
            });
        Some((
            name.clone(),
            Area {
                lines,
                bounds,
                class: *class,
            },
        ))
    });
    broken += made.iter().filter(|area| area.is_none()).count();
    let areas: Vec<(T, Area)> = made.into_iter().flatten().collect();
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
