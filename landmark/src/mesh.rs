//! A landmark's shape at one level of detail, as the page downloads it:
//! `<name>.<level>.lmk`, written by `modeller` and read here, by the
//! page and by the tests.
//!
//! # Sweeps
//!
//! A landmark made by a generator is made of prisms: a deck is its
//! cross-section carried along the bridge, a column a circle carried
//! up, a barrier a trapezium carried along the deck. The file keeps
//! them as that, not as triangles:
//!
//! - A **template** is a cross-section: vertices in a plane, each with
//!   a normal, a material, how much of the sky it sees and a texture
//!   coordinate across, and the edges between them.
//! - A **ring** is a place for a cross-section: a point (`anchor`), two
//!   unit vectors across the plane (`right`, `up`) and how far the
//!   cross-section reaches along each (`half`). A template's vertex at
//!   `(u, v)`, each from -1 to 1, is at
//!   `anchor + u half[0] right + v half[1] up`.
//! - A **sweep** is a template and a list of rings. Each edge of the
//!   template makes two triangles between each ring and the next. A
//!   ring with `half` of zero is a point, and closes an end as a fan.
//!   A sweep whose cross-section changes along it (a deck whose
//!   crossfall does) carries each ring's own `(u, v)` for every vertex.
//!
//! This is a fraction of the size of the triangles, since a ring is 33
//! bytes and stands for every vertex of the cross-section there. It
//! also gives the page what it needs to draw thin things: see below.
//!
//! # Axes and units
//!
//! Positions are metres relative to `origin`, a point of the landmark
//! in WGS 84's earth-centred axes (ECEF, as everywhere; `geodesy`),
//! in 32-bit floats: good to a tenth of a millimetre a kilometre from
//! the origin. A ring's third axis, the way its sweep goes, is
//! `up × right`. A normal is given by its parts along `right`, `up`
//! and that axis.
//!
//! # Texture coordinates
//!
//! Every vertex has two, in metres: `along`, the same for a whole ring
//! (for a deck the station, `landmark::bridge`; for a column the height
//! above its foot), and `across`, of the template's vertex (for a deck's
//! surface the offset to the right of its axis). They are what the
//! shared materials are laid out by (`render/shaders/materials.wgsl`):
//! lane lines are drawn at their offsets and stations. `lines` lists
//! the lines painted on the surfaces of material `ROAD`.
//!
//! # Light
//!
//! A vertex's `light` is how much of the sky it sees. The generator
//! gives a first estimate from the shape it makes, the template's
//! vertex's times the ring's; the build then bakes it from the level's
//! own triangles (`occlusion`) into each ring's `sky`, one for each of
//! the template's vertices, which replaces it.
//!
//! # Drawing thin things
//!
//! A ring's `right`, `up`, `half` and its sweep's `reach` say how thick
//! the part is there. When that comes to less than a pixel, the page
//! draws the part a pixel thick and as much fainter (`landmark.wgsl`).
//! `reach` is half the part's length along its axis, m. A face of a solid
//! is not a thin thing: `landmark/levels/faces.rs` gives it the size of
//! the solid, so that no strip of a wall fades.
//!
//! # The file
//!
//! Little-endian.
//!
//! | Bytes | What |
//! |---|---|
//! | 4 | `LMK1` |
//! | 4 | the length of the rest once inflated, u32 |
//! | rest | raw DEFLATE (RFC 1951) of the body |
//!
//! The body:
//!
//! | Bytes | What |
//! |---|---|
//! | 24 | `origin`, 3 × f64 |
//! | 4 | `tolerance`, f32: how far the shape may be from the finest level's, m |
//! | 2, 2, 4 | the numbers of lines, templates and sweeps: u16, u16, u32 |
//! | 21 each | lines: `offset`, `half_width`, `cycle`, `stripe`, `phase` as f32, `color` u8 |
//! | | templates: the numbers of vertices and edges, u16 each; then |
//! | 13 each | vertices: `u`, `v` as i16 / 32767; the normal's three parts as i8 / 127; `material` u8; `light` u8 / 255; `across` f32 |
//! | 4 each | edges: two vertices, u16 each |
//! | | sweeps: `template` u16, `kind` u8 (1: `shaped`, 2: `seen`, or both), `reach` f32, the number of rings u32; then |
//! | 33 each | rings: `anchor` 3 × f32; `right` and `up`, each a unit vector as two i16 (`octahedral`); `half` 2 × f32; `along` f32; `light` u8 / 255 |
//! | 4 a vertex | if `shaped`, after each ring: `u`, `v` as i16 / 32767 for each vertex of the template |
//! | 1 a vertex | if `seen`, after that: `sky` u8 / 255 for each vertex of the template |
//!
//! A placed level begins `LMK2`. Its eight-byte envelope is the same.
//! Its inflated body starts with the number of placements (u32, at least
//! one), followed by 40 bytes per placement: translation (three f32 metres
//! relative to the common ECEF origin), unit rotation quaternion (xyzw,
//! four f32), and positive scale along each prototype axis (three f32).
//! The remaining bytes are exactly one LMK1 body. The vertex goes through
//! scale, rotation and translation, in that order. The index bounds contain
//! all copies. LMK1 continues to mean one untransformed mesh.
//!
//! A placed level with `Faces` begins `LMK3`: between the placements and the
//! LMK1 body it has
//!
//! | Bytes | What |
//! |---|---|
//! | 24 | the box of the vertices: its low and its high corner, 6 × f32 |
//! | 4, 4, 4 | the numbers of sections, vertices and triangles, u32 each |
//! | 28 each | sections: `right` and `up`, 3 × f32 each; `reach` f32 |
//! | 24 a vertex | each of these for all the vertices in turn, the low bytes before the high ones: the place in the box, 3 × u16; the place from the middle of its section, 2 × i16 / 32767; the normal, 2 × i16 (`octahedral`); the section, u16; then `material` u8, `light` u8 / 255, `along` and `across` f32 |
//! | 12 a triangle | its vertices, 3 × u32, each less the one before it, the low bytes first |
//!
//! What `Model`
//! holds is what the file holds: `decode(encode(m))` is `m` as the
//! file's numbers round it, and `Model::rounded` is that without the
//! bytes.

use glam::{DVec3, Vec3};

/// How far below the ground or water beside it everything that stands
/// on the ground goes, m: a bridge's columns, footings and abutments, an
/// airport's walls and poles. The ground the page draws under a
/// landmark is a terrain tile of whatever level the distance asks for,
/// and its height differs between levels by what the coarser one
/// smooths away: decimetres on a causeway from 10 m samples, a few
/// metres from 80 m samples, by which time a metre is a twentieth of a
/// pixel. `//assets/landmarks:dumbarton_model_test` holds every level
/// of the built terrain to it.
pub const EMBED: f64 = 4.0;

pub const MAGIC: [u8; 4] = *b"LMK1";

/// The materials of the shared library, `render/shaders/materials.wgsl`:
/// a vertex's `material`.
pub mod material {
    /// A road's surface: asphalt, with the lines of `Model::lines`
    /// painted where the texture coordinates put them.
    pub const ROAD: u8 = 0;
    pub const CONCRETE: u8 = 1;
    /// Steel under paint, as girders are.
    pub const PAINTED_STEEL: u8 = 2;
    /// Galvanized steel: poles, railings.
    pub const GALVANIZED_STEEL: u8 = 3;
    /// Graded earth and gravel, and a railway's crushed stone: the
    /// roads' (`road::class::Surface`), which no mesh is made of yet.
    pub const GRAVEL: u8 = 4;
    pub const BALLAST: u8 = 5;
    /// Sheet metal under paint: a hangar's walls and roof.
    pub const PAINTED_METAL: u8 = 6;
    /// A roof's membrane or felt, weathered.
    pub const ROOFING: u8 = 7;
    /// The orange fabric of a wind cone.
    pub const WINDSOCK: u8 = 8;
    /// Earth under grass: an embankment's sides.
    pub const FILL: u8 = 9;
    /// Exclusive upper bound of a landmark material byte. The first 19 IDs
    /// are the original surfaces; IDs from 19 index FINISHES in materials.wgsl.
    /// A generator can assign a reserved row without changing this crate or
    /// either wire layout. IDs at and above COUNT are outside this format
    /// (the regional building draw uses 200).
    pub const COUNT: u8 = LAWN + 1;
    /// Quarry-faced buff sandstone of Stanford University, and the same
    /// stone with windows and with painted arches (`landmark/stanford`).
    pub const QUAD_STONE: u8 = AIRLINER_TEAL + 1;
    pub const QUAD_WINDOWS: u8 = AIRLINER_TEAL + 2;
    pub const QUAD_ARCADE: u8 = AIRLINER_TEAL + 3;
    pub const QUAD_TILE: u8 = AIRLINER_TEAL + 4;
    pub const QUAD_PAVING: u8 = AIRLINER_TEAL + 5;
    /// Shrubs and mulch in the round beds of the inner court.
    pub const QUAD_BED: u8 = AIRLINER_TEAL + 6;
    /// Tall arched windows of stained glass, and the fields of the church's mosaic.
    pub const CHURCH_WINDOWS: u8 = AIRLINER_TEAL + 7;
    pub const MOSAIC_GOLD: u8 = AIRLINER_TEAL + 8;
    pub const MOSAIC_FIGURES: u8 = AIRLINER_TEAL + 9;
    pub const MOSAIC_LEAVES: u8 = AIRLINER_TEAL + 10;
    pub const MOSAIC_BLUE: u8 = AIRLINER_TEAL + 11;
    pub const MOSAIC_RED: u8 = AIRLINER_TEAL + 12;
    pub const MOSAIC_WHITE: u8 = AIRLINER_TEAL + 13;
    /// The buff concrete of Hoover Tower: plain, floodlit, with the arched
    /// openings of its top, and with the slits of its shaft.
    pub const TOWER_CONCRETE: u8 = AIRLINER_TEAL + 14;
    pub const TOWER_FLOODLIT: u8 = AIRLINER_TEAL + 15;
    pub const TOWER_OPENINGS: u8 = AIRLINER_TEAL + 16;
    pub const TOWER_SLITS: u8 = AIRLINER_TEAL + 17;
    /// The glossy paints of parked airliners, and the belt of a cabin's
    /// windows, dark or lit (`landmark/airliners`): one window for each
    /// unit along the sweep.
    pub const AIRLINER_WHITE: u8 = TERMINAL_WALL + 1;
    pub const AIRLINER_GREY: u8 = TERMINAL_WALL + 2;
    pub const AIRLINER_CABIN: u8 = TERMINAL_WALL + 3;
    pub const AIRLINER_CABIN_LIT: u8 = TERMINAL_WALL + 4;
    pub const AIRLINER_NAVY: u8 = TERMINAL_WALL + 5;
    pub const AIRLINER_RED: u8 = TERMINAL_WALL + 6;
    pub const AIRLINER_TEAL: u8 = TERMINAL_WALL + 7;
    /// A cabin whose windows are far apart, dark and, one after it, lit; the
    /// bare metal of a leading edge (`landmark/parked`).
    pub const REGIONAL_CABIN: u8 = TOWER_SLITS + 1;
    pub const AIRCRAFT_METAL: u8 = TOWER_SLITS + 3;
    /// Buff stucco of Stanford University, plain, with windows and with
    /// painted arches, and the limestone of its engineering buildings
    /// (`landmark/stanford`).
    pub const CAMPUS_STUCCO: u8 = AIRCRAFT_METAL + 1;
    pub const STUCCO_WINDOWS: u8 = AIRCRAFT_METAL + 2;
    pub const STUCCO_ARCADE: u8 = AIRCRAFT_METAL + 3;
    pub const LIMESTONE: u8 = AIRCRAFT_METAL + 4;
    pub const LIMESTONE_WINDOWS: u8 = AIRCRAFT_METAL + 5;
    /// Watered lawn in a court.
    pub const LAWN: u8 = AIRCRAFT_METAL + 6;
    /// An airport terminal's wall: closed below the texture's zero, its
    /// first storey a hall lit all night, offices above.
    pub const TERMINAL_WALL: u8 = FLIGHT_DECK + 1;
    pub const HAZE_GREY: u8 = ROSE_GRANITE + 1;
    pub const FLIGHT_DECK: u8 = HAZE_GREY + 1;
    pub const ROSE_GRANITE: u8 = OFFICE_CURTAIN + 1;
    pub const OFFICE_CURTAIN: u8 = OFFICE_STONE + 1;
    pub const BRONZE_BAYS: u8 = CAMPUS_CURTAIN + 1;
    pub const PRECAST_BAYS: u8 = CAMPUS_CURTAIN + 2;
    pub const OFFICE_GRID: u8 = CAMPUS_CURTAIN + 3;
    pub const OFFICE_LAGOON: u8 = CAMPUS_CURTAIN + 4;
    pub const OFFICE_STONE: u8 = CAMPUS_CURTAIN + 5;
    /// Staggered photovoltaic shingles on the Google canopies.
    pub const DRAGONSCALE: u8 = HOSPITAL_FRAME + 1;
    /// Glazed offices with the overnight lighting schedule.
    pub const CAMPUS_CURTAIN: u8 = DRAGONSCALE + 1;
    /// Hospital walls: CURTAIN_WALL, WING_WINDOWS and OFFICE_STRIP with
    /// the windows lit as a hospital's at night (`HOSPITAL_LIT`, landmark.wgsl).
    pub const HOSPITAL_CURTAIN: u8 = MARKING_YELLOW + 1;
    pub const HOSPITAL_CASEMENT: u8 = MARKING_YELLOW + 2;
    pub const HOSPITAL_FRAME: u8 = MARKING_YELLOW + 3;
    /// Airfield marking paint after the regional roofs: P-620 white, red
    /// and yellow (a heliport's TLOF marking).
    pub const MARKING_WHITE: u8 = REGIONAL_ROOF + 12;
    pub const MARKING_RED: u8 = MARKING_WHITE + 1;
    pub const MARKING_YELLOW: u8 = MARKING_WHITE + 2;
    /// First of the twelve ordinary building roof finishes, in building::look::ROOFS order.
    pub const REGIONAL_ROOF: u8 = 103;
    pub const CIVIC_COPPER: u8 = 102;
    pub const CIVIC_ARCH: u8 = 99;
    pub const CIVIC_GRANITE: u8 = 100;
    pub const CIVIC_CASEMENT: u8 = 101;
    /// Pale ribbed roof sheets, used as siding.
    pub const PALE_ROOF_SHEETS: u8 = 58;
    /// A tunnel lamp's lit face, as bright by day as by night
    /// (`landmark/tunnel`).
    pub const TUNNEL_LAMP: u8 = 96;
    /// Concrete inside a tunnel, lit by the tunnel's lamps.
    pub const TUNNEL_CONCRETE: u8 = 97;
    /// A painted bay inside a tunnel, lit by the tunnel's lamps.
    pub const TUNNEL_BAY: u8 = 98;
    /// Architectural facade textures count storeys and bays from their survey.
    pub const CURTAIN_WALL: u8 = 29;
    pub const QUARTZ_WINDOWS: u8 = 30;
    pub const WHITE_QUARTZ: u8 = 31;
    pub const BUFF_STUCCO: u8 = 32;
    pub const CLAY_TILE: u8 = 33;
    pub const COLUSA_STONE: u8 = 34;
    pub const ARCADE_GLASS: u8 = 35;
    pub const TAPESTRY_BRICK: u8 = 36;
    pub const HALL_WINDOWS: u8 = 37;
    pub const WING_WINDOWS: u8 = 38;
    pub const OFFICE_STRIP: u8 = 39;
    pub const OFFICE_PANE: u8 = 40;
    pub const METAL_ROOF: u8 = 41;
    pub const LIGHT_MEMBRANE: u8 = 43;
    pub const ARENA_CLADDING: u8 = 44;
    pub const BENCH_SEATING: u8 = 45;
    pub const CANOPY_METAL: u8 = 46;
    pub const ARENA_GLASS: u8 = 47;
    pub const BALLPARK_BRICK: u8 = 48;
    pub const FORMED_CONCRETE: u8 = 49;
    pub const CAMPUS_GLASS: u8 = 50;
    pub const THEATER_GLASS: u8 = 51;
    pub const WEATHERED_COPPER: u8 = 28;
    pub const SKY_BLUE_ROOF: u8 = 26;
    pub const GOLD_FINISH: u8 = 27;
    /// Temple spire gold leaf and blue mosaic under architectural lighting.
    pub const TEMPLE_GILT: u8 = 88;
    pub const TEMPLE_MOSAIC: u8 = 89;
    pub const FLOODLIT_GRANITE: u8 = 90;
    /// Warm light transmitted from inside a perforated spire.
    pub const SPIRE_INTERIOR: u8 = 91;
    pub const BLUE_SEATING: u8 = 25;
    /// Matte moulded seating in an open stadium.
    pub const RED_SEATING: u8 = 22;
    pub const GREEN_SEATING: u8 = 23;
    /// A glazed facade with its interior switched off.
    pub const UNLIT_GLAZING: u8 = 24;
    /// Red fired-clay architectural roof tile.
    pub const TERRACOTTA: u8 = 21;
    /// Pale concrete illuminated by architectural floodlights after dusk.
    pub const FLOODLIT_CONCRETE: u8 = 20;
    /// Integrally coloured imitation travertine under architectural floodlighting.
    pub const BUFF_STONE: u8 = 19;
    /// Pale, rough mineral cladding or concrete.
    pub const PALE_MASONRY: u8 = 17;
    /// Aluminium louvers lit diffusely from inside.
    pub const LIT_ALUMINIUM: u8 = 18;
    pub const POND: u8 = 15;
    pub const GLAZING: u8 = 12;
    pub const PHOTOVOLTAIC: u8 = 13;
    pub const FOLIAGE: u8 = 14;
    pub const AVIATION_ORANGE: u8 = 10;
    pub const AVIATION_WHITE: u8 = 11;
}

/// The colours of a painted line.
pub mod paint {
    pub const WHITE: u8 = 0;
    pub const YELLOW: u8 = 1;
    /// The worn head of a rail, on a railway's deck.
    pub const RAIL: u8 = 2;
}

/// A line painted along a road surface, in its texture coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// Where its middle is across the surface, m.
    pub offset: f32,
    pub half_width: f32,
    /// For a broken line, the distance from one stripe's beginning to
    /// the next's, m; 0 for a solid line.
    pub cycle: f32,
    /// The length of a stripe, m.
    pub stripe: f32,
    /// Where along the surface a stripe begins, m.
    pub phase: f32,
    /// One of `paint`.
    pub color: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TemplateVertex {
    pub u: f32,
    pub v: f32,
    /// Along the ring's `right`, `up` and `up × right`.
    pub normal: [f32; 3],
    /// One of `material`.
    pub material: u8,
    /// How much of the sky above it the vertex sees, 0 to 1: under a
    /// deck, little. Worked out by the generator from the shape.
    pub light: f32,
    /// The texture coordinate across, m.
    pub across: f32,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Template {
    pub vertices: Vec<TemplateVertex>,
    /// Pairs of vertices, in the order that makes the triangles
    /// `(a, b, b')` and `(a, b', a')` face outwards, `a'` and `b'` being
    /// the same vertices in the next ring.
    pub edges: Vec<[u16; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub anchor: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub half: [f32; 2],
    /// The texture coordinate along, m.
    pub along: f32,
    /// Multiplies the `light` of the template's vertices here.
    pub light: f32,
    /// For a shaped sweep, `(u, v)` of each of the template's vertices
    /// in this ring; empty otherwise.
    pub shape: Vec<[f32; 2]>,
    /// How much of the sky each of the template's vertices sees in this
    /// ring, baked (`occlusion`); empty where it was not, and `light`
    /// stands.
    pub sky: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sweep {
    pub template: u16,
    /// Half the part's length along its axis, m.
    pub reach: f32,
    pub rings: Vec<Ring>,
}

impl Sweep {
    pub fn shaped(&self) -> bool {
        self.rings.first().is_some_and(|ring| !ring.shape.is_empty())
    }

    /// Half the distance between the first ring and any other along the
    /// sweep's axis, m: `reach` is no less, or the page takes a wall for a
    /// strip with no height and fades it when it is seen from the side.
    fn half_length(&self) -> f32 {
        let Some(first) = self.rings.first() else { return 0.0 };
        let axis = first.up.cross(first.right);
        self.rings.iter().map(|r| (r.anchor - first.anchor).dot(axis).abs() / 2.0).fold(0.0, f32::max)
    }

    /// Whether how much of the sky each vertex sees was baked.
    pub fn seen(&self) -> bool {
        self.rings.first().is_some_and(|ring| !ring.sky.is_empty())
    }
}

/// A landmark at one level of detail, as the file has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub origin: DVec3,
    pub tolerance: f32,
    pub lines: Vec<Line>,
    pub templates: Vec<Template>,
    pub sweeps: Vec<Sweep>,
}

/// An affine placement of a level's prototype about its local origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub translation: Vec3,
    pub rotation: glam::Quat,
    pub scale: Vec3,
}

impl Placement {
    pub fn point(self, local: Vec3) -> Vec3 {
        self.translation + self.rotation * (self.scale * local)
    }

    fn valid(self) -> bool {
        self.translation.is_finite() && self.rotation.is_finite()
            && (self.rotation.length_squared() - 1.).abs() < 1e-4
            && self.scale.is_finite() && self.scale.min_element() > 0.
    }
}

/// How thick a surface is about a vertex: what the page widens where it is
/// thinner than a pixel, as a ring's `right`, `up` and `half` say it of a
/// sweep.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// From the middle to the side, m.
    pub right: Vec3,
    pub up: Vec3,
    /// Half the part's length along its axis, m.
    pub reach: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceVertex {
    pub position: Vec3,
    /// Where it is in its section, each from -1 to 1.
    pub uv: [f32; 2],
    pub section: u16,
    pub normal: Vec3,
    pub material: u8,
    pub light: f32,
    pub texture: [f32; 2],
}

/// Triangles of any shape, for what is not made of sweeps: an aircraft
/// (`landmark/parked`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Faces {
    pub sections: Vec<Section>,
    pub vertices: Vec<FaceVertex>,
    pub indices: Vec<u32>,
}

/// The complete downloadable level. A shared prototype is expanded into
/// vertices only once, regardless of the number of placements.
pub struct PlacedLevel {
    pub model: Model,
    /// Beside the model's sweeps. Only a level with placements has any.
    pub faces: Faces,
    /// Empty for the original single-mesh representation.
    pub placements: Vec<Placement>,
}

/// Bytes with the first of each value together, then the second...: they
/// deflate to less so.
fn planes<const N: usize>(values: &[[u8; N]]) -> impl Iterator<Item = u8> + '_ {
    (0..N).flat_map(move |n| values.iter().map(move |v| v[n]))
}

impl Faces {
    fn encode(&self, out: &mut Vec<u8>) {
        let (low, high) = self.vertices.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), v| (low.min(v.position), high.max(v.position)));
        let size = (high - low).max(Vec3::splat(1e-6));
        for v in low.to_array().into_iter().chain(high.to_array()) {
            out.extend(v.to_le_bytes());
        }
        for n in [self.sections.len(), self.vertices.len(), self.indices.len() / 3] {
            out.extend((n as u32).to_le_bytes());
        }
        for s in &self.sections {
            for v in s.right.to_array().into_iter().chain(s.up.to_array()).chain([s.reach]) {
                out.extend(v.to_le_bytes());
            }
        }
        let mut column = |of: &dyn Fn(&FaceVertex) -> [u8; 2]| out.extend(planes(&self.vertices.iter().map(of).collect::<Vec<_>>()));
        for axis in 0..3 {
            column(&|v| ((((v.position - low) / size)[axis].clamp(0.0, 1.0) * 65535.0).round() as u16).to_le_bytes());
        }
        for n in 0..2 {
            column(&|v| snorm16(v.uv[n]).to_le_bytes());
        }
        for n in 0..2 {
            column(&|v| octahedral(v.normal)[n].to_le_bytes());
        }
        column(&|v| v.section.to_le_bytes());
        column(&|v| [v.material, unorm8(v.light)]);
        for n in 0..2 {
            out.extend(planes(&self.vertices.iter().map(|v| v.texture[n].to_le_bytes()).collect::<Vec<_>>()));
        }
        let steps: Vec<[u8; 4]> = self.indices.iter().scan(0u32, |before, &n| Some(n.wrapping_sub(std::mem::replace(before, n)).to_le_bytes())).collect();
        out.extend(planes(&steps));
    }

    fn decode(r: &mut Reader) -> Result<Faces, String> {
        let (low, high) = (r.vec3()?, r.vec3()?);
        let [sections, vertices, triangles] = [r.u32()? as usize, r.u32()? as usize, r.u32()? as usize];
        if sections.saturating_mul(28).saturating_add(vertices.saturating_mul(24)).saturating_add(triangles.saturating_mul(12)) > r.bytes.len() {
            return Err("more faces than the file holds".into());
        }
        let sections = (0..sections).map(|_| Ok(Section { right: r.vec3()?, up: r.vec3()?, reach: r.f32()? })).collect::<Result<Vec<_>, String>>()?;
        fn columns<const N: usize>(r: &mut Reader, count: usize) -> Result<Vec<[u8; N]>, String> {
            let bytes = r.bytes.get(r.at..r.at + N * count).ok_or("the file ends early")?;
            r.at += N * count;
            Ok((0..count).map(|k| std::array::from_fn(|n| bytes[n * count + k])).collect())
        }
        let mut short = || columns::<2>(r, vertices);
        let place = [short()?, short()?, short()?];
        let uv = [short()?, short()?];
        let normal = [short()?, short()?];
        let (section, look) = (short()?, short()?);
        let texture = [columns::<4>(r, vertices)?, columns::<4>(r, vertices)?];
        let whole = |v: &[Vec<[u8; 2]>], n: usize, k: usize| i16::from_le_bytes(v[k][n]);
        let vertices = (0..vertices)
            .map(|n| {
                let at = Vec3::from_array(std::array::from_fn(|k| f32::from(u16::from_le_bytes(place[k][n])) / 65535.0));
                let section = u16::from_le_bytes(section[n]);
                let [material, light] = look[n];
                if usize::from(section) >= sections.len() || material >= material::COUNT {
                    return Err(format!("a vertex of section {section} and material {material}"));
                }
                Ok(FaceVertex {
                    position: low + at * (high - low).max(Vec3::splat(1e-6)),
                    uv: std::array::from_fn(|k| f32::from(whole(&uv, n, k)) / 32767.0),
                    section,
                    normal: from_octahedral(std::array::from_fn(|k| whole(&normal, n, k))),
                    material,
                    light: f32::from(light) / 255.0,
                    texture: std::array::from_fn(|k| f32::from_le_bytes(texture[k][n])),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut last = 0u32;
        let indices: Vec<u32> = columns::<4>(r, 3 * triangles)?.into_iter().map(|step| { last = last.wrapping_add(u32::from_le_bytes(step)); last }).collect();
        if indices.iter().any(|&n| n as usize >= vertices.len()) {
            return Err("a triangle names a vertex that the file does not have".into());
        }
        Ok(Faces { sections, vertices, indices })
    }
}

impl PlacedLevel {
    /// The level with no part's `reach` less than half its own length.
    pub fn measured(mut self) -> PlacedLevel {
        for sweep in &mut self.model.sweeps {
            sweep.reach = sweep.reach.max(sweep.half_length());
        }
        self
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        if self.placements.is_empty() {
            if !self.faces.indices.is_empty() {
                return Err("faces without a placement".into());
            }
            return Ok(self.model.encode());
        }
        if self.placements.iter().any(|p| !p.valid()) {
            return Err("invalid landmark placement".into());
        }
        let mut body = u32::try_from(self.placements.len())
            .map_err(|_| "too many landmark placements")?.to_le_bytes().to_vec();
        for p in &self.placements {
            for v in p.translation.to_array().into_iter().chain(p.rotation.to_array()).chain(p.scale.to_array()) {
                body.extend(v.to_le_bytes());
            }
        }
        let faced = !self.faces.indices.is_empty();
        if faced {
            self.faces.encode(&mut body);
        }
        body.extend(self.model.body());
        let mut out = if faced { b"LMK3" } else { b"LMK2" }.to_vec();
        out.extend(u32::try_from(body.len()).map_err(|_| "landmark level too large")?.to_le_bytes());
        out.extend(miniz_oxide::deflate::compress_to_vec(&body, 9));
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let faced = bytes.starts_with(b"LMK3");
        if !faced && !bytes.starts_with(b"LMK2") {
            return Ok(Self { model: Model::decode(bytes)?, faces: Faces::default(), placements: Vec::new() });
        }
        let body = inflated(bytes)?;
        let mut r = Reader { bytes: &body, at: 0 };
        let count = r.u32()? as usize;
        if count == 0 || count > (body.len()-4)/40 {
            return Err("invalid landmark placement count".into());
        }
        let mut placements = Vec::with_capacity(count);
        for _ in 0..count {
            let placement = Placement {
                translation: r.vec3()?,
                rotation: glam::Quat::from_xyzw(r.f32()?, r.f32()?, r.f32()?, r.f32()?),
                scale: r.vec3()?,
            };
            if !placement.valid() { return Err("invalid landmark placement".into()); }
            placements.push(placement);
        }
        let faces = if faced { Faces::decode(&mut r)? } else { Faces::default() };
        Ok(Self { model: Model::from_body(&body[r.at..])?, faces, placements })
    }

    /// The triangles of one copy: the model's, then the faces.
    pub fn mesh(&self) -> Mesh {
        let mut mesh = self.model.mesh();
        let first = mesh.vertices.len() as u32;
        mesh.vertices.extend(self.faces.vertices.iter().map(|v| {
            let section = &self.faces.sections[usize::from(v.section)];
            Vertex {
                position: v.position,
                uv: v.uv,
                reach_right: section.right,
                reach_up: section.up,
                reach: section.reach,
                normal: v.normal,
                light: v.light,
                material: v.material,
                texture: v.texture,
            }
        }));
        mesh.indices.extend(self.faces.indices.iter().map(|n| n + first));
        mesh
    }
}

/// The finishes of trees' crowns (`render/shaders/materials.wgsl`).
const CROWNS: std::ops::RangeInclusive<u8> = 84..=87;

/// How a crown's surface faces at a ring, and the share of the sky's light
/// that its other leaves let reach it there: `out` from the middle and `up`.
/// The leaves of a crown face every way, and the light on them is that on a
/// round crown and not on its few flat sides: an ellipsoid's above the widest
/// ring, and one's below it. Without it the top of a tree is lit as its sides.
/// The light at the foot is an ESTIMATE.
fn crown_facing(rings: &[Ring], ring: &Ring) -> (f32, f32, f32) {
    let widest = rings.iter().max_by(|a, b| a.half[0].total_cmp(&b.half[0])).unwrap_or(ring).anchor.z;
    let (foot, top) = (rings[0].anchor.z, rings[rings.len() - 1].anchor.z);
    let height = (if ring.anchor.z >= widest { top - widest } else { widest - foot }).max(1e-3);
    let t = ((ring.anchor.z - widest) / height).clamp(-1.0, 1.0);
    let light = CROWN_FOOT + (1.0 - CROWN_FOOT) * ((ring.anchor.z - foot) / (top - foot).max(1e-3)).clamp(0.0, 1.0);
    ((1.0 - t * t).sqrt(), t / height, light)
}

/// The share of the sky's light at the foot of a crown. ESTIMATE.
const CROWN_FOOT: f32 = 0.5;

/// The sides of a crown in a tile's finest level.
const FINEST: f32 = 8.0;

/// The error of each crown of `Model::crowns`, as a share of the crown's
/// radius: the most its outline is from the finest's at one height.
const FIVE_SIDED: f32 = 0.16;
const FOUR_SIDED: f32 = 0.51;

impl Model {
    /// The crown of a tree with fewer triangles, for trees that are small
    /// in the picture: each with its error, a share of the crown's radius.
    /// None where the model is not a tree, or is as coarse already.
    ///
    /// The first has five sides and no trunk. The second is two cones base
    /// to base, on four sides, of the profile's area and middle. Each is as
    /// wide in the mean from all round as the finest level's eight sides,
    /// so that a wood of them covers as much ground and sky.
    pub fn crowns(&self) -> Vec<(Model, f32)> {
        let Some((sweep, template)) = self.sweeps.first().map(|sweep| (sweep, &self.templates[sweep.template as usize])) else { return Vec::new() };
        let sides = template.vertices.len();
        let crown = template.vertices.iter().all(|v| CROWNS.contains(&v.material)) && sweep.rings.len() == 4;
        if !crown || sides < 5 {
            return Vec::new();
        }
        let polygon = |sides: u16| {
            let vertices = (0..sides).map(|k| {
                let (v, u) = (std::f32::consts::TAU * f32::from(k) / f32::from(sides)).sin_cos();
                TemplateVertex { u, v, normal: [u, v, template.vertices[0].normal[2]], ..template.vertices[0] }
            });
            Template { vertices: vertices.collect(), edges: (0..sides).map(|k| [k, (k + 1) % sides]).collect() }
        };
        let with = |sides, rings| Model { templates: vec![polygon(sides)], sweeps: vec![Sweep { template: 0, rings, ..*sweep }], lines: Vec::new(), ..*self };
        // The profile: its area, and the height of its middle.
        let (area, moment) = sweep.rings.windows(2).fold((0.0, 0.0), |(area, moment), pair| {
            let (z, r) = ([pair[0].anchor.z, pair[1].anchor.z], [pair[0].half[0], pair[1].half[0]]);
            let step = z[1] - z[0];
            (area + step * (r[0] + r[1]) / 2.0, moment + step * (z[0] * (2.0 * r[0] + r[1]) + z[1] * (r[0] + 2.0 * r[1])) / 6.0)
        });
        let (foot, top) = (&sweep.rings[0], &sweep.rings[3]);
        let height = top.anchor.z - foot.anchor.z;
        // A triangle's middle is the mean of its corners' heights.
        let middle = (3.0 * moment / area - foot.anchor.z - top.anchor.z).clamp(foot.anchor.z + 0.05 * height, top.anchor.z - 0.05 * height);
        // The mean width of a regular polygon is its perimeter over pi.
        let width = |sides: f32| sides * (std::f32::consts::PI / sides).sin();
        let radius = 2.0 * area / height * width(FINEST) / width(4.0);
        let ring = |anchor, half: f32| Ring { anchor, half: [half; 2], ..foot.clone() };
        let four = with(4, vec![foot.clone(), ring(Vec3::new(sweep.rings[2].anchor.x / 2.0, 0.0, middle), radius), top.clone()]);
        let mut out = Vec::new();
        if sides > 5 {
            let wider = sweep.rings.iter().map(|ring| Ring { half: ring.half.map(|half| half * width(FINEST) / width(5.0)), ..ring.clone() });
            out.push((with(5, wider.collect()), FIVE_SIDED));
        }
        out.push((four, FOUR_SIDED));
        out
    }
}

/// A corner of a triangle, as the renderer takes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    /// Relative to the mesh's origin, m.
    pub position: Vec3,
    /// Where it is in its ring's cross-section, each from -1 to 1, and
    /// how far that reaches: `position` is the ring's anchor plus
    /// `uv[0] * reach_right + uv[1] * reach_up`. A vertex of a ring
    /// that is a point is at the middle, (0, 0), of a cross-section
    /// that reaches as far as the ring's beside it.
    pub uv: [f32; 2],
    pub reach_right: Vec3,
    pub reach_up: Vec3,
    /// Half the part's length along its axis, m.
    pub reach: f32,
    pub normal: Vec3,
    pub light: f32,
    pub material: u8,
    /// Texture coordinates: along and across, m.
    pub texture: [f32; 2],
}

/// A landmark at one level of detail as triangles.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    pub origin: DVec3,
    pub tolerance: f32,
    pub lines: Vec<Line>,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

/// A unit vector as a point of the octahedron |x| + |y| + |z| = 1
/// unfolded onto a square, each coordinate in 16 bits: Cigolle et al.,
/// "A Survey of Efficient Representations for Independent Unit
/// Vectors", JCGT 3(2), 2014, with 16 bits a coordinate: good to 0.002
/// degrees.
pub fn octahedral(v: Vec3) -> [i16; 2] {
    let v = v / (v.x.abs() + v.y.abs() + v.z.abs()).max(1e-20);
    let (x, y) = if v.z >= 0.0 {
        (v.x, v.y)
    } else {
        ((1.0 - v.y.abs()) * v.x.signum(), (1.0 - v.x.abs()) * v.y.signum())
    };
    [(x * 32767.0).round() as i16, (y * 32767.0).round() as i16]
}

/// The inverse of `octahedral`.
pub fn from_octahedral(o: [i16; 2]) -> Vec3 {
    let (x, y) = (o[0] as f32 / 32767.0, o[1] as f32 / 32767.0);
    let z = 1.0 - x.abs() - y.abs();
    let t = (-z).max(0.0);
    Vec3::new(x - t * x.signum(), y - t * y.signum(), z).normalize()
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let bytes = self.bytes.get(self.at..self.at + N).ok_or("the file ends early")?;
        self.at += N;
        Ok(bytes.try_into().unwrap())
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take()?))
    }

    fn i16(&mut self) -> Result<i16, String> {
        Ok(i16::from_le_bytes(self.take()?))
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take()?))
    }

    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take()?))
    }

    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take()?))
    }

    fn vec3(&mut self) -> Result<Vec3, String> {
        Ok(Vec3::new(self.f32()?, self.f32()?, self.f32()?))
    }

    fn uv(&mut self) -> Result<[f32; 2], String> {
        Ok([self.i16()? as f32 / 32767.0, self.i16()? as f32 / 32767.0])
    }
}

fn snorm16(value: f32) -> i16 {
    (value.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

fn unorm8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn inflated(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let length = u32::from_le_bytes(bytes.get(4..8).ok_or("short landmark header")?.try_into().unwrap()) as usize;
    let body = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[8..], length)
        .map_err(|e| format!("inflating: {e}"))?;
    if body.len() != length { return Err(format!("{} bytes inflated, {length} promised", body.len())); }
    Ok(body)
}

impl Model {
    /// The file's body, before it is deflated.
    pub(crate) fn body(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for c in self.origin.to_array() {
            out.extend(c.to_le_bytes());
        }
        out.extend(self.tolerance.to_le_bytes());
        out.extend((self.lines.len() as u16).to_le_bytes());
        out.extend((self.templates.len() as u16).to_le_bytes());
        out.extend((self.sweeps.len() as u32).to_le_bytes());
        for line in &self.lines {
            for value in [line.offset, line.half_width, line.cycle, line.stripe, line.phase] {
                out.extend(value.to_le_bytes());
            }
            out.push(line.color);
        }
        for template in &self.templates {
            out.extend((template.vertices.len() as u16).to_le_bytes());
            out.extend((template.edges.len() as u16).to_le_bytes());
            for vertex in &template.vertices {
                out.extend(snorm16(vertex.u).to_le_bytes());
                out.extend(snorm16(vertex.v).to_le_bytes());
                out.extend(vertex.normal.map(|n| (n.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8));
                out.push(vertex.material);
                out.push(unorm8(vertex.light));
                out.extend(vertex.across.to_le_bytes());
            }
            for edge in &template.edges {
                out.extend(edge[0].to_le_bytes());
                out.extend(edge[1].to_le_bytes());
            }
        }
        for sweep in &self.sweeps {
            out.extend(sweep.template.to_le_bytes());
            out.push(sweep.shaped() as u8 | (sweep.seen() as u8) << 1);
            out.extend(sweep.reach.to_le_bytes());
            out.extend((sweep.rings.len() as u32).to_le_bytes());
            for ring in &sweep.rings {
                for c in ring.anchor.to_array() {
                    out.extend(c.to_le_bytes());
                }
                for axis in [ring.right, ring.up] {
                    for c in octahedral(axis) {
                        out.extend(c.to_le_bytes());
                    }
                }
                out.extend(ring.half[0].to_le_bytes());
                out.extend(ring.half[1].to_le_bytes());
                out.extend(ring.along.to_le_bytes());
                out.push(unorm8(ring.light));
                for uv in &ring.shape {
                    out.extend(snorm16(uv[0]).to_le_bytes());
                    out.extend(snorm16(uv[1]).to_le_bytes());
                }
                out.extend(ring.sky.iter().map(|&sky| unorm8(sky)));
            }
        }
        out
    }

    pub fn encode(&self) -> Vec<u8> {
        let body = self.body();
        let mut out = MAGIC.to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(miniz_oxide::deflate::compress_to_vec(&body, 9));
        out
    }

    /// The size of the file before it is deflated, bytes.
    pub fn inflated_size(&self) -> usize {
        self.body().len() + 8
    }

    pub fn decode(bytes: &[u8]) -> Result<Model, String> {
        if bytes.len() < 8 || bytes[..4] != MAGIC {
            return Err("not a landmark mesh: it does not begin LMK1".into());
        }
        let body = inflated(bytes)?;
        Model::from_body(&body)
    }

    /// A model from its file's body, inflated: the whole of `body`.
    pub(crate) fn from_body(body: &[u8]) -> Result<Model, String> {
        let mut r = Reader { bytes: body, at: 0 };
        let origin = DVec3::new(r.f64()?, r.f64()?, r.f64()?);
        let tolerance = r.f32()?;
        let (lines, templates, sweeps) = (r.u16()?, r.u16()?, r.u32()?);
        let lines = (0..lines)
            .map(|_| {
                Ok(Line {
                    offset: r.f32()?,
                    half_width: r.f32()?,
                    cycle: r.f32()?,
                    stripe: r.f32()?,
                    phase: r.f32()?,
                    color: r.u8()?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let templates = (0..templates)
            .map(|_| {
                let (vertices, edges) = (r.u16()?, r.u16()?);
                let vertices = (0..vertices)
                    .map(|_| {
                        let [u, v] = r.uv()?;
                        let normal = r.take::<3>()?.map(|n| n as i8 as f32 / 127.0);
                        let material = r.u8()?;
                        if material >= material::COUNT {
                            return Err(format!("material {material}: there are {}", material::COUNT));
                        }
                        Ok(TemplateVertex { u, v, normal, material, light: r.u8()? as f32 / 255.0, across: r.f32()? })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let count = vertices.len() as u16;
                let edges = (0..edges)
                    .map(|_| {
                        let edge = [r.u16()?, r.u16()?];
                        if edge[0] >= count || edge[1] >= count {
                            return Err("an edge names a vertex its template does not have".to_string());
                        }
                        Ok(edge)
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                Ok(Template { vertices, edges })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let sweeps = (0..sweeps)
            .map(|_| {
                let template = r.u16()?;
                let vertices = templates.get(template as usize).ok_or(format!("a sweep names template {template} of {}", templates.len()))?.vertices.len();
                let kind = r.u8()?;
                if kind > 3 {
                    return Err(format!("a sweep of kind {kind}"));
                }
                let (shaped, seen) = (kind & 1 != 0, kind & 2 != 0);
                let reach = r.f32()?;
                let rings = (0..r.u32()?)
                    .map(|_| {
                        let anchor = r.vec3()?;
                        let right = from_octahedral([r.i16()?, r.i16()?]);
                        let up = from_octahedral([r.i16()?, r.i16()?]);
                        let half = [r.f32()?, r.f32()?];
                        let along = r.f32()?;
                        let light = r.u8()? as f32 / 255.0;
                        let shape = if shaped { (0..vertices).map(|_| r.uv()).collect::<Result<_, _>>()? } else { Vec::new() };
                        let sky = if seen { (0..vertices).map(|_| Ok(r.u8()? as f32 / 255.0)).collect::<Result<_, String>>()? } else { Vec::new() };
                        Ok(Ring { anchor, right, up, half, along, light, shape, sky })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                Ok(Sweep { template, reach, rings })
            })
            .collect::<Result<Vec<_>, String>>()?;
        if r.at != body.len() {
            return Err("the file is longer than what it describes".into());
        }
        Ok(Model { origin, tolerance, lines, templates, sweeps })
    }

    /// The model as its file's numbers round it.
    pub fn rounded(&self) -> Model {
        Model::decode(&self.encode()).expect("what was written can be read")
    }

    /// The model's triangles.
    pub fn mesh(&self) -> Mesh {
        let (mut vertices, mut indices) = (Vec::new(), Vec::new());
        for sweep in &self.sweeps {
            let template = &self.templates[sweep.template as usize];
            let count = template.vertices.len() as u32;
            let first = vertices.len() as u32;
            let crown = template.vertices.iter().all(|v| CROWNS.contains(&v.material));
            for (r, ring) in sweep.rings.iter().enumerate() {
                let axis = ring.up.cross(ring.right);
                // A ring that is a point is part of the cross-section it
                // closes: it is as thick as the ring beside it, and in
                // the middle of it.
                let point = ring.half == [0.0, 0.0];
                let beside = if point { sweep.rings.get(r.wrapping_sub(1)).or(sweep.rings.get(r + 1)).unwrap_or(ring) } else { ring };
                let (reach_right, reach_up) = (beside.right * beside.half[0], beside.up * beside.half[1]);
                for (n, vertex) in template.vertices.iter().enumerate() {
                    let uv = if point { [0.0, 0.0] } else { ring.shape.get(n).copied().unwrap_or([vertex.u, vertex.v]) };
                    let [nr, nu, na] = vertex.normal;
                    let (normal, light) = if crown {
                        let (out, up, light) = crown_facing(&sweep.rings, ring);
                        ((ring.right * vertex.u + ring.up * vertex.v) * out + Vec3::Z * up, light * vertex.light)
                    } else {
                        (ring.right * nr + ring.up * nu + axis * na, vertex.light * ring.light)
                    };
                    vertices.push(Vertex {
                        position: ring.anchor + reach_right * uv[0] + reach_up * uv[1],
                        uv,
                        reach_right,
                        reach_up,
                        reach: sweep.reach,
                        normal: normal.normalize_or_zero(),
                        light: ring.sky.get(n).copied().unwrap_or(light),
                        material: vertex.material,
                        texture: [ring.along, vertex.across],
                    });
                }
            }
            for (n, pair) in sweep.rings.windows(2).enumerate() {
                let (here, next) = (first + n as u32 * count, first + (n as u32 + 1) * count);
                let point = |ring: &Ring| ring.half == [0.0, 0.0];
                for &[a, b] in &template.edges {
                    // Two corners of one place in the file make no triangle.
                    let place = |ring: &Ring, n: u16| ring.shape.get(n as usize).map(|uv| uv.map(snorm16));
                    let one = |ring: &Ring| place(ring, a).is_some_and(|at| Some(at) == place(ring, b));
                    let (a, b) = (a as u32, b as u32);
                    if !point(&pair[0]) && !one(&pair[0]) {
                        indices.extend([here + a, here + b, next + b]);
                    }
                    if !point(&pair[1]) && !one(&pair[1]) {
                        indices.extend([here + a, next + b, next + a]);
                    }
                }
            }
        }
        Mesh {
            origin: self.origin,
            tolerance: self.tolerance,
            lines: self.lines.clone(),
            vertices,
            indices,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square column 2 m across and 10 m tall with a lid.
    fn column() -> Model {
        let corner = |u: f32, v: f32, normal: [f32; 3]| TemplateVertex { u, v, normal, material: material::CONCRETE, light: 1.0, across: 0.0 };
        let side = Template {
            vertices: vec![
                corner(1.0, -1.0, [1.0, 0.0, 0.0]),
                corner(1.0, 1.0, [1.0, 0.0, 0.0]),
                corner(1.0, 1.0, [0.0, 1.0, 0.0]),
                corner(-1.0, 1.0, [0.0, 1.0, 0.0]),
                corner(-1.0, 1.0, [-1.0, 0.0, 0.0]),
                corner(-1.0, -1.0, [-1.0, 0.0, 0.0]),
                corner(-1.0, -1.0, [0.0, -1.0, 0.0]),
                corner(1.0, -1.0, [0.0, -1.0, 0.0]),
            ],
            edges: vec![[1, 0], [3, 2], [5, 4], [7, 6]],
        };
        let lid = Template {
            vertices: [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)].map(|(u, v)| corner(u, v, [0.0, 0.0, 1.0])).to_vec(),
            edges: vec![[1, 0], [2, 1], [3, 2], [0, 3]],
        };
        // Right is y and up is x, so the sweep goes along x × y = z.
        let ring = |z: f32, half: f32| Ring {
            anchor: Vec3::new(0.0, 0.0, z),
            right: Vec3::Y,
            up: Vec3::X,
            half: [half, half],
            along: z,
            light: 1.0,
            shape: Vec::new(),
            sky: Vec::new(),
        };
        Model {
            origin: DVec3::new(-2.7e6, -4.3e6, 3.9e6),
            tolerance: 0.1,
            lines: vec![Line { offset: 3.5, half_width: 0.075, cycle: 14.63, stripe: 3.66, phase: 1.0, color: paint::WHITE }],
            templates: vec![side, lid],
            sweeps: vec![
                Sweep { template: 0, reach: 5.0, rings: vec![ring(0.0, 1.0), ring(10.0, 1.0)] },
                Sweep { template: 1, reach: 5.0, rings: vec![ring(10.0, 1.0), ring(10.0, 0.0)] },
            ],
        }
    }

    #[test]
    fn reserved_finishes_survive_the_wire_and_renderer_only_ids_are_rejected() {
        let mut model = column();
        model.templates[0].vertices[0].material = material::COUNT - 1;
        assert_eq!(Model::decode(&model.encode()).unwrap(), model);
        for id in [material::COUNT, 200, 255] {
            model.templates[0].vertices[0].material = id;
            assert!(Model::decode(&model.encode()).is_err());
        }
    }

    #[test]
    fn the_file_round_trips() {
        let model = column();
        let bytes = model.encode();
        let back = Model::decode(&bytes).unwrap();
        assert_eq!(back, model, "every number of this one is kept exactly");
        assert_eq!(back.rounded(), back);
        assert!(Model::decode(&bytes[..bytes.len() - 3]).is_err());
        assert!(Model::decode(b"LMK2\0\0\0\0").is_err());
    }

    #[test]
    fn placements_travel_with_one_prototype() {
        let placements = vec![
            Placement { translation: Vec3::ZERO, rotation: glam::Quat::IDENTITY, scale: Vec3::ONE },
            Placement { translation: Vec3::X, rotation: glam::Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), scale: Vec3::splat(2.) },
        ];
        let level = PlacedLevel { model: column(), faces: Faces::default(), placements: placements.clone() };
        let file = level.encode().unwrap();
        assert_eq!(&file[..4], b"LMK2");
        let loaded = PlacedLevel::decode(&file).unwrap();
        assert_eq!(loaded.placements, placements);
        assert_eq!(loaded.model, column().rounded());
        assert!((loaded.placements[1].point(Vec3::X) - Vec3::new(1., 2., 0.)).length() < 1e-6);
        let ordinary = PlacedLevel { model: column(), faces: Faces::default(), placements: Vec::new() };
        assert_eq!(ordinary.encode().unwrap(), column().encode());
        assert!(PlacedLevel::decode(&file[..file.len() / 2]).is_err());
    }

    #[test]
    fn faces_travel_with_their_placements() {
        let vertex = |x: f32, y: f32, section: u16, material: u8| FaceVertex { position: Vec3::new(x, y, x * y), uv: [0.5, -1.0], section, normal: Vec3::new(y, x, 1.0).normalize(), material, light: 0.6, texture: [12.5, -0.25] };
        let faces = Faces {
            sections: vec![Section { right: Vec3::Y, up: Vec3::Z, reach: 1.0 }, Section { right: Vec3::X, up: Vec3::Z, reach: 0.02 }],
            vertices: vec![vertex(-3.0, 0.0, 0, 1), vertex(2.0, 0.5, 1, 2), vertex(1.0, 7.0, 0, 1), vertex(0.0, -4.0, 1, 2)],
            indices: vec![0, 1, 2, 3, 1, 0],
        };
        let placements = vec![Placement { translation: Vec3::X, rotation: glam::Quat::IDENTITY, scale: Vec3::ONE }];
        let level = PlacedLevel { model: column(), faces: faces.clone(), placements };
        let file = level.encode().unwrap();
        assert_eq!(&file[..4], b"LMK3");
        let loaded = PlacedLevel::decode(&file).unwrap();
        assert_eq!((loaded.model, &loaded.faces.indices, loaded.faces.sections.len()), (column().rounded(), &faces.indices, 2));
        for (a, b) in loaded.faces.vertices.iter().zip(&faces.vertices) {
            assert!(a.position.distance(b.position) < 1e-3 && a.normal.distance(b.normal) < 1e-3, "{:?} for {:?}", a.position, b.position);
            assert!((a.uv[0] - b.uv[0]).abs() < 1e-4 && (a.uv[1] - b.uv[1]).abs() < 1e-4 && (a.light - b.light).abs() < 0.003);
            assert_eq!((a.section, a.material, a.texture), (b.section, b.material, b.texture));
        }
        assert!(PlacedLevel::decode(&file[..file.len() / 2]).is_err());
        assert!(PlacedLevel { placements: Vec::new(), ..level }.encode().is_err());
    }

    #[test]
    fn a_sweep_is_closed_and_faces_outwards() {
        let mesh = column().mesh();
        // Four sides of two triangles, and a lid of four.
        assert_eq!((mesh.vertices.len(), mesh.indices.len()), (16 + 8, 3 * (8 + 4)));
        for triangle in mesh.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|n| mesh.vertices[triangle[n] as usize]);
            let facing = (b.position - a.position).cross(c.position - a.position).normalize();
            assert!(facing.dot(a.normal) > 0.99, "{facing} {}", a.normal);
            // Outwards: away from the column's axis, or up for the lid.
            let centre = (a.position + b.position + c.position) / 3.0;
            let outwards = if a.normal.z > 0.5 { Vec3::Z } else { Vec3::new(centre.x, centre.y, 0.0).normalize() };
            assert!(facing.dot(outwards) > 0.7, "{facing} at {centre}");
        }
        let vertex = mesh.vertices[1];
        assert_eq!(vertex.position, Vec3::new(1.0, 1.0, 0.0));
        assert_eq!((vertex.reach_right, vertex.reach_up, vertex.reach), (Vec3::Y, Vec3::X, 5.0));
    }

    /// The crowns of `landmark/vegetation/main.rs`, by the crown's base, its
    /// widest ring, and its shoulder's width and lean.
    const TREES: [(f32, f32, f32, f32); 6] = [
        (0.33, 0.35, 0.78, 0.13), // broadleaf
        (0.77, 0.55, 0.60, 0.13), // palm
        (0.14, 0.12, 0.38, 0.02), // redwood
        (0.47, 0.35, 0.78, 0.30), // eucalyptus
        (0.36, 0.55, 0.94, 0.30), // cypress
        (0.24, 0.35, 0.94, 0.13), // oak
    ];

    fn tree(sides: u16, (base, widest, shoulder, lean): (f32, f32, f32, f32)) -> Model {
        let polygon = |sides: u16, material| Template {
            vertices: (0..sides).map(|k| {
                let (v, u) = (std::f32::consts::TAU * f32::from(k) / f32::from(sides)).sin_cos();
                TemplateVertex { u, v, normal: [u, v, -0.4], material, light: 1.0, across: 0.0 }
            }).collect(),
            edges: (0..sides).map(|k| [k, (k + 1) % sides]).collect(),
        };
        let ring = |x: f32, z: f32, half: f32| Ring { anchor: Vec3::new(x, 0.0, z), right: Vec3::X, up: Vec3::Y, half: [half; 2], along: 0.0, light: 1.0, shape: vec![], sky: vec![] };
        let crown = vec![ring(0.0, base, 0.0), ring(0.0, base + (1.0 - base) * widest, 1.0), ring(lean, base + (1.0 - base) * 0.76, shoulder), ring(0.0, 1.0, 0.0)];
        Model {
            templates: vec![polygon(sides, 84), polygon(4, material::BALLAST)],
            sweeps: vec![Sweep { template: 0, reach: 0.5, rings: crown }, Sweep { template: 1, reach: 0.05, rings: vec![ring(0.0, -0.02, 0.05), ring(0.0, base + 0.1, 0.035)] }],
            lines: Vec::new(),
            ..column()
        }
    }

    /// The crown alone, as the first sweep.
    fn crown_of(model: &Model) -> Model {
        Model { sweeps: model.sweeps[..1].to_vec(), ..model.clone() }
    }

    /// How much of the picture a crown covers from the side, the mean over
    /// the headings: half of what its triangles cover, front and back.
    fn covers(model: &Model) -> f32 {
        let mesh = model.mesh();
        let headings = 90;
        (0..headings).map(|h| {
            let (y, x) = (std::f32::consts::TAU * h as f32 / headings as f32).sin_cos();
            mesh.indices.chunks(3).map(|t| {
                let [a, b, c] = [0, 1, 2].map(|n| mesh.vertices[t[n] as usize].position);
                (b - a).cross(c - a).dot(Vec3::new(x, y, 0.0)).abs() / 4.0
            }).sum::<f32>()
        }).sum::<f32>() / headings as f32
    }

    /// Where the outline of a crown is at height `z`, towards `heading`.
    fn outline(model: &Model, z: f32, heading: f32) -> f32 {
        let sweep = &model.sweeps[0];
        let (y, x) = heading.sin_cos();
        let pair = sweep.rings.windows(2).find(|pair| z <= pair[1].anchor.z).unwrap();
        let t = (z - pair[0].anchor.z) / (pair[1].anchor.z - pair[0].anchor.z);
        let (half, lean) = (pair[0].half[0] + t * (pair[1].half[0] - pair[0].half[0]), pair[0].anchor.x + t * (pair[1].anchor.x - pair[0].anchor.x));
        lean * x + half * model.templates[0].vertices.iter().map(|v| v.u * x + v.v * y).fold(f32::MIN, f32::max)
    }

    /// The top of a crown faces the sky and its widest ring faces out, at
    /// each level and as tall as a tree stands: a tree 10 m tall and 3 m
    /// in radius, as `placed_vertex` in parts.wgsl stretches its normals.
    #[test]
    fn the_top_of_a_crown_faces_the_sky() {
        let scale = Vec3::new(3.0, 3.0, 10.0);
        for shape in TREES {
            let finest = crown_of(&tree(8, shape));
            let coarser = finest.crowns().into_iter().map(|(crown, _)| crown);
            for crown in std::iter::once(finest.clone()).chain(coarser) {
                let widest = crown.sweeps[0].rings.iter().max_by(|a, b| a.half[0].total_cmp(&b.half[0])).unwrap().anchor.z;
                for vertex in crown.mesh().vertices {
                    let up = (vertex.normal / scale).normalize().z;
                    let z = vertex.position.z;
                    if z == 1.0 {
                        assert!(up > 0.99 && vertex.light == 1.0, "{up} at the top");
                    } else if z == widest {
                        assert!(up.abs() < 0.01, "{up} at the widest ring");
                    } else {
                        assert_eq!(up > 0.0, z > widest, "{up} at {z}");
                    }
                }
            }
        }
    }

    /// Each coarser crown covers as much of the picture as the finest, has
    /// its outline within the error it states, and has fewer triangles.
    #[test]
    fn coarser_crowns_cover_as_much() {
        let mut bad = false;
        for shape in TREES {
            let finest = tree(8, shape);
            let crowns = finest.crowns();
            let triangles: Vec<usize> = crowns.iter().map(|(crown, _)| crown.mesh().indices.len() / 3).collect();
            assert_eq!(triangles, [20, 8]);
            for (crown, error) in &crowns {
                let share = covers(crown) / covers(&crown_of(&finest));
                let base = shape.0;
                let off = (0..=100).flat_map(|i| (0..72).map(move |h| (base + (1.0 - base) * i as f32 / 100.0, h as f32 * std::f32::consts::TAU / 72.0)))
                    .map(|(z, heading)| (outline(crown, z.min(1.0), heading) - outline(&finest, z.min(1.0), heading)).abs())
                    .fold(0.0, f32::max);
                println!("{shape:?}: {} triangles cover {share:.3} of the finest, outline off by {off:.3}, stated {error}", crown.mesh().indices.len() / 3);
                bad |= !(0.95..1.05).contains(&share) || off > *error;
            }
        }
        assert!(!bad, "a crown covers too much or too little, or is farther off than it states");
        // The middle level has its own crown, and the far level is as coarse.
        assert_eq!(tree(5, TREES[0]).crowns().len(), 1);
        assert!(tree(3, TREES[0]).crowns().is_empty());
        assert!(column().crowns().is_empty());
    }

    #[test]
    fn unit_vectors_survive_the_octahedron() {
        for n in 0..2000 {
            let (a, b) = (n as f32 * 0.37, n as f32 * 0.011);
            let v = Vec3::new(a.cos() * b.sin(), a.sin() * b.sin(), b.cos());
            assert!(from_octahedral(octahedral(v)).dot(v) > 1.0 - 1e-6, "{v}");
        }
        for v in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z] {
            assert_eq!(from_octahedral(octahedral(v)), v);
        }
    }
}
