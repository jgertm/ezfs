//! Where flights start: the record of an airport (`airport`) and the
//! index of the airports (`index`), with nothing of a flight in them.
//! The tools that write those files link this crate alone: a change to
//! a flight builds none of them again. `session` gives both modules
//! under its own name.

pub mod airport;
pub mod index;
