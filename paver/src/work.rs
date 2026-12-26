//! Addresses in the private build intermediates. The page format is independent.
use terrain::TileId;

pub type Address = (u8, u32, u32);

pub fn address(id: TileId) -> Address {
    (id.level, id.x, id.y)
}
pub fn tile((level, x, y): Address) -> TileId {
    TileId { level, x, y }
}

pub mod grid {
    use super::*;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;
    // Serde's `with` calls it.
    #[allow(dead_code)]
    pub fn serialize<S: Serializer, T: Serialize>(
        grid: &BTreeMap<TileId, T>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_map(grid.iter().map(|(&id, v)| (address(id), v)))
    }
    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<TileId, T>, D::Error> {
        Ok(BTreeMap::<Address, T>::deserialize(deserializer)?
            .into_iter()
            .map(|(id, v)| (tile(id), v))
            .collect())
    }
}
