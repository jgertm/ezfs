//! Road classification, dimensions and markings shared with bridge decks.
#[path = "../src/class.rs"]
pub mod class;
#[path = "../src/dimensions.rs"]
pub mod dimensions;
#[path = "../src/rules.rs"]
pub mod rules;
pub use class::{Class, Surface};
pub use rules::{Jurisdiction, Style};
