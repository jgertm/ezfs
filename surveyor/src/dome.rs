//! Fit a skyline radome to its mapped outline and the simulator's ground.
use clap::Parser;
use geodesy::Geodetic;
use glam::DVec2;
use landmark::{osm::Extract, plan::Plan};
use landmark_ground::Ground;
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    way: i64,
    #[arg(long)]
    name: String,
    #[arg(long)]
    type_diameter: f64,
    #[arg(long)]
    type_shell_height: f64,
    #[arg(long)]
    pedestal_fraction: f64,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    leaf_level: u8,
    #[arg(required = true)]
    terrain: Vec<PathBuf>,
}

fn main() -> Result<(), String> {
    let a = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(a.map).map_err(|e| e.to_string())?)?;
    let mut outline = map
        .way(a.way)
        .and_then(|way| map.line(way))
        .ok_or("missing dome outline")?;
    if outline.len() < 4 || outline.first() != outline.last() {
        return Err("expected closed dome outline".into());
    }
    outline.pop();
    let mean = outline
        .iter()
        .map(|&(lat, lon)| DVec2::new(lat, lon))
        .sum::<DVec2>()
        / outline.len() as f64;
    let plan = Plan::at(Geodetic::from_degrees(mean.x, mean.y, 0.));
    let points: Vec<_> = outline
        .iter()
        .map(|&(lat, lon)| {
            plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.)))
                .truncate()
        })
        .collect();
    let min = points
        .iter()
        .copied()
        .fold(DVec2::splat(f64::INFINITY), DVec2::min);
    let max = points
        .iter()
        .copied()
        .fold(DVec2::splat(f64::NEG_INFINITY), DVec2::max);
    let centre = (max + min) * 0.5;
    let diameter =
        points.iter().map(|p| p.distance(centre) * 2.).sum::<f64>() / points.len() as f64;
    let g = geodesy::from_ecef(plan.position(centre.extend(0.)));
    let terrain = Ground::new(&a.terrain, a.leaf_level)?;
    let height = terrain
        .height(g.lat.to_degrees(), g.lon.to_degrees())
        .ok_or("dome outside terrain")?;
    let ground = plan.of(geodesy::to_ecef(Geodetic { height, ..g }));
    let shell = diameter * a.type_shell_height / a.type_diameter;
    let pedestal = diameter * a.pedestal_fraction;
    let data = serde_json::json!({"name":a.name,"plan":plan,"ground":ground,"osm_ways":[a.way],"osm_relations":[],
        "dimensions":{"diameter":diameter,"shell_height":shell,"pedestal_height":pedestal},
        "published_type_m":{"diameter":a.type_diameter,"shell_height":a.type_shell_height},
        "assumed_pedestal_to_diameter":a.pedestal_fraction,
        "attribution":[map.attribution,"Base on regional 3DEP terrain. Exterior diameter from the mapped outline; spherical section scaled from the S57-73 type in Canada W8485-226456/A Annex B. Pedestal proportion estimated from the public landscape photograph. Regional FAA obstruction lights retain their listed positions."]});
    fs::write(
        a.out,
        serde_json::to_vec_pretty(&data).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
