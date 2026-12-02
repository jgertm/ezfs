//! The scenes the program flies from and times: the gallery's
//! (`gallery/scenes.json`) or the scoreboard's views
//! (`gallery/scoreboard.json`), as the site has them, each a name and
//! a page's address's query.

use std::path::Path;

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Scene {
    pub name: String,
    pub query: String,
}

#[derive(Deserialize)]
struct Set {
    scenes: Vec<Scene>,
}

/// The scenes of a set, from the site at `root`.
pub fn read(root: &Path, set: &str) -> Result<Vec<Scene>, String> {
    if set.is_empty() || !set.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
        return Err(format!("--set {set}: a name, as scenes or scoreboard"));
    }
    let path = root.join("gallery").join(format!("{set}.json"));
    let json = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&json).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn parse(json: &[u8]) -> Result<Vec<Scene>, String> {
    serde_json::from_slice::<Set>(json).map(|set| set.scenes).map_err(|e| e.to_string())
}

/// The scenes named, in the order named; all of them for none.
pub fn pick(set: &[Scene], names: &[String]) -> Result<Vec<Scene>, String> {
    if names.is_empty() {
        return Ok(set.to_vec());
    }
    names
        .iter()
        .map(|name| set.iter().find(|s| &s.name == name).cloned().ok_or_else(|| format!("no scene {name}: the scenes are {}", set.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "))))
        .collect()
}

/// A scene's query as it is drawn to be timed or pictured: frames drawn
/// only when asked for, at `size`, as /bench adds to it.
pub fn driven(query: &str, (width, height): (u32, u32)) -> String {
    let query = if query.starts_with('?') { query.to_string() } else { format!("?{query}") };
    format!("{query}&driven&pixels={width}x{height}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SET: &str = r#"{"about": "x", "scenes": [
        {"name": "kpao-runway", "query": "?paused&bare", "title": "t"},
        {"name": "sf-night", "query": "?time=22:00"}]}"#;

    #[test]
    fn scenes_are_picked_by_name_in_the_order_named() {
        let set = parse(SET.as_bytes()).unwrap();
        assert_eq!(pick(&set, &[]).unwrap().len(), 2);
        let picked = pick(&set, &["sf-night".into(), "kpao-runway".into()]).unwrap();
        assert_eq!(picked[0].name, "sf-night");
        assert!(pick(&set, &["nowhere".into()]).unwrap_err().contains("kpao-runway, sf-night"));
    }

    #[test]
    fn a_timed_scene_is_driven_at_its_size() {
        assert_eq!(driven("?paused&bare", (3024, 1724)), "?paused&bare&driven&pixels=3024x1724");
        assert_eq!(driven("paused", (1, 2)), "?paused&driven&pixels=1x2");
    }

    #[test]
    fn a_set_is_a_name() {
        assert!(read(Path::new("/nowhere"), "../etc").unwrap_err().contains("a name"));
    }
}
