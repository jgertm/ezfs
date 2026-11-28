//! The spatial frame, published mesh and index formats, and occlusion
//! baker shared by shape generators. The legacy landmark crate exposes
//! these same source modules alongside the bridge and airport code.
//! A new generator links this smaller target without linking either.
#[path = "../src/index.rs"]
pub mod index;
#[path = "../src/mesh.rs"]
pub mod mesh;
#[path = "../src/occlusion.rs"]
pub mod occlusion;
#[path = "../src/plan.rs"]
pub mod plan;
