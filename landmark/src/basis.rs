//! What a number of a plan rests on, and the number with it: a bridge's
//! (`girder`, whose notes say what each basis means) and an airport's
//! (`aerodrome`).

use serde::{Deserialize, Serialize};

/// What a number of a plan rests on: `girder`'s notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Basis {
    Measured,
    Inventory,
    Rule,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sourced<T> {
    pub value: T,
    pub basis: Basis,
    pub source: String,
}

pub fn sourced<T>(value: T, basis: Basis, source: impl Into<String>) -> Sourced<T> {
    Sourced { value, basis, source: source.into() }
}
