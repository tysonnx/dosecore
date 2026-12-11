//! dosecore: the shared logic for a dose tracking app.
//!
//! nothing in here reads the clock. every function that cares about time takes
//! `now` (unix seconds) as an argument, so results are deterministic.

pub mod demo;
pub mod levels;
pub mod schedule;
pub mod sites;
pub mod store;
pub mod time;
pub mod vial;

pub use levels::{DoseEvent, LevelPoint, Model};
pub use schedule::{Cycle, Interval, Schedule};
pub use sites::{Rest, RestRules, Site, SiteLog, SiteStatus};
pub use time::{DAY, HOUR, MINUTE, WEEK};
pub use vial::{Compound, CompoundDose, Vial, VialError};

#[cfg(feature = "wasm")]
pub mod wasm;

#[cfg(feature = "ffi")]
pub mod ffi;

#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!();
