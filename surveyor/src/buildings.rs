//! Ordinary buildings: their footprints from OpenStreetMap and from
//! Microsoft's, and their heights, in the order README, "Buildings",
//! gives and `building::Basis` names.
//!
//! Three commands, each a build action:
//!
//! - `building-footprints`: one read of the map for every block, each
//!   block's footprints (`building::record`) and the runways near them.
//! - `microsoft-buildings`: one of Microsoft's files, gzipped lines of
//!   GeoJSON, as footprints.
//! - `building-heights`: a block's footprints with their heights and
//!   feet settled, those of Microsoft that the map has already taken
//!   out, landmarks' out, nothing on water or on a runway.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use building::record::Footprint;
use building::rules;
use building::shape::{self, Plane};
use building::{Basis, Building, Kind, Roof, Source};
use osmpbf::{Element, RelMemberType};
use serde::{Deserialize, Serialize};
use terrain::TileId;

use crate::{lidar, remainder};

/// A block's tile from `level,x,y`.
pub fn block(text: &str) -> Result<TileId, String> {
    let n: Vec<u32> = text.split(',').map(|p| p.trim().parse::<u32>().map_err(|_| format!("{text}: not level,x,y"))).collect::<Result<_, _>>()?;
    let &[level, x, y] = n.as_slice() else { return Err(format!("{text}: not level,x,y")) };
    Ok(TileId { level: level as u8, x, y })
}

/// South, west, north and east of a tile, degrees.
fn edges(t: TileId) -> [f64; 4] {
    [t.south(), t.west(), t.south() + t.size(), t.west() + t.size()]
}

/// A city as the map bounds it (`boundary=administrative`,
/// `admin_level=8`): its outlines, `[lat, lon]`. For the tests, which
/// count the buildings in it against the census.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub outlines: Vec<Vec<[f64; 2]>>,
}

/// A runway as the map has it: its centreline, `[lat, lon]`, and width, m.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Runway {
    pub id: i64,
    pub line: Vec<[f64; 2]>,
    pub width: f64,
}

/// A runway's width where the map gives none, m: a choice, the widest
/// of FAA AC 150/5300-13B's table for the largest aircraft (200 ft),
/// so that nothing is left standing on a runway for want of a tag.
const RUNWAY_WIDTH: f64 = 61.0;

/// What the map says of a building, from its tags.
#[derive(Clone, Copy, Debug)]
struct Said {
    structure: bool,
    part: bool,
    kind: Kind,
    roof: Roof,
    roof_known: bool,
    height: Option<f32>,
    levels: Option<f32>,
    roof_height: Option<f32>,
    roof_levels: Option<f32>,
    style: building::look::Style,
}

fn said(tag: &dyn Fn(&str) -> Option<String>) -> Option<Said> {
    // A building, or a part of one.
    let (value, part) = match (tag("building"), tag("building:part")) {
        (Some(v), _) => (v, false),
        (None, Some(p)) if p != "no" => (p, true),
        _ => return None,
    };
    if !rules::is_building(&value) {
        return None;
    }
    // Towers and masts of lattice or a shaft are structures, not
    // buildings: a solid prism of their outline, or of their parts,
    // would stand where there is mostly air. A landmark of their own may
    // draw them.
    let structure = matches!(tag("man_made").as_deref(), Some("tower") | Some("communications_tower") | Some("mast"));
    let number = |k: &str| tag(k).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite() && *v >= 0.0);
    Some(Said {
        structure,
        part,
        kind: rules::kind(&value),
        roof: rules::roof(tag("roof:shape").as_deref()),
        roof_known: tag("roof:shape").is_some(),
        // A height of nothing, or less than a shed's, says nothing.
        height: tag("height").and_then(|v| rules::length(&v)).filter(|h| *h >= 2.0).map(|v| v as f32),
        levels: number("building:levels").filter(|l| *l >= 1.0),
        roof_height: tag("roof:height").and_then(|v| rules::length(&v)).map(|v| v as f32),
        roof_levels: number("roof:levels"),
        style: building::look::Style {
            wall: tag("building:material").and_then(|v| building::look::Family::of_tag(v.trim())).map(building::look::WallTag),
            roof: tag("roof:material").and_then(|v| building::look::RoofFamily::of_tag(v.trim())).map(building::look::RoofTag),
            wall_colour: tag("building:colour").and_then(|v| building::look::colour_of_tag(&v)),
            roof_colour: tag("roof:colour").and_then(|v| building::look::colour_of_tag(&v)),
        },
    })
}

enum Taken {
    Place { name: String, members: Vec<i64> },
    Way { id: i64, nodes: Vec<i64>, said: Said },
    Relation { id: i64, members: Vec<(i64, bool)>, said: Said },
    Runway { id: i64, nodes: Vec<i64>, width: f64 },
}

/// The ids of lists of them, sorted and each once.
fn sorted(lists: impl Iterator<Item = i64>) -> Vec<i64> {
    let mut ids: Vec<i64> = lists.collect();
    laps::parallel::sort_by(&mut ids, i64::cmp);
    ids.dedup();
    ids
}

/// Closed rings of node ids from the ways of a relation's role, joined
/// where their ends meet. What does not close is left out.
use crate::rings::rings_of;

/// Rings anticlockwise seen from above for the outline, clockwise for
/// courtyards, unclosed.
fn oriented(outer: Vec<[f64; 2]>, inner: Vec<Vec<[f64; 2]>>) -> Vec<Vec<[f64; 2]>> {
    let plane = Plane::new(outer[0]);
    let area = |r: &[[f64; 2]]| shape::signed_area2(&r.iter().map(|&p| plane.to_plane(p)).collect::<Vec<_>>());
    let mut out = Vec::new();
    for (n, mut ring) in std::iter::once(outer).chain(inner).enumerate() {
        if ring.first() == ring.last() {
            ring.pop();
        }
        if ring.len() < 3 {
            continue;
        }
        if (area(&ring) > 0.0) != (n == 0) {
            ring.reverse();
        }
        out.push(ring);
    }
    out
}

/// The middle of an outline, `[lat, lon]`.
/// Footprints shared out among blocks by the middle of their outline;
/// those of no block are dropped.
pub fn by_block(list: Vec<Footprint>, blocks: &[TileId]) -> Vec<Vec<Footprint>> {
    let mut out = vec![Vec::new(); blocks.len()];
    let level = blocks.first().map_or(0, |b| b.level);
    let index: HashMap<TileId, usize> = blocks.iter().enumerate().map(|(n, b)| (*b, n)).collect();
    for f in list {
        let [lat, lon] = middle(&f.rings);
        if let Some(&n) = index.get(&TileId::containing(level, lat, lon)) {
            out[n].push(f);
        }
    }
    out
}

fn middle(rings: &[Vec<[f64; 2]>]) -> [f64; 2] {
    let plane = Plane::new(rings[0][0]);
    let flat: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect();
    plane.from_plane(shape::centroid(&flat))
}

/// Every block's footprints from the map, and the runways within a
/// kilometre of the blocks. Reads the file three times: the ways and
/// relations, the ways relations are made of, then the nodes.
pub fn footprints(path: &Path, blocks: &[TileId], places: &[String]) -> Result<(Vec<Vec<Footprint>>, Vec<Runway>, Vec<Place>), String> {
    let map = mapfile::Map::open(path)?;
    let taken: Vec<Taken> = map.gather(mapfile::WAYS | mapfile::RELATIONS, |element, out| match element {
        Element::Way(way) => {
            let tags: Vec<(&str, &str)> = way.tags().collect();
            let tag = |k: &str| tags.iter().find(|(key, _)| *key == k).map(|(_, v)| v.to_string());
            if tag("aeroway").as_deref() == Some("runway") {
                let width = tag("width").and_then(|w| rules::length(&w)).filter(|w| *w > 5.0).unwrap_or(RUNWAY_WIDTH);
                out.push(Taken::Runway { id: way.id(), nodes: way.refs().collect(), width });
            }
            if let Some(said) = said(&tag) {
                let nodes: Vec<i64> = way.refs().collect();
                if nodes.len() >= 4 && nodes.first() == nodes.last() {
                    out.push(Taken::Way { id: way.id(), nodes, said });
                }
            }
        }
        Element::Relation(r) => {
            let tags: Vec<(&str, &str)> = r.tags().collect();
            let tag = |k: &str| tags.iter().find(|(key, _)| *key == k).map(|(_, v)| v.to_string());
            if tag("boundary").as_deref() == Some("administrative")
                && tag("admin_level").as_deref() == Some("8")
                && let Some(name) = tag("name").filter(|n| places.contains(n))
            {
                let members = r.members().filter(|m| m.member_type == RelMemberType::Way && matches!(m.role().unwrap_or_default(), "outer" | "")).map(|m| m.member_id).collect();
                out.push(Taken::Place { name, members });
            }
            if !matches!(tag("type").as_deref(), Some("multipolygon") | Some("building")) {
                return;
            }
            if let Some(said) = said(&tag) {
                let members: Vec<(i64, bool)> = r
                    .members()
                    .filter(|m| m.member_type == RelMemberType::Way)
                    .filter_map(|m| match m.role().unwrap_or_default() {
                        "outer" | "" => Some((m.member_id, true)),
                        "inner" => Some((m.member_id, false)),
                        _ => None,
                    })
                    .collect();
                if !members.is_empty() {
                    out.push(Taken::Relation { id: r.id(), members, said });
                }
            }
        }
        _ => {}
    })?;
    laps::lap("buildings: the map's ways and relations");
    let wanted_ways: HashSet<i64> = taken.iter().flat_map(|t| match t {
        Taken::Relation { members, .. } => members.iter().map(|m| m.0).collect(),
        Taken::Place { members, .. } => members.clone(),
        _ => Vec::new(),
    }).collect();
    let member_ways: HashMap<i64, Vec<i64>> = map.gather(mapfile::WAYS, |element, out| {
        if let Element::Way(way) = element
            && wanted_ways.contains(&way.id())
        {
            out.push((way.id(), way.refs().collect::<Vec<i64>>()));
        }
    })?
    .into_iter()
    .collect();
    laps::lap("buildings: the relations' ways");
    let wanted = sorted(taken.iter().flat_map(|t| match t {
        Taken::Way { nodes, .. } | Taken::Runway { nodes, .. } => nodes.clone(),
        Taken::Relation { .. } | Taken::Place { .. } => Vec::new(),
    }).chain(member_ways.values().flatten().copied()));
    let mut places: Vec<(i64, f64, f64)> = map.gather(mapfile::NODES, |element, out| {
        let (id, lat, lon) = match element {
            Element::Node(n) => (n.id(), n.lat(), n.lon()),
            Element::DenseNode(n) => (n.id(), n.lat(), n.lon()),
            _ => return,
        };
        if wanted.binary_search(&id).is_ok() {
            out.push((id, lat, lon));
        }
    })?;
    places.sort_unstable_by_key(|p| p.0);
    laps::lap("buildings: the nodes");
    let place = |id: i64| places.binary_search_by_key(&id, |p| p.0).ok().map(|n| [places[n].1, places[n].2]);
    let located = |nodes: &[i64]| nodes.iter().map(|&id| place(id)).collect::<Option<Vec<[f64; 2]>>>();

    let index: HashMap<TileId, usize> = blocks.iter().enumerate().map(|(n, &b)| (b, n)).collect();
    let level = blocks.first().map_or(0, |b| b.level);
    let made: Vec<Option<(usize, Footprint)>> = laps::parallel::map(&taken, |_, t| {
        let (source, rings, said) = match t {
            Taken::Way { id, nodes, said } => (Source::Way(*id), oriented(located(nodes)?, Vec::new()), *said),
            Taken::Relation { id, members, said } => {
                let role = |outer: bool| members.iter().filter(|m| m.1 == outer).filter_map(|m| member_ways.get(&m.0).cloned()).collect::<Vec<_>>();
                let outers = rings_of(role(true));
                let inners: Vec<Vec<[f64; 2]>> = rings_of(role(false)).iter().filter_map(|r| located(r)).collect();
                // The largest outline, with the courtyards inside it: a
                // relation of several outlines is drawn as its largest.
                let outlines: Vec<Vec<[f64; 2]>> = outers.iter().filter_map(|r| located(r)).collect();
                let outer = outlines.into_iter().max_by(|a, b| {
                    let size = |r: &Vec<[f64; 2]>| oriented(r.clone(), Vec::new()).first().map_or(0.0, |r| { let p = Plane::new(r[0]); shape::area(&[r.iter().map(|&q| p.to_plane(q)).collect()]) });
                    size(a).total_cmp(&size(b))
                })?;
                let inside: Vec<Vec<[f64; 2]>> = inners.into_iter().filter(|r| shape::contains(&[outer.clone()], r[0])).collect();
                (Source::Relation(*id), oriented(outer, inside), *said)
            }
            Taken::Runway { .. } | Taken::Place { .. } => return None,
        };
        if rings.is_empty() {
            return None;
        }
        let m = middle(&rings);
        let block = *index.get(&TileId::containing(level, m[0], m[1]))?;
        Some((block, Footprint { source, kind: said.kind, roof: said.roof, roof_known: said.roof_known, rings, height: said.height, levels: said.levels, roof_height: said.roof_height, roof_levels: said.roof_levels, part: said.part, structure: said.structure, style: said.style }))
    });
    let mut out: Vec<Vec<Footprint>> = vec![Vec::new(); blocks.len()];
    for (block, f) in made.into_iter().flatten() {
        out[block].push(f);
    }
    for list in &mut out {
        list.sort_by_key(|f| f.source);
    }
    let near = |p: [f64; 2]| blocks.iter().any(|b| {
        let [s, w, n, e] = edges(*b);
        p[0] > s - 0.01 && p[0] < n + 0.01 && p[1] > w - 0.01 && p[1] < e + 0.01
    });
    let mut runways: Vec<Runway> = taken
        .iter()
        .filter_map(|t| match t {
            Taken::Runway { id, nodes, width } => {
                let line = located(nodes)?;
                line.iter().any(|&p| near(p)).then(|| Runway { id: *id, line, width: *width })
            }
            _ => None,
        })
        .collect();
    runways.sort_by_key(|r| r.id);
    let mut found: Vec<Place> = taken
        .iter()
        .filter_map(|t| match t {
            Taken::Place { name, members } => {
                let rings = rings_of(members.iter().filter_map(|m| member_ways.get(m).cloned()).collect());
                Some(Place { name: name.clone(), outlines: rings.iter().filter_map(|r| located(r)).collect() })
            }
            _ => None,
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    laps::lap("buildings: footprints");
    Ok((out, runways, found))
}

/// A gzip file's contents (RFC 1952): one member, as Microsoft's are.
fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() < 18 || bytes[0] != 0x1f || bytes[1] != 0x8b || bytes[2] != 8 {
        return Err("not gzip".into());
    }
    let flags = bytes[3];
    let mut at = 10;
    if flags & 4 != 0 {
        at += 2 + u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
    }
    for bit in [8, 16] {
        if flags & bit != 0 {
            at += bytes[at..].iter().position(|&b| b == 0).ok_or("a gzip header that does not end")? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let size = u32::from_le_bytes(bytes[bytes.len() - 4..].try_into().unwrap());
    let out = miniz_oxide::inflate::decompress_to_vec(&bytes[at..bytes.len() - 8]).map_err(|e| format!("inflating: {e:?}"))?;
    if out.len() as u32 != size {
        return Err(format!("{} bytes inflated, the trailer says {size}: more than one member?", out.len()));
    }
    Ok(out)
}

#[derive(Deserialize)]
struct MsFeature {
    properties: MsProperties,
    geometry: MsGeometry,
}

#[derive(Deserialize)]
struct MsProperties {
    height: Option<f64>,
}

#[derive(Deserialize)]
struct MsGeometry {
    #[serde(rename = "type")]
    kind: String,
    coordinates: serde_json::Value,
}

/// One of Microsoft's files as footprints: `file` is its number among
/// the files given, for the footprints' ids. A height of -1 or none is
/// none.
pub fn microsoft(path: &Path, file: u32) -> Result<Vec<Footprint>, String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let text = gunzip(&std::fs::read(path).map_err(|e| describe(&e))?).map_err(|e| describe(&e))?;
    let lines: Vec<&[u8]> = text.split(|&b| b == b'\n').filter(|l| !l.is_empty()).collect();
    let made: Vec<Result<Option<Footprint>, String>> = laps::parallel::map(&lines, |n, line| {
        let f: MsFeature = serde_json::from_slice(line).map_err(|e| describe(&format!("line {}: {e}", n + 1)))?;
        if f.geometry.kind != "Polygon" {
            return Ok(None);
        }
        let rings: Vec<Vec<[f64; 2]>> = serde_json::from_value::<Vec<Vec<[f64; 2]>>>(f.geometry.coordinates).map_err(|e| describe(&format!("line {}: {e}", n + 1)))?
            .into_iter()
            .map(|r| r.into_iter().map(|[lon, lat]| [lat, lon]).collect())
            .collect();
        let Some((outer, inner)) = rings.split_first() else { return Ok(None) };
        let rings = oriented(outer.clone(), inner.to_vec());
        if rings.is_empty() {
            return Ok(None);
        }
        let height = f.properties.height.filter(|h| *h > 0.0).map(|h| h as f32);
        Ok(Some(Footprint { source: Source::Microsoft(file, n as u32), kind: Kind::Other, roof: Roof::Flat, roof_known: false, rings, height, levels: None, roof_height: None, roof_levels: None, part: false, structure: false, style: Default::default() }))
    });
    let out: Vec<Footprint> = made.into_iter().collect::<Result<Vec<_>, String>>()?.into_iter().flatten().collect();
    laps::lap("buildings: Microsoft's footprints");
    Ok(out)
}

/// The OpenStreetMap ids of what the landmarks stand for: their
/// footprints are theirs (README, "Buildings", "Landmarks are not
/// doubled").
#[derive(Default, Serialize, Deserialize)]
pub struct Landmarks {
    #[serde(default)]
    pub osm_ways: Vec<i64>,
    #[serde(default)]
    pub osm_relations: Vec<i64>,
}

/// The landmarks' own shapes in plan: every triangle of each one's
/// coarsest level, `[lat, lon]`. A building whose middle is under one is
/// the landmark's, whether or not the map's ids say so: the rule for a
/// landmark with no footprint of its own in the map (README,
/// "Buildings").
#[derive(Default)]
pub struct Plans {
    triangles: Vec<[[f64; 2]; 3]>,
    cells: HashMap<(i64, i64), Vec<usize>>,
}

/// A triangle's box, `[lat, lon]` lowest and highest.
fn bounds_of(tri: &[[f64; 2]; 3]) -> ([f64; 2], [f64; 2]) {
    (tri.iter().fold([f64::INFINITY; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]), tri.iter().fold([f64::NEG_INFINITY; 2], |a, p| [a[0].max(p[0]), a[1].max(p[1])]))
}

/// What a block's heights take of the landmarks (`landmark-blocks`): the
/// ids among its footprints that landmarks stand for, and the
/// triangles of their shapes that reach into it. A landmark added
/// elsewhere leaves it as it is, and the block's heights are not made
/// again.
#[derive(Default, Serialize, Deserialize)]
pub struct BlockLandmarks {
    pub osm_ways: Vec<i64>,
    pub osm_relations: Vec<i64>,
    pub triangles: Vec<[[f64; 2]; 3]>,
}

/// A cell of `Plans`, degrees.
const PLAN_CELL: f64 = 0.001;

impl Plans {
    /// From the list of landmarks and their meshes: `meshes` must hold
    /// the file each entry's coarsest level names, as served.
    pub fn new(index: &landmark_format::index::Index, meshes: &[PathBuf]) -> Result<Plans, String> {
        let mut plans = Plans::default();
        for entry in &index.landmarks {
            // A crown or a rotating blade over a building does not own its
            // footprint, nor does an airliner beside it.
            if entry.is_vegetation() || entry.is_wind_farm() || entry.is_airliners() { continue; }
            let Some(level) = entry.levels.last() else { continue };
            let file = meshes.iter().find(|m| m.to_string_lossy().ends_with(&level.path)).ok_or(format!("{}: no mesh {}", entry.name, level.path))?;
            // A level is one mesh, or one mesh placed many times (a row
            // of cranes): each copy keeps its own ground.
            let level = landmark::mesh::PlacedLevel::decode(&std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?)?;
            let mesh = level.model.mesh();
            let copies = level.placements.len().max(1);
            let (vertices, indices) = (&mesh.vertices, &mesh.indices);
            let mut at: Vec<[f64; 2]> = Vec::with_capacity(copies * vertices.len());
            for copy in 0..copies {
                let placement = level.placements.get(copy).copied();
                for v in vertices {
                    let position = placement.map_or(v.position, |p| p.point(v.position));
                    let g = geodesy::from_ecef(mesh.origin + position.as_dvec3());
                    at.push([g.lat.to_degrees(), g.lon.to_degrees()]);
                }
            }
            let placed: Vec<u32> = (0..copies as u32).flat_map(|copy| indices.iter().map(move |i| i + copy * vertices.len() as u32)).collect();
            for t in placed.chunks(3) {
                plans.add([at[t[0] as usize], at[t[1] as usize], at[t[2] as usize]]);
            }
        }
        Ok(plans)
    }

    /// From triangles, as `of_block` gives them.
    pub fn from_triangles(triangles: Vec<[[f64; 2]; 3]>) -> Plans {
        let mut plans = Plans::default();
        for tri in triangles {
            plans.add(tri);
        }
        plans
    }

    fn add(&mut self, tri: [[f64; 2]; 3]) {
        let n = self.triangles.len();
        let (lo, hi) = bounds_of(&tri);
        for i in (lo[0] / PLAN_CELL).floor() as i64..=(hi[0] / PLAN_CELL).floor() as i64 {
            for j in (lo[1] / PLAN_CELL).floor() as i64..=(hi[1] / PLAN_CELL).floor() as i64 {
                self.cells.entry((i, j)).or_default().push(n);
            }
        }
        self.triangles.push(tri);
    }

    /// The triangles that reach into a block, in their order: all that
    /// can hold the middle of a building of it (`covers`).
    pub fn of_block(&self, block: TileId) -> Vec<[[f64; 2]; 3]> {
        let [south, west, north, east] = edges(block);
        self.triangles
            .iter()
            .filter(|tri| {
                let (lo, hi) = bounds_of(tri);
                hi[0] >= south && lo[0] <= north && hi[1] >= west && lo[1] <= east
            })
            .copied()
            .collect()
    }

    /// Whether a point is under a landmark.
    pub fn covers(&self, p: [f64; 2]) -> bool {
        let Some(near) = self.cells.get(&((p[0] / PLAN_CELL).floor() as i64, (p[1] / PLAN_CELL).floor() as i64)) else { return false };
        near.iter().any(|&n| {
            let [a, b, c] = self.triangles[n];
            let side = |u: [f64; 2], v: [f64; 2]| (v[0] - u[0]) * (p[1] - u[1]) - (v[1] - u[1]) * (p[0] - u[0]);
            let (d1, d2, d3) = (side(a, b), side(b, c), side(c, a));
            let area = side(a, b) + side(b, c) + side(c, a);
            area.abs() > 0.0 && !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
        })
    }
}

/// What `building-heights` was given.
pub struct Given<'a> {
    pub block: TileId,
    /// Heights the map has wrong, by way (`Override`).
    pub overrides: HashMap<i64, f64>,
    pub osm: Vec<Footprint>,
    pub microsoft: Vec<Footprint>,
    pub runways: Vec<Runway>,
    pub obstacles: Vec<crate::dof::Obstacle>,
    pub landmarks: Landmarks,
    pub plans: Plans,
    pub ground: &'a landmark_ground::Ground,
    pub lidar: &'a [PathBuf],
    pub geoid18: &'a Path,
    pub roof_class: u8,
}

/// What `building-heights` did, for the report.
#[derive(Default, Serialize)]
pub struct Report {
    pub block: [u32; 3],
    /// Footprints of the map in the block, and of Microsoft's.
    pub map: usize,
    pub microsoft: usize,
    /// Microsoft's left out for lying on one of the map's, and of those
    /// the heights the map's took.
    pub microsoft_on_the_map: usize,
    pub microsoft_heights_taken: usize,
    /// The map's left out because a landmark stands for them, and those
    /// left out for standing under a landmark's own shape.
    pub landmarks: usize,
    pub under_landmarks: usize,
    /// Towers and masts the map has as buildings, left out with their parts.
    pub structures: usize,
    /// The map's parts of buildings, and the outlines drawn as their parts.
    pub parts: usize,
    pub outlines_with_parts: usize,
    /// Of those outlines, how many have ground that no part covers, the
    /// buildings drawn on it, and those left out for the open air that
    /// the lidar found there.
    pub outlines_with_remainders: usize,
    pub remainders: usize,
    pub open_remainders: usize,
    /// Obstacles left to a neighbour the map has a height for, or not
    /// placed for not fitting the levels of the footprint they are in.
    pub obstacles_left: usize,
    /// Left out: with no terrain under them, standing on water, on a runway.
    pub no_ground: usize,
    pub on_water: usize,
    pub on_runways: usize,
    /// How many buildings have their height from each basis.
    pub basis: Vec<(Basis, usize)>,
    /// The obstacles of the FAA's file in the block that are buildings,
    /// and how many stand in a footprint.
    pub obstacles: usize,
    pub obstacles_placed: usize,
    /// Buildings the lidar was read for, and measured.
    pub lidar_asked: usize,
    pub lidar_measured: usize,
    pub buildings: usize,
}

/// How far from a footprint an obstacle is looked for a building of the
/// map's height, m: 60 m, a little over the FAA's accuracy code 4 (50 ft
/// horizontally), which most buildings in the file have.
const OBSTACLE_REACH: f64 = 60.0;

/// How far apart the returns read for a roof are, m: the survey's coarser
/// levels only, nearly three a square metre where the survey has twelve,
/// so that a house's roof of 50 m² still has over a hundred; a fifth of
/// the decoding, which was most of the step's time.
const LIDAR_SPACING: f64 = 0.7;

/// The least returns of a roof and of the ground beside it for a
/// measurement: a choice, enough for a percentile to mean something.
const ROOF_RETURNS: usize = 10;
const GROUND_RETURNS: usize = 5;
/// The most of a building's height that one of its levels takes, m.
/// ESTIMATE: a hall's storey, twice an office's.
const TALL_STOREY: f32 = 8.0;
/// The least building, m², whose roof's shape is read from the lidar: a
/// smaller one has too few returns.
const SHAPED: f64 = 60.0;
/// The side of a square of roof a plane is fitted to, m, and how far the
/// returns may be from the plane, m, root mean square.
const FACET: f64 = 3.0;
const FACET_OFF: f64 = 0.15;
/// The steepness of a pitched roof: 2 in 12 to 12 in 12.
const STEEP: std::ops::RangeInclusive<f64> = 0.16..=1.0;
/// The cell, m, in which a roof read at `LIDAR_SPACING` has a return.
const ROOFED: f64 = 2.0;
/// Ground beside a building is taken between these distances from its
/// outline, m: past the eaves and a wall's foot, within its lot.
const BESIDE: [f64; 2] = [2.0, 15.0];

/// What the lidar says of a building.
#[derive(Clone, Copy)]
struct Measured {
    /// Its top over the ground beside it, m.
    top: f64,
    /// Where its roof slopes from its walls: the eaves over the ground, and
    /// how far in from the walls the slope goes, m.
    pitched: Option<(f64, f64)>,
}

/// Whether a roof slopes from its walls, from its returns in the plane
/// of its outline, `(place, height)`: its eaves' height, and how far in
/// the slope goes. The share of the roof that slopes is that of the squares
/// a plane fits; the slope is taken to be the ground nearest the walls,
/// as steep as `rules::PITCH`, as it is drawn.
fn pitched(flat: &[Vec<[f64; 2]>], returns: &[([f64; 2], f64)]) -> Option<(f64, f64)> {
    let mut squares: std::collections::BTreeMap<(i64, i64), Vec<([f64; 2], f64)>> = Default::default();
    for &(p, h) in returns {
        squares.entry(((p[0] / FACET).floor() as i64, (p[1] / FACET).floor() as i64)).or_default().push((p, h));
    }
    let (mut steep, mut level) = (0usize, 0usize);
    for of in squares.values().filter(|of| of.len() >= 6) {
        let n = of.len() as f64;
        let mean = |f: &dyn Fn(&([f64; 2], f64)) -> f64| of.iter().map(f).sum::<f64>() / n;
        let (x, y, z) = (mean(&|q| q.0[0]), mean(&|q| q.0[1]), mean(&|q| q.1));
        let (xx, xy, yy) = (mean(&|q| (q.0[0] - x).powi(2)), mean(&|q| (q.0[0] - x) * (q.0[1] - y)), mean(&|q| (q.0[1] - y).powi(2)));
        let (xz, yz) = (mean(&|q| (q.0[0] - x) * (q.1 - z)), mean(&|q| (q.0[1] - y) * (q.1 - z)));
        let det = xx * yy - xy * xy;
        if det < 0.05 {
            continue;
        }
        let (a, b) = ((xz * yy - yz * xy) / det, (yz * xx - xz * xy) / det);
        let off = mean(&|q| (q.1 - z - a * (q.0[0] - x) - b * (q.0[1] - y)).powi(2)).sqrt();
        if off > FACET_OFF {
            continue;
        }
        if STEEP.contains(&a.hypot(b)) { steep += 1 } else { level += 1 }
    }
    let share = steep as f64 / (steep + level) as f64;
    // Few squares fit: trees over it, or plant.
    if steep + level < 4 || share < 0.4 || (steep + level) * 4 < squares.len() {
        return None;
    }
    let mut depths: Vec<f64> = returns.iter().map(|(p, _)| shape::depth(flat, *p)).collect();
    let mut sorted = depths.clone();
    sorted.sort_by(f64::total_cmp);
    let run = if share > 0.85 { sorted[sorted.len() - 1] } else { sorted[((sorted.len() - 1) as f64 * share) as usize] };
    for (d, (_, h)) in depths.iter_mut().zip(returns) {
        *d = h - rules::PITCH * d.min(run);
    }
    depths.sort_by(f64::total_cmp);
    Some((depths[depths.len() / 2], run)).filter(|_| run > 1.0)
}

/// What a footprint gives as a building, its height from the first of
/// `measured` (map, obstacle, lidar) or its levels, Microsoft's or the
/// rule; its rise from the map, or the pitch rule.
fn settle(f: &Footprint, given: Option<f64>, obstacle: Option<f64>, lidar: Option<Measured>, microsoft: Option<f64>, base: f64) -> Building {
    let kind = f.kind;
    let mut roof = building::house::roof(f);
    let flat: Vec<Vec<[f64; 2]>> = {
        let p = Plane::new(f.rings[0][0]);
        f.rings.iter().map(|r| r.iter().map(|&q| p.to_plane(q)).collect()).collect()
    };
    // A roof the map does not name, as the lidar has it (a house's is
    // `house`'s).
    let sloped = lidar.and_then(|l| l.pitched).filter(|_| !f.roof_known && kind != Kind::House && shape::area(&flat) >= SHAPED);
    let sloped = sloped.and_then(|(eaves, run)| Some((eaves, building::hip::hip(&flat, run)?.reach * rules::PITCH)));
    if sloped.is_some() {
        roof = Roof::Hipped;
    }
    // The rise of a pitched roof: the map's, else its levels', else the
    // pitch over half the shorter side of the rectangle of this area
    // and perimeter.
    let rise = if let Some((_, rise)) = sloped {
        rise
    } else if roof == Roof::Flat {
        0.0
    } else if let Some(h) = f.roof_height {
        h as f64
    } else if let Some(l) = f.roof_levels {
        l as f64 * rules::storey(kind)
    } else {
        let area = shape::area(&flat);
        let ring = &flat[0];
        let perimeter: f64 = (0..ring.len()).map(|i| { let (a, b) = (ring[i], ring[(i + 1) % ring.len()]); (b[0] - a[0]).hypot(b[1] - a[1]) }).sum();
        let half = perimeter / 4.0;
        let short = (half - (half * half - area).max(0.0).sqrt()).max(1.0);
        building::house::pitch(f) * short / 2.0
    };
    // Heights measured are to the top: the walls stop the rise short of it.
    let measured = |top: f64, basis: Basis| (basis, (top - rise).max(top / 2.0), rise.min(top / 2.0));
    let (basis, height, rise) = if let Some(h) = given {
        measured(h, Basis::Override)
    } else if let Some(h) = f.height.filter(|_| !matches!(f.source, Source::Microsoft(..))) {
        measured(h as f64, Basis::Map)
    } else if let Some(o) = obstacle {
        measured(o, Basis::Obstacle)
    } else if let Some(l) = lidar {
        match sloped {
            Some((eaves, rise)) if eaves > 2.0 => (Basis::Lidar, eaves, rise),
            _ => measured(l.top, Basis::Lidar),
        }
    } else if let Some(levels) = f.levels {
        (Basis::Levels, rules::walls(kind, levels as f64, roof), rise)
    } else if let Some(m) = microsoft {
        if m < rules::TRUSTED {
            measured(m, Basis::Microsoft)
        } else {
            let rule = rules::walls(kind, rules::storeys(kind), roof) + rise;
            measured(m.max(rule), Basis::MicrosoftFloor)
        }
    } else {
        (Basis::Rule, rules::walls(kind, rules::storeys(kind), roof), rise)
    };
    let commercial = building::commercial::eligible(f, basis, height);
    Building { source: f.source, kind, roof, rings: f.rings.clone(), base, height, rise, basis, commercial, style: f.style }
}

/// A height the map has wrong, with where the right one is from
/// (`assets/buildings/overrides.json`): to the building's top, m.
#[derive(Clone, Debug, Deserialize)]
pub struct Override {
    pub way: i64,
    pub height: f64,
    /// Read so that an entry that does not cite its source is an error.
    #[allow(dead_code)]
    pub source: String,
}

/// A block's buildings with their heights settled, and what was done.
pub fn heights(given: Given) -> Result<(Vec<Building>, Report), String> {
    let block = given.block;
    let [south, west, north, east] = edges(block);
    let inside = |p: [f64; 2]| p[0] >= south && p[0] < north && p[1] >= west && p[1] < east;
    let mut report = Report { block: [block.level as u32, block.x, block.y], map: given.osm.len(), ..Default::default() };
    let microsoft: Vec<&Footprint> = given.microsoft.iter().filter(|f| inside(middle(&f.rings))).collect();
    report.microsoft = microsoft.len();

    // The map's footprints in cells of a thousandth of a degree, by box.
    const CELL: f64 = 0.001;
    let bbox = |rings: &[Vec<[f64; 2]>]| {
        let lats = rings[0].iter().map(|p| p[0]);
        let lons = rings[0].iter().map(|p| p[1]);
        [lats.clone().fold(f64::INFINITY, f64::min), lons.clone().fold(f64::INFINITY, f64::min), lats.fold(f64::NEG_INFINITY, f64::max), lons.fold(f64::NEG_INFINITY, f64::max)]
    };
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (n, f) in given.osm.iter().enumerate() {
        let b = bbox(&f.rings);
        for i in (b[0] / CELL).floor() as i64..=(b[2] / CELL).floor() as i64 {
            for j in (b[1] / CELL).floor() as i64..=(b[3] / CELL).floor() as i64 {
                grid.entry((i, j)).or_default().push(n);
            }
        }
    }

    // Microsoft's: left out where one of the map's lies on it; its
    // height given to the map's where they are the same building, its
    // middle in the map's and their areas within a factor of two.
    let area = |rings: &[Vec<[f64; 2]>]| {
        let p = Plane::new(rings[0][0]);
        shape::area(&rings.iter().map(|r| r.iter().map(|&q| p.to_plane(q)).collect()).collect::<Vec<_>>())
    };
    let matched: Vec<Option<(usize, bool)>> = laps::parallel::map(&microsoft, |_, m| {
        let mm = middle(&m.rings);
        let b = bbox(&m.rings);
        let mut candidates: Vec<usize> = Vec::new();
        for i in (b[0] / CELL).floor() as i64..=(b[2] / CELL).floor() as i64 {
            for j in (b[1] / CELL).floor() as i64..=(b[3] / CELL).floor() as i64 {
                if let Some(v) = grid.get(&(i, j)) {
                    candidates.extend(v);
                }
            }
        }
        candidates.sort_unstable();
        candidates.dedup();
        for n in candidates {
            let o = &given.osm[n];
            let mine = shape::contains(&o.rings, mm);
            if mine || shape::contains(&m.rings, middle(&o.rings)) {
                let ratio = area(&m.rings) / area(&o.rings).max(1e-6);
                return Some((n, mine && (0.5..=2.0).contains(&ratio)));
            }
        }
        None
    });
    let mut microsoft_height: HashMap<usize, (f64, f64)> = HashMap::new();
    let mut alone: Vec<&Footprint> = Vec::new();
    for (m, hit) in microsoft.iter().zip(&matched) {
        match hit {
            None => alone.push(m),
            Some((n, same)) => {
                report.microsoft_on_the_map += 1;
                if *same && !given.osm[*n].part && let Some(h) = m.height {
                    // The largest of Microsoft's that is the same building.
                    let a = area(&m.rings);
                    let entry = microsoft_height.entry(*n).or_insert((0.0, h as f64));
                    if a > entry.0 {
                        *entry = (a, h as f64);
                    }
                }
            }
        }
    }
    report.microsoft_heights_taken = microsoft_height.len();

    // The map's, less the landmarks'. An outline with parts in it is
    // drawn as its parts (Simple 3D Buildings), and as a building on the
    // ground they leave (`remainder`). Each part is of its kind; a part
    // with no height of its own has the outline's, in proportion to its
    // levels where it has them.
    let landmark_ways: HashSet<i64> = given.landmarks.osm_ways.iter().copied().collect();
    let landmark_relations: HashSet<i64> = given.landmarks.osm_relations.iter().copied().collect();
    let theirs = |f: &Footprint| match f.source {
        Source::Way(id) => landmark_ways.contains(&id),
        Source::Relation(id) => landmark_relations.contains(&id),
        _ => false,
    };
    let parts: Vec<usize> = (0..given.osm.len()).filter(|&n| given.osm[n].part).collect();
    let mut part_cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for &n in &parts {
        let m = middle(&given.osm[n].rings);
        part_cells.entry(((m[0] / CELL).floor() as i64, (m[1] / CELL).floor() as i64)).or_default().push(n);
    }
    // Each part's outline: the one its middle is in.
    let parts_in: Vec<Vec<usize>> = laps::parallel::map(&given.osm, |_, f| {
        if f.part || parts.is_empty() {
            return Vec::new();
        }
        let b = bbox(&f.rings);
        let mut found = Vec::new();
        for i in (b[0] / CELL).floor() as i64..=(b[2] / CELL).floor() as i64 {
            for j in (b[1] / CELL).floor() as i64..=(b[3] / CELL).floor() as i64 {
                for &p in part_cells.get(&(i, j)).map_or(&[][..], |v| v.as_slice()) {
                    if shape::contains(&f.rings, middle(&given.osm[p].rings)) {
                        found.push(p);
                    }
                }
            }
        }
        found
    });
    let owners: Vec<Option<()>> = parts_in.iter().map(|v| (!v.is_empty()).then_some(())).collect();
    let mut owner_of_part: HashMap<usize, usize> = HashMap::new();
    for (n, found) in parts_in.iter().enumerate() {
        for &p in found {
            owner_of_part.entry(p).or_insert(n);
        }
    }
    let adopted: Vec<Footprint> = parts
        .iter()
        .map(|&p| {
            let mut part = given.osm[p].clone();
            if let Some(&o) = owner_of_part.get(&p) {
                let outline = &given.osm[o];
                part.kind = outline.kind;
                if part.height.is_none() {
                    // The outline's height is its tallest part's: a part
                    // of levels only has it in proportion to the most
                    // levels of the outline's parts.
                    let most = parts_in[o].iter().filter_map(|&q| given.osm[q].levels).chain(outline.levels).fold(0.0f32, f32::max);
                    part.height = match (outline.height, part.levels) {
                        (Some(h), Some(l)) if most > 0.0 => Some(h * l / most),
                        (Some(h), None) => Some(h),
                        _ => None,
                    };
                    if part.levels.is_none() {
                        part.levels = outline.levels;
                    }
                }
            }
            part
        })
        .collect();
    report.outlines_with_parts = owners.iter().filter(|o| o.is_some()).count();
    report.parts = parts.len();
    // The boxes of structures, a hundred metres more each way.
    let structures: Vec<[f64; 4]> = given.osm.iter().filter(|f| f.structure && !f.part).map(|f| {
        let b = bbox(&f.rings);
        [b[0] - 0.001, b[1] - 0.0012, b[2] + 0.001, b[3] + 0.0012]
    }).collect();
    let mut all: Vec<(&Footprint, Option<f64>)> = Vec::new();
    for (n, f) in given.osm.iter().enumerate() {
        if f.structure && !f.part {
            report.structures += 1;
        }
        if f.part || owners[n].is_some() || f.structure {
            continue;
        }
        if theirs(f) {
            report.landmarks += 1;
            continue;
        }
        all.push((f, microsoft_height.get(&n).map(|h| h.1)));
    }
    for (k, part) in adopted.iter().enumerate() {
        let owner = owner_of_part.get(&parts[k]).map(|&o| &given.osm[o]);
        // A tower mapped as a relation of legs is drawn by the map as its
        // largest leg (`footprints`): a part of it may lie between the
        // legs, in the box about them but in none.
        let m = middle(&part.rings);
        let in_structure = || structures.iter().any(|b| m[0] >= b[0] && m[0] <= b[2] && m[1] >= b[1] && m[1] <= b[3]);
        if part.structure || owner.is_some_and(|o| o.structure) || (owner.is_none() && in_structure()) {
            continue;
        }
        if theirs(part) || owner.is_some_and(|o| theirs(o)) {
            report.landmarks += 1;
            continue;
        }
        all.push((part, None));
    }
    all.extend(alone.into_iter().map(|m| (m, m.height.map(|h| h as f64))));

    // The ground of an outline that its parts leave. The outline's
    // height or levels are this ground's, unless a part has the same: then
    // they are that part's. A height too great for the outline's levels is
    // a dome's or a spire's. With neither, the lidar has the height, else
    // the levels are the lowest part's or the kind's, the fewer.
    let outlines: Vec<usize> = (0..given.osm.len()).filter(|&n| !given.osm[n].structure && !parts_in[n].is_empty() && !theirs(&given.osm[n])).collect();
    let part_boxes: Vec<[f64; 4]> = parts.iter().map(|&p| bbox(&given.osm[p].rings)).collect();
    let left: Vec<Vec<Footprint>> = laps::parallel::map(&outlines, |_, &n| {
        let f = &given.osm[n];
        let plane = Plane::new(f.rings[0][0]);
        let flat = |rings: &[Vec<[f64; 2]>]| -> remainder::Rings { rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect() };
        let b = bbox(&f.rings);
        let over: Vec<remainder::Rings> = parts
            .iter()
            .zip(&part_boxes)
            .filter(|(_, q)| q[0] < b[2] && q[2] > b[0] && q[1] < b[3] && q[3] > b[1])
            .map(|(&p, _)| flat(&given.osm[p].rings))
            .collect();
        let same = |a: f32, b: f32| (a - b).abs() <= 0.1 * a.max(b);
        let mine = parts_in[n].iter().map(|&p| &given.osm[p]);
        let height = f.height.filter(|&h| f.levels.is_none_or(|l| h <= TALL_STOREY * l) && !mine.clone().any(|p| p.height.is_some_and(|q| same(h, q))));
        let own = f.levels.filter(|&l| !mine.clone().any(|p| p.levels.is_some_and(|q| same(l, q))));
        let levels = own.or_else(|| mine.filter_map(|p| p.levels).reduce(f32::min).map(|l| l.min(rules::storeys(f.kind) as f32)));
        remainder::pieces(&flat(&f.rings), &over)
            .into_iter()
            .map(|rings| Footprint { rings: rings.iter().map(|r| r.iter().map(|&p| plane.from_plane(p)).collect()).collect(), height, levels, roof_height: None, roof_levels: None, ..f.clone() })
            .collect()
    });
    report.outlines_with_remainders = left.iter().filter(|l| !l.is_empty()).count();
    let first_left = all.len();
    all.extend(left.iter().flatten().map(|f| (f, None)));

    // The FAA's buildings, each to the footprint it stands in.
    let obstacles: Vec<&crate::dof::Obstacle> = given.obstacles.iter().filter(|o| o.kind == "BLDG" && inside([o.lat, o.lon])).collect();
    report.obstacles = obstacles.len();
    let boxes: Vec<[f64; 4]> = all.iter().map(|(f, _)| bbox(&f.rings)).collect();
    // An obstacle's place is good to tens of feet (the file's accuracy
    // codes): it may fall in a neighbour of the building it is. So it is
    // the height of the footprint it falls in only if the map has no
    // height there, no footprint within `OBSTACLE_REACH` has the map's
    // height within a tenth of it (that one is the building), and the
    // footprint's levels, if the map gives them, put its walls between
    // half and twice that height.
    let mapped = |f: &Footprint| f.height.filter(|_| !matches!(f.source, Source::Microsoft(..))).map(|h| h as f64);
    let reach = OBSTACLE_REACH / 111_000.0;
    // Every height of the map's, outlines with parts among them.
    let heights_mapped: Vec<([f64; 4], f64)> = given.osm.iter().filter_map(|f| Some((bbox(&f.rings), mapped(f)?))).collect();
    let placed: Vec<Option<usize>> = laps::parallel::map(&obstacles, |_, o| {
        let p = [o.lat, o.lon];
        let close = |b: [f64; 4]| p[0] >= b[0] - reach && p[0] <= b[2] + reach && p[1] >= b[1] - reach && p[1] <= b[3] + reach;
        if heights_mapped.iter().any(|(b, h)| close(*b) && (h - o.agl).abs() <= 0.1 * o.agl) {
            return None;
        }
        // An obstacle in an outline with parts is one of the parts.
        let n = (0..first_left).find(|&n| {
            let b = boxes[n];
            p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3] && shape::contains(&all[n].0.rings, p)
        })?;
        let f = all[n].0;
        let fits = f.levels.is_none_or(|l| {
            let walls = rules::walls(f.kind, l as f64, f.roof);
            (0.5 * walls..=2.0 * walls).contains(&o.agl)
        });
        (mapped(f).is_none() && fits).then_some(n)
    });
    let mut obstacle_of: HashMap<usize, f64> = HashMap::new();
    for (o, n) in obstacles.iter().zip(placed) {
        match n {
            Some(n) => {
                let e = obstacle_of.entry(n).or_insert(0.0);
                *e = e.max(o.agl);
                report.obstacles_placed += 1;
            }
            None => report.obstacles_left += 1,
        }
    }

    // Lidar, for those the map and the FAA leave without a height.
    let asked: Vec<usize> = (0..all.len()).filter(|&n| all[n].0.height.is_none() || matches!(all[n].0.source, Source::Microsoft(..))).filter(|n| !obstacle_of.contains_key(n)).collect();
    let (lidar_of, open) = if given.lidar.is_empty() || asked.is_empty() { Default::default() } else { measure(&all, &asked, given.lidar, given.geoid18, given.roof_class, [south, west, north, east])? };
    report.lidar_asked = asked.len();
    report.lidar_measured = lidar_of.len();
    laps::lap("buildings: lidar");

    // Runways' lines in cells.
    let on_runway = |p: [f64; 2]| {
        given.runways.iter().any(|r| {
            let plane = Plane::new(p);
            let line: Vec<[f64; 2]> = r.line.iter().map(|&q| plane.to_plane(q)).collect();
            line.windows(2).any(|w| {
                let (a, b) = (w[0], w[1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let l2 = dx * dx + dy * dy;
                let t = if l2 > 0.0 { ((-a[0]) * dx + (-a[1]) * dy) / l2 } else { 0.0 }.clamp(0.0, 1.0);
                (a[0] + t * dx).hypot(a[1] + t * dy) < r.width / 2.0
            })
        })
    };

    enum Fate {
        Kept(Building),
        NoGround,
        Open,
        Water,
        Runway,
        Landmark,
    }
    let fates: Vec<Fate> = laps::parallel::map(&all, |n, (f, ms)| {
        let m = middle(&f.rings);
        if given.plans.covers(m) {
            return Fate::Landmark;
        }
        if n >= first_left && open.contains(&n) {
            return Fate::Open;
        }
        if on_runway(m) {
            return Fate::Runway;
        }
        if given.ground.water(m[0], m[1]).is_some_and(|w| w > 0.5) {
            return Fate::Water;
        }
        let heights: Option<Vec<f64>> = f.rings[0].iter().chain(std::iter::once(&m)).map(|p| given.ground.height(p[0], p[1])).collect();
        let Some(base) = heights.map(|h| h.into_iter().fold(f64::INFINITY, f64::min)) else { return Fate::NoGround };
        let given_height = match f.source {
            Source::Way(id) if n < first_left => given.overrides.get(&id).copied(),
            _ => None,
        };
        Fate::Kept(settle(f, given_height, obstacle_of.get(&n).copied(), lidar_of.get(&n).copied(), *ms, base))
    });
    let mut buildings = Vec::new();
    for (n, fate) in fates.into_iter().enumerate() {
        match fate {
            Fate::Kept(b) => {
                report.remainders += usize::from(n >= first_left);
                buildings.push(b);
            }
            Fate::Open => report.open_remainders += 1,
            Fate::NoGround => report.no_ground += 1,
            Fate::Water => report.on_water += 1,
            Fate::Runway => report.on_runways += 1,
            Fate::Landmark => report.under_landmarks += 1,
        }
    }
    buildings.sort_by_key(|b| b.source);
    let mut by: std::collections::BTreeMap<Basis, usize> = std::collections::BTreeMap::new();
    for b in &buildings {
        *by.entry(b.basis).or_default() += 1;
    }
    report.basis = by.into_iter().collect();
    report.buildings = buildings.len();
    laps::lap("buildings: heights");
    Ok((buildings, report))
}

/// The roofs' heights over the ground beside them, m, for the buildings
/// `asked` that a survey covers: the 90th percentile of the returns of
/// `roof_class` inside the outline, less the median of the ground's
/// returns `BESIDE` it. Both are heights in the same survey, so the
/// difference does not depend on its vertical datum. And which of them
/// are open to the sky: covered by the survey, with no roof over most of
/// their ground.
fn measure(all: &[(&Footprint, Option<f64>)], asked: &[usize], files: &[PathBuf], geoid18: &Path, roof_class: u8, [south, west, north, east]: [f64; 4]) -> Result<(HashMap<usize, Measured>, HashSet<usize>), String> {
    let region = source::Bounds { south, west, north, east };
    let boxes: Vec<[f64; 4]> = asked.iter().map(|&n| {
        let r = &all[n].0.rings[0];
        let lats = r.iter().map(|p| p[0]);
        let lons = r.iter().map(|p| p[1]);
        let pad = 0.0002;
        [lats.clone().fold(f64::INFINITY, f64::min) - pad, lons.clone().fold(f64::INFINITY, f64::min) - pad, lats.fold(f64::NEG_INFINITY, f64::max) + pad, lons.fold(f64::NEG_INFINITY, f64::max) + pad]
    }).collect();
    // A chunk is read where an asked building is near it.
    // Chunks are wanted where an asked building is, in cells of about
    // 200 m.
    const WANT: f64 = 0.002;
    let mut cells: HashSet<(i64, i64)> = HashSet::new();
    for b in &boxes {
        for i in (b[0] / WANT).floor() as i64..=(b[2] / WANT).floor() as i64 {
            for j in (b[1] / WANT).floor() as i64..=(b[3] / WANT).floor() as i64 {
                cells.insert((i, j));
            }
        }
    }
    let wanted = |b: source::Bounds| {
        ((b.south / WANT).floor() as i64..=(b.north / WANT).floor() as i64).any(|i| ((b.west / WANT).floor() as i64..=(b.east / WANT).floor() as i64).any(|j| cells.contains(&(i, j))))
    };
    let (both, covered) = lidar::sparse(files, &[roof_class, lidar::class::GROUND], geoid18, region, &wanted, LIDAR_SPACING)?;
    let (ground, roofs): (Vec<lidar::Return>, Vec<lidar::Return>) = both.returns.into_iter().partition(|r| r.class == lidar::class::GROUND);
    let (roofs, ground) = (lidar::Survey { crs: both.crs.clone(), adjustment: both.adjustment, returns: roofs }, lidar::Survey { crs: both.crs, adjustment: both.adjustment, returns: ground });
    // Returns in cells of about 10 m.
    const C: f64 = 0.0001;
    let index = |returns: &[lidar::Return]| {
        let mut g: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (n, r) in returns.iter().enumerate() {
            g.entry(((r.lat.to_degrees() / C).floor() as i64, (r.lon.to_degrees() / C).floor() as i64)).or_default().push(n);
        }
        g
    };
    let (roof_index, ground_index) = (index(&roofs.returns), index(&ground.returns));
    let covers = |p: [f64; 2]| covered.iter().any(|c| p[0] >= c.south && p[0] <= c.north && p[1] >= c.west && p[1] <= c.east);
    let found: Vec<Option<(usize, Option<Measured>, bool)>> = laps::parallel::map(asked, |k, &n| {
        let f = all[n].0;
        let b = boxes[k];
        if !covers([b[0], b[1]]) || !covers([b[2], b[3]]) {
            return None;
        }
        let near = |g: &HashMap<(i64, i64), Vec<usize>>, returns: &[lidar::Return]| -> Vec<([f64; 2], f64)> {
            let mut out = Vec::new();
            for i in (b[0] / C).floor() as i64..=(b[2] / C).floor() as i64 {
                for j in (b[1] / C).floor() as i64..=(b[3] / C).floor() as i64 {
                    for &r in g.get(&(i, j)).map_or(&[][..], |v| v.as_slice()) {
                        let r = &returns[r];
                        out.push(([r.lat.to_degrees(), r.lon.to_degrees()], r.height));
                    }
                }
            }
            out
        };
        let plane = Plane::new(f.rings[0][0]);
        let flat: Vec<Vec<[f64; 2]>> = f.rings.iter().map(|r| r.iter().map(|&q| plane.to_plane(q)).collect()).collect();
        let on: Vec<([f64; 2], f64)> = near(&roof_index, &roofs.returns).into_iter().map(|(p, h)| (plane.to_plane(p), h)).filter(|(q, _)| shape::contains(&flat, *q)).collect();
        // The share of the ground with a return over it, in cells wide
        // enough for one each.
        let cells: HashSet<(i64, i64)> = on.iter().map(|(q, _)| ((q[0] / ROOFED).floor() as i64, (q[1] / ROOFED).floor() as i64)).collect();
        let open = cells.len() as f64 * ROOFED * ROOFED < 0.5 * shape::area(&flat);
        let mut roof: Vec<f64> = on.iter().map(|(_, h)| *h).collect();
        let mut beside: Vec<f64> = near(&ground_index, &ground.returns)
            .into_iter()
            .filter(|(p, _)| {
                let q = plane.to_plane(*p);
                let d = shape::distance(&flat, &[vec![q, [q[0] + 1e-3, q[1]], [q[0], q[1] + 1e-3]]]);
                !shape::contains(&flat, q) && (BESIDE[0]..=BESIDE[1]).contains(&d)
            })
            .map(|(_, h)| h)
            .collect();
        if roof.len() < ROOF_RETURNS || beside.len() < GROUND_RETURNS {
            return Some((n, None, open));
        }
        roof.sort_by(f64::total_cmp);
        beside.sort_by(f64::total_cmp);
        let top = roof[(roof.len() * 9) / 10];
        let ground = beside[beside.len() / 2];
        let pitched = pitched(&flat, &on).map(|(eaves, run)| (eaves - ground, run));
        Some((n, Some(Measured { top: top - ground, pitched }).filter(|m| m.top > 1.0), open))
    });
    let found: Vec<(usize, Option<Measured>, bool)> = found.into_iter().flatten().collect();
    Ok((found.iter().filter_map(|f| Some((f.0, f.1?))).collect(), found.iter().filter(|f| f.2).map(|f| f.0).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_join_where_their_ends_meet() {
        let rings = rings_of(vec![vec![1, 2, 3], vec![5, 1], vec![3, 4, 5]]);
        assert_eq!(rings.len(), 1);
        assert_eq!(rings[0].len(), 6);
        assert_eq!(rings[0].first(), rings[0].last());
    }

    #[test]
    fn blocks_are_level_x_y() {
        assert_eq!(block("10,327,726").unwrap(), TileId { level: 10, x: 327, y: 726 });
        assert!(block("10,327").is_err());
    }
}
