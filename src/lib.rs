//! dosecore: the shared logic for a dose tracking app.
//!
//! nothing in here reads the clock. every function that cares about time takes
//! `now` (unix seconds) as an argument, so results are deterministic.

pub mod schedule;
pub mod time;

pub use schedule::{Cycle, Interval, Schedule};
pub use time::{DAY, HOUR, MINUTE, WEEK};
