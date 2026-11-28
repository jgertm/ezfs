//! Recover the axis and skyline of a mapped water tower and lighthouse.
mod datum;
mod lidar;
mod local_cloud;
mod nadcon;
use clap::Parser;
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::{mesh::material, osm::Extract, plan::Plan};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    lighthouse: i64,
    #[arg(long)]
    tank: i64,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    nadcon: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    lights: PathBuf,
    #[arg(long)]
    range_nm: f32,
    #[arg(long)]
    period: f64,
    #[arg(long)]
    capacity_gallons: f64,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}

// The edge of a horizontal return cluster and its centre. A pair of tail
// quantiles suppress single outliers while retaining the cylinder's full width.
fn quantile(iter: impl Iterator<Item = f64>, q: f64) -> Result<f64, String> {
    let mut a: Vec<_> = iter.collect();
    if a.is_empty() {
        return Err("no lidar returns in tower section".into());
    }
    a.sort_unstable_by(f64::total_cmp);
    Ok(a[((a.len() - 1) as f64 * q).round() as usize])
}
fn middle(points: &[DVec3]) -> Result<DVec2, String> {
    let xy = |i| -> Result<f64, String> {
        Ok((quantile(points.iter().map(|p| p[i]), 0.01)?
            + quantile(points.iter().map(|p| p[i]), 0.99)?)
            / 2.)
    };
    Ok(DVec2::new(xy(0usize)?, xy(1usize)?))
}
fn outline(map: &Extract, id: i64) -> Result<Vec<(f64, f64)>, String> {
    let mut outline = map
        .line(map.way(id).ok_or("tower footprint missing")?)
        .ok_or("incomplete footprint")?;
    if outline.len() < 4 || outline.pop() != outline.first().copied() {
        return Err("tower needs closed footprint".into());
    }
    Ok(outline)
}
struct Measurement {
    centre: DVec2,
    mapped: DVec2,
    radius: f64,
    ground: f64,
    height: f64,
    returns: Vec<DVec3>,
}
fn measure(args: &Args, plan: &Plan, outline: &[(f64, f64)]) -> Result<Measurement, String> {
    let polygon: Vec<_> = outline
        .iter()
        .map(|&(a, b)| {
            plan.of(geodesy::to_ecef(Geodetic::from_degrees(a, b, 0.)))
                .truncate()
        })
        .collect();
    let mapped = polygon.iter().sum::<DVec2>() / polygon.len() as f64;
    let radius = quantile(polygon.iter().map(|p| p.distance(mapped)), 0.5)?;
    // Allow a displaced mapped footprint. Locate the highest
    // roof in a three-radius search window, then measure around its own axis.
    let reach = 3. * radius;
    let points = local_cloud::measured(
        &args.lidar,
        plan,
        [
            mapped.x - reach,
            mapped.y - reach,
            mapped.x + reach,
            mapped.y + reach,
        ],
        &args.geoid18,
        &args.nadcon,
    )?;
    let objects: Vec<_> = points
        .iter()
        .filter(|(c, p)| !matches!(c, 2 | 7 | 9 | 18) && p.truncate().distance(mapped) < reach)
        .map(|(_, p)| *p)
        .collect();
    let peak = quantile(objects.iter().map(|p| p.z), 0.99)?;
    // Isolate the cap and its eaves, including points within one radius below the crest.
    let cap: Vec<_> = objects
        .iter()
        .filter(|p| p.z >= peak - radius.min(3.))
        .copied()
        .collect();
    let centre = middle(&cap)?;
    let ground = quantile(
        points
            .iter()
            .filter(|(c, p)| *c == 2 && p.truncate().distance(centre) <= radius * 1.5)
            .map(|(_, p)| p.z),
        0.5,
    )?;
    let returns: Vec<_> = objects
        .iter()
        .copied()
        .filter(|p| p.truncate().distance(centre) <= radius * 1.3)
        .map(|p| p - centre.extend(ground))
        .collect();
    let height = quantile(returns.iter().map(|p| p.z), 0.995)?;
    Ok(Measurement {
        centre,
        mapped,
        radius,
        ground,
        height,
        returns,
    })
}
impl Measurement {
    // Find the dominant horizontal surface in an elevation band by counting
    // returns in half-metre layers, then measure its median height and radius.
    fn shelf(&self, from: f64, to: f64) -> Result<(f64, f64), String> {
        let mut bins = std::collections::BTreeMap::<i32, Vec<DVec3>>::new();
        for &p in &self.returns {
            if (from * self.height..to * self.height).contains(&p.z) {
                bins.entry((p.z / 0.5).floor() as i32).or_default().push(p);
            }
        }
        let points = bins
            .values()
            .max_by_key(|a| a.len())
            .filter(|a| a.len() >= 3)
            .ok_or("unresolved tower ledge")?;
        Ok((
            quantile(points.iter().map(|p| p.z), 0.5)?,
            quantile(points.iter().map(|p| p.truncate().length()), 0.9)?,
        ))
    }
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(&a.map).map_err(|e| e.to_string())?)?;
    let l = outline(&map, a.lighthouse)?;
    let w = outline(&map, a.tank)?;
    let plan = Plan::at(Geodetic::from_degrees(l[0].0, l[0].1, 0.));
    let lamp = measure(&a, &plan, &l)?;
    let tank = measure(&a, &plan, &w)?;
    let (gallery, gallery_r) = lamp.shelf(0.78, 0.93)?;
    let (lantern_roof, lantern_r) = lamp.shelf(0.93, 1.)?;
    let (rim, walkway_r) = tank.shelf(0.65, 0.84)?;
    let (brace, leg_r) = tank.shelf(0.25, 0.5)?;
    // The lower rim returns include the circular service walkway. The
    // perimeter of the conical roof gives the barrel radius inside it.
    let tank_r = quantile(
        tank.returns
            .iter()
            .filter(|p| p.z > tank.height - 3.)
            .map(|p| p.truncate().length()),
        0.97,
    )?;
    let eaves = quantile(
        tank.returns
            .iter()
            .filter(|p| p.z > rim + 1. && p.truncate().length() > tank_r * 0.85)
            .map(|p| p.z),
        0.5,
    )?;
    let tower = |m: &Measurement,
                 facets: Option<usize>,
                 surfaces: Vec<([f64; 2], [f64; 2], u8)>,
                 struts: Vec<(DVec3, DVec3, f64, f64)>| {
        json!({
            "base":m.centre.extend(m.ground),"mapped_offset_m":m.centre.distance(m.mapped),"height":m.height,"facets":facets,"surfaces":surfaces,"struts":struts
        })
    };
    let post = |n: usize, i: usize, r: f64, z: f64| {
        (DVec2::from_angle(std::f64::consts::TAU * i as f64 / n as f64) * r).extend(z)
    };
    let mut lposts = Vec::new();
    for i in 0..8 {
        lposts.push((
            post(8, i, lantern_r, gallery),
            post(8, i, lantern_r, lantern_roof),
            0.1,
            lantern_r,
        ));
    }
    // US Lighthouse Service, Alcatraz Light Station (1915), colour of tower:
    // white. The current NPS photo shows its pale concrete and dark cap.
    // https://uslhs.org/gr/inventory/light_station_report.php?id=8
    let lantern = tower(
        &lamp,
        Some(8),
        vec![
            ([lamp.radius, 0.], [lantern_r, gallery], material::PALE_MASONRY),
            (
                [lantern_r, gallery],
                [gallery_r, gallery],
                material::PALE_MASONRY,
            ),
            ([gallery_r, gallery], [0., gallery], material::PALE_MASONRY),
            (
                [lantern_r, lantern_roof],
                [0., lamp.height],
                material::ROOFING,
            ),
        ],
        lposts,
    );
    // Six legs and crossed ties are visible in the NPS rehabilitation
    // photographs. Their widths and the orientation are representative.
    let mut legs = Vec::new();
    for i in 0..6 {
        let foot = post(6, i, leg_r, 0.);
        let knee = post(6, i, leg_r, brace);
        let head = post(6, i, tank_r, rim);
        legs.extend([
            (foot, knee, 0.35, leg_r * 2.),
            (knee, head, 0.35, leg_r * 2.),
            (knee, post(6, i + 1, leg_r, brace), 0.2, leg_r / 2.),
        ]);
        for next in [i + 1, i + 5] {
            legs.push((knee, post(6, next, tank_r, rim), 0.12, leg_r / 2.));
        }
    }
    // The hemisphere-like underside is screened from the airborne survey.
    // Infer its depth from the published 250,000 US gallon capacity and
    // the measured cylindrical barrel, assuming a half-ellipsoid underneath.
    let barrel = std::f64::consts::PI * tank_r.powi(2);
    let dish = 1.5 * (a.capacity_gallons * 0.003785411784 / barrel - (eaves - rim));
    if !(0.0..rim).contains(&dish) {
        return Err(format!(
            "tank capacity inconsistent with measured barrel: {dish}"
        ));
    }
    let mut shell = Vec::new();
    for i in 0..4 {
        let point = |j| {
            let a = std::f64::consts::FRAC_PI_2 * j as f64 / 4.;
            [tank_r * a.sin(), rim - dish * a.cos()]
        };
        shell.push((point(i), point(i + 1), material::PAINTED_METAL));
    }
    shell.extend([
        ([tank_r, rim], [walkway_r, rim], material::PAINTED_METAL),
        ([tank_r, rim], [tank_r, eaves], material::PAINTED_METAL),
        ([tank_r, eaves], [0., tank.height], material::PAINTED_METAL),
    ]);
    let credit =
        "2010 Golden Gate lidar, USGS and San Francisco State University via NOAA Digital Coast";
    let data = json!({"name":"Alcatraz lighthouse and water tower","map_credit":map.attribution,"attribution":credit,"plan":plan,"osm_ways":[a.lighthouse,a.tank],"osm_relations":[],"towers":[lantern,tower(&tank,None,shell,legs)]});
    let save =
        |path: &PathBuf, data: &Value| fs::write(path, data.to_string()).map_err(|e| e.to_string());
    save(&a.out, &data)?;
    let focus = lamp
        .centre
        .extend(lamp.ground + (gallery + lantern_roof) / 2.);
    let flash = lights::Flash {
        period: a.period,
        duration: 0.5,
    };
    let light = lights::Set {
        format: lights::FORMAT,
        name: "Alcatraz Light".into(),
        attribution: vec![credit.into(), map.attribution],
        sources: vec![
            "US Coast Guard Light List, Volume VI, LLNR 4315. The measured lantern brackets the focus. The half-second flash duration and DCB-24 vertical beam are representative.".into()
        ],
        lights: vec![lights::Light {
            what: "lighthouse".into(),
            ground: false,
            mount: 0.,
            facing: 0.,
            phase: 0.,
            at: plan.position(focus).to_array(),
            fixture: lights::Fixture::Dcb24 {range_nm: a.range_nm, flash},
        }],
    };
    save(&a.lights, &json!(light))?;
    laps::lap("measure tower sections and lantern");
    Ok(())
}
