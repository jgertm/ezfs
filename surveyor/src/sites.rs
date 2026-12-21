//! Exterior surveys for a site whose parts share one local WGS 84 frame.
//! The map supplies footprint ownership, including holes and stop-area roles.
mod datum;
mod lidar;
mod local_cloud;
mod museums;
mod nadcon;
mod platforms;
mod rings;
mod sf_civic;
mod skylights;
mod stations;

use clap::{Parser, Subcommand};
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::{osm::Extract, plan::Plan};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    nadcon: PathBuf,
    #[arg(long,required=true,num_args=1..)]
    lidar: Vec<PathBuf>,
    #[arg(long)]
    attribution: String,
    #[arg(long)]
    out: PathBuf,
    #[command(subcommand)]
    site: Site,
}
#[derive(Subcommand)]
enum Site {
    CivicHall {
        building: i64,
        #[arg(long)]
        glass: bool,
    },
    CityHall {
        outer: i64,
        outline: i64,
        group: i64,
        #[arg(long)]
        pavement: PathBuf,
        #[arg(long)]
        lights: PathBuf,
    },
    /// Outline of the building and relation of its planted roof.
    Living { building: i64, garden: i64 },
    /// Museum multipolygon and way mapped at the foot of the twisting shaft.
    TowerHall { building: i64, shaft: i64 },
    /// Caltrain stop-area relation and optional depot building.
    Station {
        area: i64,
        /// The operator identifies a centre island with both boarding edges mapped.
        #[arg(long)]
        island_edges: bool,
        /// Above-ground exterior returns in this survey (Golden Gate uses class 4).
        #[arg(long, default_value_t = 6)]
        roof_class: u8,
        /// Wall and roof finish from the depot record.
        #[arg(long, value_enum)]
        finish: Option<DepotFinish>,
        #[arg(long)]
        depot: Option<i64>,
        #[arg(long)]
        lights: PathBuf,
    },
}
#[derive(Clone, Copy, clap::ValueEnum)]
enum DepotFinish {
    BrickTile,
    StuccoTile,
    Sandstone,
    PaintedSiding,
    Masonry,
}
impl DepotFinish {
    fn materials(self) -> (u8, u8) {
        use landmark::mesh::material::*;
        const DARK_MEMBRANE: u8 = 59;
        const SANDSTONE_BLOCKS: u8 = 64;
        const PAINTED_SIDING: u8 = 65;
        const STATION_STUCCO: u8 = 66;
        match self {
            Self::BrickTile => (TAPESTRY_BRICK, CLAY_TILE),
            Self::StuccoTile => (STATION_STUCCO, CLAY_TILE),
            Self::Sandstone => (SANDSTONE_BLOCKS, DARK_MEMBRANE),
            Self::PaintedSiding => (PAINTED_SIDING, DARK_MEMBRANE),
            Self::Masonry => (FORMED_CONCRETE, DARK_MEMBRANE),
        }
    }
}
type Ring = Vec<[f64; 2]>;
struct Survey<'a> {
    args: &'a Args,
    map: &'a Extract,
    plan: Plan,
    name: String,
    ways: BTreeSet<i64>,
    relations: BTreeSet<i64>,
    roofs: Vec<Value>,
    shells: Vec<Value>,
    measurements: Value,
}
fn q(mut heights: Vec<f64>, fraction: f64) -> Result<f64, String> {
    let n = heights
        .len()
        .checked_sub(1)
        .ok_or("no lidar in measurement")?;
    Ok(*heights
        .select_nth_unstable_by((n as f64 * fraction).round() as usize, f64::total_cmp)
        .1)
}
impl Survey<'_> {
    fn ring(&self, nodes: &[i64], outer: bool) -> Result<Ring, String> {
        if nodes.len() < 4 || nodes.first() != nodes.last() {
            return Err("incomplete footprint".into());
        }
        let mut ring = nodes[..nodes.len() - 1]
            .iter()
            .map(|id| {
                let n = self.map.node(*id).ok_or("missing vertex")?;
                Ok(self
                    .plan
                    .of(geodesy::to_ecef(Geodetic::from_degrees(n.lat, n.lon, 0.)))
                    .truncate()
                    .to_array())
            })
            .collect::<Result<Ring, String>>()?;
        if (building::shape::signed_area2(&ring) > 0.) != outer {
            ring.reverse();
        }
        Ok(ring)
    }
    fn way(&mut self, id: i64) -> Result<Ring, String> {
        let w = self.map.way(id).ok_or(format!("missing footprint {id}"))?;
        self.ways.insert(id);
        self.ring(&w.nodes, true)
    }
    fn relation(&mut self, id: i64) -> Result<Vec<Ring>, String> {
        let rings = self.mapped_relation(id)?;
        let rel = self.map.relations.iter().find(|r| r.id == id).unwrap();
        self.relations.insert(id);
        self.ways.extend(
            rel.members
                .iter()
                .filter(|m| m.role == "inner" || m.role == "outer")
                .map(|m| m.id),
        );
        Ok(rings)
    }
    fn mapped_relation(&self, id: i64) -> Result<Vec<Ring>, String> {
        let rel = self
            .map
            .relations
            .iter()
            .find(|r| r.id == id)
            .ok_or("missing relation")?;
        let mut out = vec![];
        for role in ["outer", "inner"] {
            let mut ways = vec![];
            for m in rel.members.iter().filter(|m| m.role == role) {
                ways.push(
                    self.map
                        .way(m.id)
                        .ok_or("incomplete multipolygon")?
                        .nodes
                        .clone(),
                );
            }
            let edges: usize = ways.iter().map(|w| w.len() - 1).sum();
            let rings = rings::rings_of(ways);
            if rings.iter().map(|r| r.len() - 1).sum::<usize>() != edges
                || role == "outer" && rings.len() != 1
            {
                return Err("expected one complete outer circuit".into());
            }
            for ring in rings {
                out.push(self.ring(&ring, role == "outer")?);
            }
        }
        Ok(out)
    }
    fn points(&self, rings: &[Ring]) -> Result<Vec<(u8, DVec3)>, String> {
        self.samples(rings, |k, p, _| (k, p))
    }
    fn samples<T>(
        &self,
        rings: &[Ring],
        sample: impl Fn(u8, DVec3, u16) -> T,
    ) -> Result<Vec<T>, String> {
        let mut lo = DVec2::splat(f64::INFINITY);
        let mut hi = -lo;
        for a in rings.iter().flatten() {
            let p = DVec2::from_array(*a);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        local_cloud::samples(
            &self.args.lidar,
            &self.plan,
            [lo.x - 5., lo.y - 5., hi.x + 5., hi.y + 5.],
            &self.args.geoid18,
            &self.args.nadcon,
            sample,
        )
    }
}
fn within(points: &[(u8, DVec3)], rings: &[Ring], class: u8) -> Vec<DVec3> {
    points
        .iter()
        .filter(|(k, p)| *k == class && building::shape::contains(rings, p.truncate().to_array()))
        .map(|(_, p)| *p)
        .collect()
}
fn heights(points: &[DVec3], fraction: f64) -> Result<f64, String> {
    q(points.iter().map(|p| p.z).collect(), fraction)
}
fn grade(points: &[(u8, DVec3)]) -> Result<f64, String> {
    q(
        points
            .iter()
            .filter(|(k, _)| *k == 2)
            .map(|(_, p)| p.z)
            .collect(),
        0.5,
    )
}
fn level(rings: &[Ring], z: impl Fn(DVec2) -> f64) -> Vec<Vec<DVec3>> {
    rings
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|p| {
                    let xy = DVec2::from_array(*p);
                    xy.extend(z(xy))
                })
                .collect()
        })
        .collect()
}
fn band(low: Vec<Vec<DVec3>>, high: Vec<Vec<DVec3>>, wall: u8, cap: Option<u8>) -> Value {
    json!({"lower":low,"upper":high,"wall":wall,"cap":cap})
}
/// Three-metre bins on the local plane. Reject low wall/ground returns.
/// The upper quartile follows the exterior inclines while suppressing isolated returns.
fn roof(ring: &Ring, pts: &[DVec3], base: f64, kind: &str, pitch: f64) -> Result<Value, String> {
    roof_grid(ring, pts, base, kind, pitch, 3.)
}
fn roof_grid(ring: &Ring, pts: &[DVec3], base: f64, kind: &str, pitch: f64, cell: f64) -> Result<Value, String> {
    let mut grid = BTreeMap::<(i32, i32), Vec<f64>>::new();
    for p in pts.iter().filter(|p| p.z > base + 2.) {
        grid.entry(((p.x / cell).floor() as i32, (p.y / cell).floor() as i32))
            .or_default()
            .push(p.z);
    }
    let surface = grid
        .into_iter()
        .map(|((x, y), v)| Ok([x, y, (q(v, 0.75)? * 100.).round() as i32]))
        .collect::<Result<Vec<_>, String>>()?;
    if surface.len() < 8 {
        return Err("insufficient measured exterior cells".into());
    }
    Ok(
        json!({"outline":ring,"base":base,"kind":kind,"cell":cell,"surface":surface,"pitch":pitch,"garden":[],"solar":[],"windows":[],"canopy":[],"collars":[],"seating":[],"inlet":[]}),
    )
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(&a.map).map_err(|e| e.to_string())?)?;
    let (origin, name) = match a.site {
        Site::Station { area, .. } => {
            let r = map
                .relations
                .iter()
                .find(|r| r.id == area)
                .ok_or("missing stop area")?;
            let n = r
                .members
                .iter()
                .filter(|m| m.kind == landmark::osm::Kind::Node)
                .filter_map(|m| map.node(m.id))
                .find(|n| {
                    n.tags
                        .get("railway")
                        .is_some_and(|v| matches!(v.as_str(), "station" | "halt"))
                })
                .ok_or("missing station node")?;
            ((n.lat, n.lon), r.tags.get("name"))
        }
        Site::CivicHall { building, .. }
        | Site::CityHall {
            outer: building, ..
        }
        | Site::Living { building, .. }
        | Site::TowerHall {
            shaft: building, ..
        } => {
            let w = map.way(building).ok_or("missing building")?;
            let line = map.line(w).ok_or("incomplete outline")?;
            let (x, y) = line[..line.len() - 1]
                .iter()
                .fold((0., 0.), |(x, y), (a, b)| (x + a, y + b));
            let count = (line.len() - 1) as f64;
            let name = if let Site::TowerHall { building, .. }
            | Site::CityHall {
                outline: building, ..
            } = a.site
            {
                map.relations
                    .iter()
                    .find(|r| r.id == building)
                    .and_then(|r| r.tags.get("name"))
            } else {
                w.tags.get("name")
            };
            ((x / count, y / count), name)
        }
    };
    let plan = Plan::at(Geodetic::from_degrees(origin.0, origin.1, 0.));
    let mut s = Survey {
        args: &a,
        map: &map,
        plan,
        name: name.ok_or("unnamed landmark")?.clone(),
        ways: BTreeSet::new(),
        relations: BTreeSet::new(),
        roofs: vec![],
        shells: vec![],
        measurements: json!({}),
    };
    match a.site {
        Site::CivicHall { building, glass } => sf_civic::hall(&mut s, building, glass)?,
        Site::CityHall {
            outline,
            group,
            ref pavement,
            ref lights,
            ..
        } => {
            sf_civic::city_hall(&mut s, outline, group)?;
            sf_civic::plazas(&s, pavement, lights)?;
        }
        Site::Living { building, garden } => museums::living(&mut s, building, garden)?,
        Site::TowerHall { building, shaft } => museums::tower(&mut s, building, shaft)?,
        Site::Station {
            area,
            depot,
            ref lights,
            island_edges,
            roof_class,
            finish,
        } => stations::station(
            &mut s,
            area,
            depot,
            lights,
            island_edges,
            roof_class,
            finish.map(DepotFinish::materials),
        )?,
    }
    laps::lap("fit exterior surfaces");
    fs::write(&a.out,json!({"name":s.name,"plan":plan,"attribution":[map.attribution,a.attribution],"osm_ways":s.ways,"osm_relations":s.relations,"roofs":s.roofs,"shells":s.shells,"measurements":s.measurements}).to_string()).map_err(|e|e.to_string())
}
