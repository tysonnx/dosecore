//! dose tracking core. no clock reads in here, pass `now` (unix secs) in.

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
