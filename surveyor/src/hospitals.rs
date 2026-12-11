//! Select hospital campuses from the regional map and its building footprints.
//! Attach the heliports that the FAA airport file records on each campus.
use building::record::decode_footprints;
use building::shape::{Plane, area, centroid};
use clap::Parser;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    osm: PathBuf,
    #[arg(long)]
    minimum_area: f64,
    #[arg(long)]
    candidates: PathBuf,
    #[arg(long)]
    extensions: PathBuf,
    #[arg(long,num_args=1..)]
    microsoft: Vec<PathBuf>,
    #[arg(long)]
    out: PathBuf,
    /// The heliport plates, `heliports.json`.
    #[arg(long)]
    heliports: PathBuf,
    /// The FAA NASR airport tables: APT_BASE.csv, APT_RWY.csv and APT_RWY_END.csv.
    #[arg(long, num_args = 3, required = true)]
    apt: Vec<PathBuf>,
    #[arg(required = true)]
    blocks: Vec<PathBuf>,
}

const FOOT: f64 = 0.3048;

/// One heliport of `heliports.json`: a Caltrans plate.
#[derive(Deserialize)]
struct Plate {
    faa: String,
    /// The plate's position, NAD 83 degrees.
    position: [f64; 2],
    plate: String,
    revised: String,
    pads: Vec<PlatePad>,
}
#[derive(Deserialize)]
struct PlatePad {
    name: String,
    /// The FAA helipad, `RWY_ID` in APT_RWY_END.csv, which gives its position.
    faa_pad: Option<String>,
    /// The plate's position of this pad, NAD 83 degrees, where the plate gives one.
    position: Option<[f64; 2]>,
    tlof_ft: Option<[f64; 2]>,
    tlof_diameter_ft: Option<f64>,
    d_ft: f64,
    msl_ft: f64,
    agl_ft: f64,
    rooftop: bool,
    perimeter_lights: bool,
    /// The primary approach course, degrees magnetic.
    primary_course: Option<f64>,
}

/// The touchdown and lift-off area: length along the approach and width, or a diameter, m.
#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
enum Tlof {
    Rectangle([f64; 2]),
    Circle(f64),
}

#[derive(Clone, Serialize)]
struct Pad {
    name: String,
    /// The position of the record that selects the outline, degrees.
    record: [f64; 2],
    /// The mapped `aeroway=helipad` outline, or the mapped point.
    outline: Option<Vec<[f64; 2]>>,
    point: Option<[f64; 2]>,
    tlof: Tlof,
    /// The controlling dimension of the design helicopter, m.
    d: f64,
    msl_ft: f64,
    agl_ft: f64,
    rooftop: bool,
    perimeter_lights: bool,
    /// The primary approach course, degrees true.
    course: Option<f64>,
    /// The FAA surface code of the helipad, `SURFACE_TYPE_CODE`: `CONC`, `ASPH`, `MATS`.
    surface: Option<String>,
}

#[derive(Clone, Serialize)]
struct Heliport {
    faa: String,
    name: String,
    /// The FAA reference point, NAD 83 degrees.
    reference: [f64; 2],
    elevation_ft: f64,
    plate: String,
    revised: String,
    pads: Vec<Pad>,
}

#[derive(Clone, Serialize)]
struct Outline {
    source: i64,
    part: bool,
    mapped_height: Option<f32>,
    mapped_levels: Option<f32>,
    parking: bool,
    microsoft_height: Option<f32>,
    kind: u8,
    wall_family: Option<usize>,
    wall_colour: Option<[u8; 3]>,
    roof_family: Option<usize>,
    roof_colour: Option<[u8; 3]>,
    rings: Vec<Vec<[f64; 2]>>,
}

#[derive(Clone, Serialize)]
struct Campus {
    name: String,
    bounds: [f64; 4],
    area_m2: f64,
    buildings: Vec<Outline>,
    heliports: Vec<Heliport>,
}

/// The rows of a NASR table, comma-separated in Latin-1 with a header line.
fn table(path: &PathBuf) -> Result<Vec<HashMap<String, String>>, String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let bytes = fs::read(path).map_err(|e| describe(&e))?;
    let text: String = bytes.iter().map(|&b| b as char).collect();
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(text.as_bytes());
    let headers = reader.headers().map_err(|e| describe(&e))?.clone();
    reader
        .records()
        .map(|row| {
            let row = row.map_err(|e| describe(&e))?;
            Ok(headers.iter().zip(row.iter()).map(|(k, v)| (k.to_string(), v.trim().to_string())).collect())
        })
        .collect()
}

fn number(row: &HashMap<String, String>, column: &str) -> Result<f64, String> {
    let value = row.get(column).ok_or(format!("no column {column}"))?;
    value.parse().map_err(|_| format!("{column} is {value:?}"))
}

/// Ground distance between two positions in degrees, m: a local plane.
fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]) * 111_000.).hypot((a[1] - b[1]) * 111_000. * a[0].to_radians().cos())
}

/// The heliports of the FAA airport file on each campus, with the plates'
/// pads and the mapped pad outlines. A pad needs a record. An open FAA
/// heliport on a campus needs a plate, and each plate needs a heliport.
fn heliports(
    plates: &PathBuf,
    apt: &[PathBuf],
    campuses: &mut [Campus],
    outlines: &[Vec<[f64; 2]>],
    points: &[[f64; 2]],
) -> Result<(), String> {
    #[derive(Deserialize)]
    struct File {
        heliports: Vec<Plate>,
    }
    let named = |name: &str| {
        apt.iter()
            .find(|p| p.file_name().is_some_and(|f| f == name))
            .ok_or(format!("no {name} among --apt"))
    };
    let (apt_base, apt_runways, apt_ends) = (named("APT_BASE.csv")?, named("APT_RWY.csv")?, named("APT_RWY_END.csv")?);
    let file: File = serde_json::from_slice(&fs::read(plates).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", plates.display()))?;
    let base = table(apt_base)?;
    let ends = table(apt_ends)?;
    let runways = table(apt_runways)?;
    let mut used = vec![false; file.heliports.len()];
    let mut taken = vec![false; outlines.len()];
    for campus in campuses.iter_mut() {
        let [s, w, n, e] = campus.bounds;
        // A heliport reference point within 100 m of the campus bounds.
        let margin = 0.001;
        for row in base.iter().filter(|r| {
            r.get("SITE_TYPE_CODE").is_some_and(|t| t == "H") && r.get("ARPT_STATUS").is_some_and(|t| t == "O")
        }) {
            let reference = [number(row, "LAT_DECIMAL")?, number(row, "LONG_DECIMAL")?];
            if !(s - margin..=n + margin).contains(&reference[0]) || !(w - margin..=e + margin).contains(&reference[1]) {
                continue;
            }
            let faa = &row["ARPT_ID"];
            let k = file
                .heliports
                .iter()
                .position(|p| &p.faa == faa)
                .ok_or(format!("FAA heliport {faa} at {} has no plate in heliports.json", campus.name))?;
            used[k] = true;
            let plate = &file.heliports[k];
            // MAG_VARN in degrees, MAG_HEMIS E or W. A heliport without a
            // variation takes that of the nearest FAA facility with one.
            let recorded = |r: &HashMap<String, String>| !r["MAG_VARN"].is_empty() && !r["LAT_DECIMAL"].is_empty();
            let source = if recorded(row) {
                row
            } else {
                base.iter()
                    .filter(|r| recorded(r))
                    .min_by(|a, b| {
                        let at = |r: &HashMap<String, String>| [r["LAT_DECIMAL"].parse().unwrap_or(0.), r["LONG_DECIMAL"].parse().unwrap_or(0.)];
                        distance(at(a), reference).total_cmp(&distance(at(b), reference))
                    })
                    .ok_or("no FAA magnetic variation")?
            };
            let variation = number(source, "MAG_VARN")? * if source["MAG_HEMIS"] == "W" { -1. } else { 1. };
            let mut pads = vec![];
            for p in &plate.pads {
                // The FAA pad position first, then the plate's.
                let mut records = vec![];
                if let Some(id) = &p.faa_pad {
                    let end = ends
                        .iter()
                        .find(|r| r["SITE_NO"] == row["SITE_NO"] && &r["RWY_ID"] == id)
                        .ok_or(format!("{faa}: no FAA helipad {id}"))?;
                    records.push([number(end, "LAT_DECIMAL")?, number(end, "LONG_DECIMAL")?]);
                }
                records.push(p.position.unwrap_or(plate.position));
                // The nearest free mapped outline within 50 m of a record;
                // else the nearest mapped point within 50 m.
                let centre = |ring: &Vec<[f64; 2]>| {
                    let n = ring.len() as f64;
                    ring.iter().fold([0., 0.], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n])
                };
                let mut chosen = None;
                for &record in &records {
                    let nearest = outlines
                        .iter()
                        .enumerate()
                        .filter(|(i, ring)| !taken[*i] && distance(centre(ring), record) < 50.)
                        .min_by(|a, b| distance(centre(a.1), record).total_cmp(&distance(centre(b.1), record)));
                    if let Some((i, _)) = nearest {
                        chosen = Some((record, Some(i), None));
                        break;
                    }
                    let point = points.iter().copied().filter(|q| distance(*q, record) < 50.).min_by(|a, b| distance(*a, record).total_cmp(&distance(*b, record)));
                    if point.is_some() {
                        chosen = Some((record, None, point));
                        break;
                    }
                }
                let (record, outline, point) = chosen.ok_or(format!("{faa} {}: no mapped helipad within 50 m of its records", p.name))?;
                if let Some(i) = outline {
                    taken[i] = true;
                }
                let outline = outline.map(|i| outlines[i].clone());
                let tlof = match (p.tlof_ft, p.tlof_diameter_ft) {
                    (Some([l, w]), None) => Tlof::Rectangle([l * FOOT, w * FOOT]),
                    (None, Some(d)) => Tlof::Circle(d * FOOT),
                    _ => return Err(format!("{faa} {}: give one TLOF shape", p.name)),
                };
                pads.push(Pad {
                    name: p.name.clone(),
                    record,
                    outline,
                    point,
                    tlof,
                    d: p.d_ft * FOOT,
                    msl_ft: p.msl_ft,
                    agl_ft: p.agl_ft,
                    rooftop: p.rooftop,
                    perimeter_lights: p.perimeter_lights,
                    course: p.primary_course.map(|c| (c + variation).rem_euclid(360.)),
                    surface: p.faa_pad.as_ref().and_then(|id| {
                        runways
                            .iter()
                            .find(|r| r["SITE_NO"] == row["SITE_NO"] && &r["RWY_ID"] == id)
                            .map(|r| r["SURFACE_TYPE_CODE"].clone())
                    }),
                });
            }
            campus.heliports.push(Heliport {
                faa: faa.clone(),
                name: row["ARPT_NAME"].clone(),
                reference,
                elevation_ft: number(row, "ELEV")?,
                plate: plate.plate.clone(),
                revised: plate.revised.clone(),
                pads,
            });
        }
    }
    if let Some(k) = used.iter().position(|u| !u) {
        return Err(format!("plate {} matches no FAA heliport on a campus", file.heliports[k].faa));
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let named = map_areas::read_named(&mapfile::Map::open(&args.osm)?, |tags| {
        let mut site = false;
        let mut hospital = false;
        let mut parking = false;
        let mut helipad = false;
        for tag in tags {
            parking |= matches!(tag, ("building", "parking") | ("parking", "multi-storey"));
            site |= tag == ("amenity", "hospital");
            hospital |= matches!(tag, ("building" | "healthcare", "hospital"));
            helipad |= tag == ("aeroway", "helipad");
        }
        if helipad {
            Some(4)
        } else if site {
            Some(1)
        } else if parking {
            Some(3)
        } else if hospital {
            Some(2)
        } else {
            None
        }
    })?;
    let (helipads, named): (Vec<_>, Vec<_>) = named.into_iter().partition(|(_, a)| a.class == 4);
    let helipad_outlines: Vec<Vec<[f64; 2]>> = helipads
        .iter()
        .filter(|(_, a)| a.lines.len() == 1)
        .map(|(_, a)| {
            let ring = &a.lines[0];
            // A closed way repeats its first node.
            ring[..ring.len() - 1].iter().map(|&(lat, lon)| [lat, lon]).collect()
        })
        .collect();
    // Pads mapped as a point.
    let helipad_points: Vec<[f64; 2]> = mapfile::gather(&args.osm, |e, out| {
        let mut take = |lat: f64, lon: f64, helipad: bool| {
            if helipad {
                out.push([lat, lon]);
            }
        };
        let helipad = |(k, v): (&str, &str)| k == "aeroway" && v == "helipad";
        match e {
            osmpbf::Element::Node(n) => take(n.lat(), n.lon(), n.tags().any(helipad)),
            osmpbf::Element::DenseNode(n) => take(n.lat(), n.lon(), n.tags().any(helipad)),
            _ => (),
        }
    })?;
    let (names, areas): (Vec<_>, Vec<_>) = named.into_iter().unzip();
    let pieces = laps::parallel::map(&args.blocks, |_, path| -> Result<Vec<_>, String> {
        let block = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("missing tile name")?;
        let tile: Vec<u32> = block
            .split('_')
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| "invalid tile")?;
        let &[level, x, y] = tile.as_slice() else {
            return Err("invalid tile address".into());
        };
        let tile = terrain::TileId {
            level: level as u8,
            x,
            y,
        };
        let nearby: Vec<_> = areas
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                a.reaches(
                    tile.south(),
                    tile.west(),
                    tile.south() + tile.size(),
                    tile.west() + tile.size(),
                )
            })
            .collect();
        let (parking, nearby): (Vec<_>, Vec<_>) =
            nearby.into_iter().partition(|(_, a)| a.class == 3);
        let mut selected = Vec::new();
        if nearby.is_empty() {
            return Ok(selected);
        }
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        for f in decode_footprints(&bytes)? {
            if f.structure {
                continue;
            }
            let first = f.rings[0][0];
            // Cheap rejection before projecting the whole footprint.
            let extent =
                f.rings[0]
                    .iter()
                    .fold([first[0], first[1], first[0], first[1]], |b, p| {
                        [
                            b[0].min(p[0]),
                            b[1].min(p[1]),
                            b[2].max(p[0]),
                            b[3].max(p[1]),
                        ]
                    });
            if !nearby
                .iter()
                .any(|(_, a)| a.reaches(extent[0], extent[1], extent[2], extent[3]))
            {
                continue;
            }
            let plane = Plane::new(first);
            let rings: Vec<Vec<_>> = f
                .rings
                .iter()
                .map(|r| r.iter().map(|&p| plane.to_plane(p)).collect())
                .collect();
            let centre = plane.from_plane(centroid(&rings));
            for &(index, campus) in &nearby {
                // A concave building can have its centroid outside its own outline.
                let same_outline = campus
                    .bounds
                    .iter()
                    .zip(extent)
                    .all(|(a, b)| (a - b).abs() < 1e-7);
                if same_outline || campus.contains(centre[0], centre[1]) {
                    selected.push((
                        index,
                        area(&rings),
                        Outline {
                            parking: parking.iter().any(|(_, p)| {
                                p.contains(centre[0], centre[1])
                                    || p.bounds
                                        .iter()
                                        .zip(extent)
                                        .all(|(a, b)| (a - b).abs() < 1e-7)
                            }),
                            microsoft_height: None,
                            source: f.source.code(),
                            part: f.part,
                            mapped_height: f.height,
                            mapped_levels: f.levels,
                            kind: f.kind.code(),
                            wall_family: f.style.wall.map(|w| {
                                building::look::Family::ALL
                                    .iter()
                                    .position(|family| *family == w.0)
                                    .unwrap()
                            }),
                            wall_colour: f.style.wall_colour,
                            roof_family: f.style.roof.map(|r| {
                                building::look::RoofFamily::ALL
                                    .iter()
                                    .position(|family| *family == r.0)
                                    .unwrap()
                            }),
                            roof_colour: f.style.roof_colour,
                            rings: f.rings.clone(),
                        },
                    ));
                }
            }
        }
        Ok(selected)
    });
    let mut sites: Vec<_> = areas
        .iter()
        .zip(names)
        .map(|(a, name)| Campus {
            name,
            bounds: a.bounds,
            area_m2: 0.,
            buildings: vec![],
            heliports: vec![],
        })
        .collect();
    for block in pieces {
        for (index, area, outline) in block? {
            if !outline.part {
                sites[index].area_m2 += area;
            }
            sites[index].buildings.push(outline);
        }
    }
    // Group mapped pieces of one named institution within a kilometre.
    // Distinct branches of the same organisation keep their own entry.
    let mut grouped = Vec::<Campus>::new();
    for site in sites
        .iter()
        .filter(|s| !s.name.is_empty() && !s.buildings.is_empty())
    {
        let centre = |s: &Campus| {
            [
                (s.bounds[0] + s.bounds[2]) * 0.5,
                (s.bounds[1] + s.bounds[3]) * 0.5,
            ]
        };
        let previous = grouped.iter_mut().find(|g| {
            let a = centre(g);
            let b = centre(site);
            g.name.eq_ignore_ascii_case(&site.name)
                && ((a[0] - b[0]) * 111_000.)
                    .hypot((a[1] - b[1]) * 111_000. * a[0].to_radians().cos())
                    < 1_000.
        });
        if let Some(g) = previous {
            for f in &site.buildings {
                if !g.buildings.iter().any(|p| p.source == f.source) {
                    if !f.part {
                        let plane = Plane::new(f.rings[0][0]);
                        g.area_m2 += area(
                            &f.rings
                                .iter()
                                .map(|r| r.iter().map(|&p| plane.to_plane(p)).collect())
                                .collect::<Vec<_>>(),
                        );
                    }
                    g.buildings.push(f.clone());
                }
            }
            for j in 0..2 {
                g.bounds[j] = g.bounds[j].min(site.bounds[j]);
                g.bounds[j + 2] = g.bounds[j + 2].max(site.bounds[j + 2]);
            }
        } else {
            grouped.push(site.clone());
        }
    }
    grouped.retain(|s| {
        s.area_m2 >= 5_000.
            || s.buildings.iter().any(|f| {
                f.mapped_height.is_some_and(|h| h >= 24.)
                    || f.mapped_levels.is_some_and(|l| l >= 7.)
            })
    });
    grouped.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then(a.bounds[0].total_cmp(&b.bounds[0]))
    });
    fs::write(args.candidates, serde_json::to_vec(&grouped)?)?;
    // The existing tile procurement covers the original area cohort. Keep the
    // wider discovery output available for the next coverage decision.
    sites = sites
        .into_iter()
        .zip(&areas)
        .filter(|(_, a)| a.class == 1)
        .map(|(s, _)| s)
        .collect();
    sites.retain(|s| s.area_m2 >= args.minimum_area);
    sites.sort_by(|a, b| {
        a.bounds[0]
            .total_cmp(&b.bounds[0])
            .then(a.bounds[1].total_cmp(&b.bounds[1]))
    });
    let extensions: Vec<String> = serde_json::from_slice(&fs::read(args.extensions)?)?;
    for name in extensions {
        if !sites.iter().any(|s| s.name == name) {
            let mut found = grouped.iter().filter(|s| s.name == name);
            let site = found
                .next()
                .ok_or_else(|| format!("missing hospital {name}"))?;
            if found.next().is_some() {
                return Err(format!("ambiguous hospital {name}").into());
            }
            sites.push(site.clone());
        }
    }
    // Match one Microsoft outline and height to one whole mapped building.
    // Use the same centroid and factor-of-two area test as the regional survey.
    let matches = laps::parallel::map(&args.microsoft, |_, path| -> Result<Vec<_>, String> {
        let block = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("missing block")?;
        let coords = block
            .split('_')
            .map(str::parse::<u32>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "bad block")?;
        let [level, x, y] = coords[..] else {
            return Err("bad block".into());
        };
        let tile = terrain::TileId {
            level: level as u8,
            x,
            y,
        };
        let local: Vec<_> = sites
            .iter()
            .filter(|s| {
                s.bounds[0] <= tile.south() + tile.size()
                    && s.bounds[2] >= tile.south()
                    && s.bounds[1] <= tile.west() + tile.size()
                    && s.bounds[3] >= tile.west()
            })
            .collect();
        let mut hits = vec![];
        if local.is_empty() {
            return Ok(hits);
        }
        for m in decode_footprints(&fs::read(path).map_err(|e| e.to_string())?)? {
            let Some(h) = m.height.filter(|h| *h > 0.) else {
                continue;
            };
            let [lat, lon] = m.rings[0][0];
            for site in &local {
                let [s, w, n, e] = site.bounds;
                if lat < s - 0.001 || lat > n + 0.001 || lon < w - 0.001 || lon > e + 0.001 {
                    continue;
                }
                let plane = Plane::new([lat, lon]);
                let project = |rings: &Vec<Vec<[f64; 2]>>| {
                    rings
                        .iter()
                        .map(|r| r.iter().map(|&p| plane.to_plane(p)).collect())
                        .collect::<Vec<_>>()
                };
                let mr = project(&m.rings);
                let centre = plane.from_plane(centroid(&mr));
                let ma = area(&mr);
                for f in site
                    .buildings
                    .iter()
                    .filter(|f| !f.part && building::shape::contains(&f.rings, centre))
                {
                    let ratio = ma / area(&project(&f.rings));
                    if (0.5..=2.).contains(&ratio) {
                        hits.push((f.source, ma, h));
                    }
                }
            }
        }
        Ok(hits)
    });
    let mut heights = std::collections::BTreeMap::<i64, (f64, f32)>::new();
    for block in matches {
        for (id, a, h) in block? {
            let v = heights.entry(id).or_insert((0., 0.));
            if a > v.0 {
                *v = (a, h);
            }
        }
    }
    for site in &mut sites {
        for f in &mut site.buildings {
            f.microsoft_height = heights.get(&f.source).map(|h| h.1);
        }
        site.buildings.sort_by_key(|f| f.source);
    }
    heliports(&args.heliports, &args.apt, &mut sites, &helipad_outlines, &helipad_points)?;
    eprintln!(
        "{} hospital campuses qualify; {} have heliports",
        sites.len(),
        sites.iter().filter(|s| !s.heliports.is_empty()).count()
    );
    fs::write(args.out, serde_json::to_vec(&sites)?)?;
    Ok(())
}
