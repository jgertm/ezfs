//! What kind of way a road is, and what it is made of: OpenStreetMap's
//! `highway=*`, `railway=*` and `surface=*` reduced to what is drawn
//! differently.

/// The kind of way. The numbers are the file's.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Class {
    /// `highway=motorway`: a carriageway of a freeway.
    Motorway = 0,
    /// `highway=trunk`: an expressway, or the most important roads that
    /// are not freeways.
    Trunk = 1,
    Primary = 2,
    Secondary = 3,
    Tertiary = 4,
    /// `residential`, `unclassified`, `living_street`, `road`: a street.
    Street = 5,
    /// `motorway_link`: a freeway's ramp.
    Ramp = 6,
    /// The links of the other classes: slip roads and turning lanes.
    Link = 7,
    /// `service`: access roads, alleys, driveways, the aisles of car
    /// parks; and `busway`.
    Service = 8,
    /// `track`: farm and forest roads.
    Track = 9,
    Cycleway = 10,
    /// `footway`, `pedestrian`: pavements and paved walks.
    Footway = 11,
    /// `path`, `bridleway`: trails.
    Path = 12,
    /// `railway=rail`, `narrow_gauge`: a track of a railway.
    Rail = 13,
    /// `railway=light_rail`, `subway`: a track of an urban railway.
    LightRail = 14,
}

pub const CLASSES: [Class; 15] = [
    Class::Motorway,
    Class::Trunk,
    Class::Primary,
    Class::Secondary,
    Class::Tertiary,
    Class::Street,
    Class::Ramp,
    Class::Link,
    Class::Service,
    Class::Track,
    Class::Cycleway,
    Class::Footway,
    Class::Path,
    Class::Rail,
    Class::LightRail,
];

impl Class {
    pub fn from_u8(n: u8) -> Option<Class> {
        CLASSES.get(n as usize).copied()
    }

    pub fn name(self) -> &'static str {
        match self {
            Class::Motorway => "motorway",
            Class::Trunk => "trunk",
            Class::Primary => "primary",
            Class::Secondary => "secondary",
            Class::Tertiary => "tertiary",
            Class::Street => "street",
            Class::Ramp => "ramp",
            Class::Link => "link",
            Class::Service => "service",
            Class::Track => "track",
            Class::Cycleway => "cycleway",
            Class::Footway => "footway",
            Class::Path => "path",
            Class::Rail => "rail",
            Class::LightRail => "light rail",
        }
    }

    pub fn is_railway(self) -> bool {
        matches!(self, Class::Rail | Class::LightRail)
    }

    /// Which of two ways lying on each other is drawn on top: the more
    /// important road, and a railway over any road, since rails cross a
    /// road on its surface.
    pub fn rank(self) -> u32 {
        match self {
            Class::Rail | Class::LightRail => 15,
            Class::Motorway => 14,
            Class::Trunk => 13,
            Class::Primary => 12,
            Class::Secondary => 11,
            Class::Tertiary => 10,
            Class::Ramp => 9,
            Class::Link => 8,
            Class::Street => 7,
            Class::Service => 6,
            Class::Cycleway => 5,
            Class::Track => 4,
            Class::Footway => 3,
            Class::Path => 2,
        }
    }

    /// The class of a way with these tags, if it is one that is drawn.
    /// `rules::describe` says what is left out and why.
    pub fn of<'t>(tag: &dyn Fn(&str) -> Option<&'t str>) -> Option<Class> {
        if let Some(highway) = tag("highway") {
            return Some(match highway {
                "motorway" => Class::Motorway,
                "trunk" => Class::Trunk,
                "primary" => Class::Primary,
                "secondary" => Class::Secondary,
                "tertiary" => Class::Tertiary,
                "residential" | "unclassified" | "living_street" | "road" => Class::Street,
                "motorway_link" => Class::Ramp,
                "trunk_link" | "primary_link" | "secondary_link" | "tertiary_link" => Class::Link,
                "service" | "busway" => Class::Service,
                "track" => Class::Track,
                "cycleway" => Class::Cycleway,
                "footway" | "pedestrian" => Class::Footway,
                "path" | "bridleway" => Class::Path,
                _ => return None,
            });
        }
        match tag("railway")? {
            "rail" | "narrow_gauge" => Some(Class::Rail),
            "light_rail" | "subway" => Some(Class::LightRail),
            _ => None,
        }
    }
}

/// What a way's surface is: one of the shared materials
/// (`render/shaders/materials.wgsl`). The numbers are the file's.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Surface {
    Asphalt = 0,
    Concrete = 1,
    /// Gravel, earth, grass: anything not sealed.
    Unpaved = 2,
    /// A railway's bed of crushed stone.
    Ballast = 3,
}

impl Surface {
    pub fn from_u8(n: u8) -> Option<Surface> {
        [Surface::Asphalt, Surface::Concrete, Surface::Unpaved, Surface::Ballast].get(n as usize).copied()
    }

    pub fn name(self) -> &'static str {
        match self {
            Surface::Asphalt => "asphalt",
            Surface::Concrete => "concrete",
            Surface::Unpaved => "unpaved",
            Surface::Ballast => "ballast",
        }
    }

    /// What `surface=*` says, if it says something known. The values
    /// are those of the OpenStreetMap wiki's "Key:surface".
    pub fn tagged(value: &str) -> Option<Surface> {
        match value {
            "asphalt" | "paved" | "chipseal" | "bitumen" | "tarmac" => Some(Surface::Asphalt),
            "concrete" | "concrete:plates" | "concrete:lanes" | "paving_stones" | "sett" | "cobblestone" | "unhewn_cobblestone" | "bricks" | "brick" | "cement" => {
                Some(Surface::Concrete)
            }
            "unpaved" | "gravel" | "fine_gravel" | "compacted" | "dirt" | "ground" | "earth" | "grass" | "sand" | "mud" | "pebblestone" | "rock" | "woodchips" | "grass_paver" => {
                Some(Surface::Unpaved)
            }
            _ => None,
        }
    }

    /// What a way of a class is made of where nothing says: a rule.
    /// Roads are asphalt (94% of the paved road length of the United
    /// States is: National Asphalt Pavement Association, "The Asphalt
    /// Pavement Industry Fast Facts", 2020); tracks and trails are
    /// unsealed; pavements in the United States are cast concrete; a
    /// railway lies in ballast.
    pub fn usual(class: Class) -> Surface {
        match class {
            Class::Track | Class::Path => Surface::Unpaved,
            Class::Footway => Surface::Concrete,
            Class::Rail | Class::LightRail => Surface::Ballast,
            _ => Surface::Asphalt,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_have_their_numbers() {
        for (n, class) in CLASSES.into_iter().enumerate() {
            assert_eq!(class as usize, n);
            assert_eq!(Class::from_u8(n as u8), Some(class));
        }
        assert_eq!(Class::from_u8(CLASSES.len() as u8), None);
        for n in 0..4 {
            assert_eq!(Surface::from_u8(n).unwrap() as u8, n);
        }
    }

    #[test]
    fn ways_are_classed_by_their_tags() {
        let class = |key: &'static str, value: &'static str| Class::of(&move |k| (k == key).then_some(value));
        assert_eq!(class("highway", "motorway"), Some(Class::Motorway));
        assert_eq!(class("highway", "motorway_link"), Some(Class::Ramp));
        assert_eq!(class("highway", "living_street"), Some(Class::Street));
        assert_eq!(class("railway", "rail"), Some(Class::Rail));
        // Not ways one drives or walks on, or not there.
        for other in ["construction", "proposed", "platform", "steps", "raceway"] {
            assert_eq!(class("highway", other), None);
        }
        assert_eq!(class("railway", "abandoned"), None);
        assert_eq!(class("railway", "tram"), None);
        assert_eq!(class("aeroway", "runway"), None);
    }
}
