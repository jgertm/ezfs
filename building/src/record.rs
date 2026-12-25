//! The files the build's steps hand each other: footprints as read from
//! a source (`Footprint`, `*.footprints`) and buildings with their
//! heights settled (`Building`, `*.buildings`). Not for the page.
//!
//! Little-endian. A file is its magic (`FPT2` or `BLG2`), a count as
//! u32, then each record. Corners are latitude and longitude in units
//! of 10⁻⁷ degree as i32, OpenStreetMap's own precision (a centimetre).
//! A ring is its count of corners, u32, then the corners. A record:
//!
//! | Bytes | Footprint | Building |
//! |---|---|---|
//! | 8 | source, `Source::code` | the same |
//! | 1, 1 | kind (the top bit: a `building:part`; the next: a structure), roof | kind (top bit: eligible for a commercial profile), roof |
//! | 4 × 4 | height, levels, roof height, roof levels: f32, NaN where not known | base, height, rise as f32 after base as f64: 8 + 4 + 4; basis u8 |
//! | 1 | how many rings | the same |
//! | 3 to 9 | what the map says it is made of (`look::Style`): `building:material`'s family and `roof:material`'s, each its index plus one or 0; a byte with a bit for each colour given, wall then roof; each colour given, sRGB, 3 bytes | the same |

use crate::{Basis, Building, Kind, Roof, Source};

/// A footprint as a source has it, before its height is settled.
#[derive(Clone, Debug, PartialEq)]
pub struct Footprint {
    pub source: Source,
    pub kind: Kind,
    pub roof: Roof,
    /// Explicit shape, including unsupported shapes drawn flat. Old FPT2 records
    /// are conservatively treated as explicit; bit 7 of the roof byte means absent.
    pub roof_known: bool,
    /// As in `Building::rings`.
    pub rings: Vec<Vec<[f64; 2]>>,
    /// `height`, m (Microsoft's estimate, for theirs).
    pub height: Option<f32>,
    /// `building:levels`.
    pub levels: Option<f32>,
    /// `roof:height`, m.
    pub roof_height: Option<f32>,
    /// `roof:levels`.
    pub roof_levels: Option<f32>,
    /// A `building:part`: a piece of a building with a height of its
    /// own (OpenStreetMap's Simple 3D Buildings). Its outline is drawn
    /// only where it and the others leave it open (`surveyor`,
    /// `remainder`).
    pub part: bool,
    /// A structure that is not a building, a tower or a mast: left out,
    /// and any part in it with it.
    pub structure: bool,
    /// What the map says it is made of.
    pub style: crate::look::Style,
}

const SCALE: f64 = 1e7;

struct Writer(Vec<u8>);

impl Writer {
    fn style(&mut self, s: &crate::look::Style) {
        use crate::look::{Family, RoofFamily};
        self.0.push(s.wall.map_or(0, |w| Family::ALL.iter().position(|&f| f == w.0).unwrap() as u8 + 1));
        self.0.push(s.roof.map_or(0, |r| RoofFamily::ALL.iter().position(|&f| f == r.0).unwrap() as u8 + 1));
        self.0.push(u8::from(s.wall_colour.is_some()) | u8::from(s.roof_colour.is_some()) << 1);
        for c in [s.wall_colour, s.roof_colour].into_iter().flatten() {
            self.0.extend(c);
        }
    }
    fn f32(&mut self, v: f32) {
        self.0.extend(v.to_le_bytes());
    }
    fn maybe(&mut self, v: Option<f32>) {
        self.f32(v.unwrap_or(f32::NAN));
    }
    fn rings(&mut self, rings: &[Vec<[f64; 2]>]) {
        self.0.push(rings.len() as u8);
        for ring in rings {
            self.0.extend((ring.len() as u32).to_le_bytes());
            for p in ring {
                self.0.extend(((p[0] * SCALE).round() as i32).to_le_bytes());
                self.0.extend(((p[1] * SCALE).round() as i32).to_le_bytes());
            }
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn style(&mut self) -> Result<crate::look::Style, String> {
        use crate::look::{Family, RoofFamily, RoofTag, WallTag};
        let wall = match self.u8()? {
            0 => None,
            n => Some(WallTag(*Family::ALL.get(n as usize - 1).ok_or(format!("no wall family {n}"))?)),
        };
        let roof = match self.u8()? {
            0 => None,
            n => Some(RoofTag(*RoofFamily::ALL.get(n as usize - 1).ok_or(format!("no roof family {n}"))?)),
        };
        let given = self.u8()?;
        let wall_colour = if given & 1 != 0 { Some(self.take::<3>()?) } else { None };
        let roof_colour = if given & 2 != 0 { Some(self.take::<3>()?) } else { None };
        Ok(crate::look::Style { wall, roof, wall_colour, roof_colour })
    }
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let b = self.bytes.get(self.at..self.at + N).ok_or("the file ends early")?;
        self.at += N;
        Ok(b.try_into().unwrap())
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take::<1>()?[0])
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take()?))
    }
    fn maybe(&mut self) -> Result<Option<f32>, String> {
        Ok(Some(self.f32()?).filter(|v| !v.is_nan()))
    }
    fn rings(&mut self) -> Result<Vec<Vec<[f64; 2]>>, String> {
        (0..self.u8()?)
            .map(|_| {
                (0..self.u32()?)
                    .map(|_| {
                        let lat = i32::from_le_bytes(self.take()?) as f64 / SCALE;
                        let lon = i32::from_le_bytes(self.take()?) as f64 / SCALE;
                        Ok([lat, lon])
                    })
                    .collect()
            })
            .collect()
    }
}

fn header<'a>(magic: &[u8; 4], bytes: &'a [u8]) -> Result<(usize, Reader<'a>), String> {
    if bytes.len() < 8 || &bytes[..4] != magic {
        return Err(format!("not a file of {}", String::from_utf8_lossy(magic)));
    }
    let count = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    Ok((count, Reader { bytes, at: 8 }))
}

pub fn encode_footprints(footprints: &[Footprint]) -> Vec<u8> {
    let mut w = Writer(b"FPT2".to_vec());
    w.0.extend((footprints.len() as u32).to_le_bytes());
    for f in footprints {
        w.0.extend(f.source.code().to_le_bytes());
        w.0.push(f.kind.code() | if f.part { 0x80 } else { 0 } | if f.structure { 0x40 } else { 0 });
        w.0.push(f.roof.code() | if f.roof_known { 0 } else { 0x80 });
        w.maybe(f.height);
        w.maybe(f.levels);
        w.maybe(f.roof_height);
        w.maybe(f.roof_levels);
        w.rings(&f.rings);
        w.style(&f.style);
    }
    w.0
}

pub fn decode_footprints(bytes: &[u8]) -> Result<Vec<Footprint>, String> {
    let (count, mut r) = header(b"FPT2", bytes)?;
    (0..count)
        .map(|_| {
            let source = Source::from_code(i64::from_le_bytes(r.take()?));
            let kind = r.u8()?;
            let roof = r.u8()?;
            Ok(Footprint {
                source,
                kind: Kind::from_code(kind & 0x3f)?,
                part: kind & 0x80 != 0,
                structure: kind & 0x40 != 0,
                roof: Roof::from_code(roof & 0x7f)?,
                roof_known: roof & 0x80 == 0,
                height: r.maybe()?,
                levels: r.maybe()?,
                roof_height: r.maybe()?,
                roof_levels: r.maybe()?,
                rings: r.rings()?,
                style: r.style()?,
            })
        })
        .collect()
}

pub fn encode_buildings(buildings: &[Building]) -> Vec<u8> {
    let mut w = Writer(b"BLG2".to_vec());
    w.0.extend((buildings.len() as u32).to_le_bytes());
    for b in buildings {
        w.0.extend(b.source.code().to_le_bytes());
        w.0.push(b.kind.code() | (u8::from(b.commercial) << 7));
        w.0.push(b.roof.code());
        w.0.extend(b.base.to_le_bytes());
        w.f32(b.height as f32);
        w.f32(b.rise as f32);
        w.0.push(b.basis.code());
        w.rings(&b.rings);
        w.style(&b.style);
    }
    w.0
}

pub fn decode_buildings(bytes: &[u8]) -> Result<Vec<Building>, String> {
    let (count, mut r) = header(b"BLG2", bytes)?;
    (0..count)
        .map(|_| {
            let source = Source::from_code(i64::from_le_bytes(r.take()?));
            let flags = r.u8()?;
            let kind = Kind::from_code(flags & 0x7f)?;
            let roof = Roof::from_code(r.u8()?)?;
            let base = f64::from_le_bytes(r.take()?);
            let height = r.f32()? as f64;
            let rise = r.f32()? as f64;
            let basis = Basis::from_code(r.u8()?)?;
            let rings = r.rings()?;
            Ok(Building { source, kind, roof, rings, base, height, rise, basis, commercial: flags & 0x80 != 0, style: r.style()? })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip() {
        let rings = vec![vec![[37.7897, -122.3972], [37.79, -122.3972], [37.79, -122.397]]];
        let f = Footprint { source: Source::Way(431972186), kind: Kind::Commercial, roof: Roof::Flat, roof_known: true, rings: rings.clone(), height: Some(326.0), levels: None, roof_height: None, roof_levels: Some(2.0), part: true, structure: false, style: crate::look::Style { wall: Some(crate::look::WallTag(crate::look::Family::Glass)), roof: None, wall_colour: Some([10, 20, 30]), roof_colour: None } };
        assert_eq!(decode_footprints(&encode_footprints(&[f.clone()])).unwrap(), vec![f]);
        let b = Building { source: Source::Microsoft(3, 77), kind: Kind::House, roof: Roof::Gabled, rings, base: -31.25, height: 5.5, rise: 2.0, basis: Basis::Microsoft, commercial: false, style: crate::look::Style { roof: Some(crate::look::RoofTag(crate::look::RoofFamily::Tile)), roof_colour: Some([200, 80, 60]), ..Default::default() } };
        let office = Building { source: Source::Way(1), kind: Kind::Commercial, roof: Roof::Flat, basis: Basis::Map, commercial: true, style: Default::default(), ..b.clone() };
        let buildings = vec![b, office];
        assert_eq!(decode_buildings(&encode_buildings(&buildings)).unwrap(), buildings);
        assert_eq!(Source::from_code(Source::Relation(-5).code()), Source::Relation(-5));
    }
}
