//! dose schedules: when is a dose due, which ones were missed, adherence.

use crate::time::{weekday, DAY, WEEK};

/// how often a dose repeats. times always keep the time of day of `start`.
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Interval {
    Daily,
    EveryDays {
        days: u32,
    },
    Weekly,
    /// bit 0 = monday .. bit 6 = sunday
    Weekdays {
        mask: u8,
    },
}

pub const MON: u8 = 1;
pub const TUE: u8 = 1 << 1;
pub const WED: u8 = 1 << 2;
pub const THU: u8 = 1 << 3;
pub const FRI: u8 = 1 << 4;
pub const SAT: u8 = 1 << 5;
pub const SUN: u8 = 1 << 6;

/// on/off cycling, counted in days from the schedule start.
/// e.g. 8 weeks on, 4 weeks off = `Cycle::weeks(8, 4)`.
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cycle {
    pub on_days: u32,
    pub off_days: u32,
}

impl Cycle {
    pub fn days(on_days: u32, off_days: u32) -> Self {
        Cycle { on_days, off_days }
    }

    pub fn weeks(on: u32, off: u32) -> Self {
        Cycle {
            on_days: on * 7,
            off_days: off * 7,
        }
    }

    fn period(&self) -> i64 {
        (self.on_days as i64 + self.off_days as i64) * DAY
    }
}

#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    /// first dose, unix seconds
    pub start: i64,
    pub interval: Interval,
    pub cycle: Option<Cycle>,
    /// no doses at or after this time
    pub end: Option<i64>,
    /// utc offset in seconds, only used to decide the weekday of a dose
    pub utc_offset: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleError {
    ZeroInterval,
    EmptyWeekdays,
    ZeroOnDays,
    EndBeforeStart,
}

impl std::fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            ScheduleError::ZeroInterval => "interval of 0 days",
            ScheduleError::EmptyWeekdays => "no weekdays selected",
            ScheduleError::ZeroOnDays => "cycle has 0 on days",
            ScheduleError::EndBeforeStart => "end is before start",
        };
        f.write_str(s)
    }
}

impl std::error::Error for ScheduleError {}

impl Schedule {
    pub fn new(start: i64, interval: Interval) -> Self {
        Schedule {
            start,
            interval,
            cycle: None,
            end: None,
            utc_offset: 0,
        }
    }

    pub fn with_cycle(mut self, cycle: Cycle) -> Self {
        self.cycle = Some(cycle);
        self
    }

    pub fn with_end(mut self, end: i64) -> Self {
        self.end = Some(end);
        self
    }

    pub fn with_offset(mut self, utc_offset: i64) -> Self {
        self.utc_offset = utc_offset;
        self
    }

    /// invalid schedules never produce doses, this says why.
    pub fn validate(&self) -> Result<(), ScheduleError> {
        match self.interval {
            Interval::EveryDays { days: 0 } => return Err(ScheduleError::ZeroInterval),
            Interval::Weekdays { mask } if mask & 0x7f == 0 => {
                return Err(ScheduleError::EmptyWeekdays)
            }
            _ => {}
        }
        if let Some(c) = self.cycle {
            if c.on_days == 0 {
                return Err(ScheduleError::ZeroOnDays);
            }
        }
        if let Some(end) = self.end {
            if end < self.start {
                return Err(ScheduleError::EndBeforeStart);
            }
        }
        Ok(())
    }

    fn step(&self) -> i64 {
        match self.interval {
            Interval::Daily | Interval::Weekdays { .. } => DAY,
            Interval::EveryDays { days } => days as i64 * DAY,
            Interval::Weekly => WEEK,
        }
    }

    /// is `t` inside an "on" stretch of the cycle (always true without a cycle)
    pub fn is_on(&self, t: i64) -> bool {
        match self.cycle {
            None => true,
            Some(c) => (t - self.start).rem_euclid(c.period()) < c.on_days as i64 * DAY,
        }
    }

    /// due times at or after `from`, in order. may be infinite.
    pub fn occurrences(&self, from: i64) -> Occurrences<'_> {
        let ok = self.validate().is_ok();
        let step = self.step().max(1);
        let k = if from > self.start {
            (from - self.start + step - 1) / step
        } else {
            0
        };
        // if no candidate matched in this many tries, nothing ever will
        // (weekday mask and cycle phase line up again after 7 cycles)
        let period_days = self.cycle.map_or(1, |c| c.period() / DAY);
        let max_misses = 7 * (period_days + 1) * (step / DAY).max(1) + 8;
        Occurrences {
            s: self,
            k,
            step,
            done: !ok,
            max_misses,
        }
    }

    /// due times in `[from, to)`.
    pub fn due_between(&self, from: i64, to: i64) -> Vec<i64> {
        self.occurrences(from).take_while(|&t| t < to).collect()
    }

    /// first due time at or after `now`.
    pub fn next_due(&self, now: i64) -> Option<i64> {
        self.occurrences(now).next()
    }

    /// due times whose grace window `[due - grace, due + grace]` is over by
    /// `now` and has no log in it. each log covers at most one dose.
    pub fn missed(&self, logs: &[i64], now: i64, grace: i64) -> Vec<i64> {
        let grace = grace.max(0);
        let dues = self.due_between(self.start, now - grace + 1);
        let hits = match_logs(&dues, logs, grace);
        dues.into_iter()
            .zip(hits)
            .filter(|(_, hit)| !hit)
            .map(|(d, _)| d)
            .collect()
    }

    /// percent of doses due in `[from, to)` that have a log within `grace`.
    /// `None` when nothing was due.
    pub fn adherence(&self, logs: &[i64], from: i64, to: i64, grace: i64) -> Option<f64> {
        let dues = self.due_between(from, to);
        if dues.is_empty() {
            return None;
        }
        let taken = match_logs(&dues, logs, grace.max(0))
            .iter()
            .filter(|h| **h)
            .count();
        Some(taken as f64 * 100.0 / dues.len() as f64)
    }
}

/// greedy match of sorted due times to logs. taking the earliest usable log
/// for each due is optimal because every window has the same width.
fn match_logs(dues: &[i64], logs: &[i64], grace: i64) -> Vec<bool> {
    let mut logs = logs.to_vec();
    logs.sort_unstable();
    let mut j = 0;
    dues.iter()
        .map(|&d| {
            while j < logs.len() && logs[j] < d - grace {
                j += 1;
            }
            if j < logs.len() && logs[j] <= d + grace {
                j += 1;
                true
            } else {
                false
            }
        })
        .collect()
}

pub struct Occurrences<'a> {
    s: &'a Schedule,
    k: i64,
    step: i64,
    done: bool,
    max_misses: i64,
}

impl Iterator for Occurrences<'_> {
    type Item = i64;

    fn next(&mut self) -> Option<i64> {
        let s = self.s;
        let mut misses = 0;
        while !self.done {
            let t = s.start + self.k * self.step;
            if s.end.is_some_and(|end| t >= end) {
                self.done = true;
                break;
            }
            misses += 1;
            if misses > self.max_misses {
                self.done = true;
                break;
            }
            if let Some(c) = s.cycle {
                if !s.is_on(t) {
                    // jump straight to the next "on" stretch
                    let p = c.period();
                    let next_on = s.start + ((t - s.start).div_euclid(p) + 1) * p;
                    self.k = (next_on - s.start + self.step - 1) / self.step;
                    continue;
                }
            }
            self.k += 1;
            if let Interval::Weekdays { mask } = s.interval {
                if mask & (1 << weekday(t, s.utc_offset)) == 0 {
                    continue;
                }
            }
            return Some(t);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::{utc, HOUR};

    fn jan1() -> i64 {
        utc(2026, 1, 1, 8, 0) // a thursday
    }

    #[test]
    fn daily() {
        let s = Schedule::new(jan1(), Interval::Daily);
        let d = s.due_between(jan1(), jan1() + 7 * DAY);
        assert_eq!(d.len(), 7);
        assert_eq!(d[0], jan1());
        assert_eq!(d[6], jan1() + 6 * DAY);
    }

    #[test]
    fn range_is_half_open_and_before_start_is_empty() {
        let s = Schedule::new(jan1(), Interval::Daily);
        assert!(s.due_between(jan1() - 10 * DAY, jan1()).is_empty());
        assert_eq!(
            s.due_between(jan1() + 1, jan1() + DAY + 1),
            vec![jan1() + DAY]
        );
        assert!(s.due_between(jan1() + 5, jan1() + 5).is_empty());
        assert!(s.due_between(jan1() + 5 * DAY, jan1()).is_empty());
    }

    #[test]
    fn every_three_days_from_middle() {
        let s = Schedule::new(jan1(), Interval::EveryDays { days: 3 });
        let d = s.due_between(jan1() + 4 * DAY, jan1() + 13 * DAY);
        assert_eq!(
            d,
            vec![jan1() + 6 * DAY, jan1() + 9 * DAY, jan1() + 12 * DAY]
        );
    }

    #[test]
    fn weekly() {
        let s = Schedule::new(jan1(), Interval::Weekly);
        assert_eq!(s.due_between(jan1(), jan1() + 365 * DAY).len(), 53);
    }

    #[test]
    fn weekdays_mon_wed_fri() {
        let s = Schedule::new(
            jan1(),
            Interval::Weekdays {
                mask: MON | WED | FRI,
            },
        );
        let d = s.due_between(jan1(), jan1() + 14 * DAY);
        assert_eq!(d.len(), 6);
        for t in &d {
            assert!([0, 2, 4].contains(&weekday(*t, 0)));
        }
        // first is friday jan 2
        assert_eq!(d[0], jan1() + DAY);
    }

    #[test]
    fn weekdays_respect_offset() {
        // 23:00 utc sunday = monday 01:00 in utc+2
        let start = utc(2026, 12, 13, 23, 0);
        let utc_only = Schedule::new(start, Interval::Weekdays { mask: MON });
        let local = utc_only.clone().with_offset(2 * HOUR);
        assert_eq!(utc_only.next_due(start), Some(start + DAY));
        assert_eq!(local.next_due(start), Some(start));
    }

    #[test]
    fn cycle_eight_on_four_off() {
        let s = Schedule::new(jan1(), Interval::Daily).with_cycle(Cycle::weeks(8, 4));
        // one full cycle = 84 days, 56 doses
        assert_eq!(s.due_between(jan1(), jan1() + 84 * DAY).len(), 56);
        // last on day and first off day
        assert!(s.is_on(jan1() + 55 * DAY));
        assert!(!s.is_on(jan1() + 56 * DAY));
        // next dose during the off stretch is the restart
        assert_eq!(s.next_due(jan1() + 60 * DAY), Some(jan1() + 84 * DAY));
        // three years still lines up
        let d = s.due_between(jan1(), jan1() + 3 * 84 * DAY);
        assert_eq!(d.len(), 3 * 56);
    }

    #[test]
    fn cycle_boundary_with_every_other_day() {
        // on 5 days, off 2: doses on day 0, 2, 4, then 8 (day 6 is off), 10 ...
        let s =
            Schedule::new(jan1(), Interval::EveryDays { days: 2 }).with_cycle(Cycle::days(5, 2));
        let d: Vec<i64> = s
            .due_between(jan1(), jan1() + 15 * DAY)
            .iter()
            .map(|t| (t - jan1()) / DAY)
            .collect();
        assert_eq!(d, vec![0, 2, 4, 8, 10, 14]);
    }

    #[test]
    fn degenerate_never_loops_forever() {
        // cycle is on one day out of 7 and that day is always a thursday,
        // but only tuesdays are allowed
        let s =
            Schedule::new(jan1(), Interval::Weekdays { mask: TUE }).with_cycle(Cycle::days(1, 6));
        assert_eq!(s.next_due(jan1()), None);
        assert!(s.due_between(jan1(), jan1() + 400 * DAY).is_empty());
    }

    #[test]
    fn invalid_schedules_are_empty() {
        let bad = [
            Schedule::new(jan1(), Interval::EveryDays { days: 0 }),
            Schedule::new(jan1(), Interval::Weekdays { mask: 0 }),
            Schedule::new(jan1(), Interval::Daily).with_cycle(Cycle::days(0, 3)),
            Schedule::new(jan1(), Interval::Daily).with_end(jan1() - 1),
        ];
        for s in bad {
            assert!(s.validate().is_err());
            assert!(s.due_between(jan1(), jan1() + 30 * DAY).is_empty());
        }
    }

    #[test]
    fn end_is_exclusive() {
        let s = Schedule::new(jan1(), Interval::Daily).with_end(jan1() + 3 * DAY);
        assert_eq!(s.due_between(jan1(), jan1() + 30 * DAY).len(), 3);
        assert_eq!(s.next_due(jan1() + 3 * DAY), None);
    }

    #[test]
    fn leap_day_is_a_normal_day() {
        let start = utc(2028, 2, 27, 9, 0);
        let s = Schedule::new(start, Interval::Daily);
        let d = s.due_between(start, start + 4 * DAY);
        assert_eq!(d[2], utc(2028, 2, 29, 9, 0));
        assert_eq!(d[3], utc(2028, 3, 1, 9, 0));
        // a leap year has 366 daily doses
        let y = utc(2028, 1, 1, 9, 0);
        assert_eq!(
            s.clone().due_between(y, utc(2029, 1, 1, 0, 0)).len(),
            366 - 57
        );
        let full = Schedule::new(y, Interval::Daily);
        assert_eq!(full.due_between(y, utc(2029, 1, 1, 0, 0)).len(), 366);
    }

    #[test]
    fn missed_with_empty_logs() {
        let s = Schedule::new(jan1(), Interval::Daily);
        let now = jan1() + 3 * DAY + HOUR;
        // day 3 is still inside its 2h grace window
        assert_eq!(
            s.missed(&[], now, 2 * HOUR),
            vec![jan1(), jan1() + DAY, jan1() + 2 * DAY]
        );
        // before the first dose nothing is missed
        assert!(s.missed(&[], jan1() - DAY, 2 * HOUR).is_empty());
    }

    #[test]
    fn missed_uses_grace_both_ways() {
        let s = Schedule::new(jan1(), Interval::Daily);
        let logs = [
            jan1() - HOUR,
            jan1() + DAY + 3 * HOUR,
            jan1() + 2 * DAY + HOUR,
        ];
        let now = jan1() + 5 * DAY;
        let m = s.missed(&logs, now, 2 * HOUR);
        assert_eq!(m, vec![jan1() + DAY, jan1() + 3 * DAY, jan1() + 4 * DAY]);
    }

    #[test]
    fn one_log_covers_one_dose() {
        // grace so wide that one log sits in two windows
        let s = Schedule::new(jan1(), Interval::Daily);
        let logs = [jan1() + 12 * HOUR];
        let m = s.missed(&logs, jan1() + 3 * DAY, 20 * HOUR);
        assert_eq!(m, vec![jan1() + DAY, jan1() + 2 * DAY]);
    }

    #[test]
    fn unsorted_logs_are_fine() {
        let s = Schedule::new(jan1(), Interval::Daily);
        let logs = [jan1() + 2 * DAY, jan1(), jan1() + DAY];
        assert!(s.missed(&logs, jan1() + 3 * DAY, HOUR).is_empty());
    }

    #[test]
    fn adherence_percent() {
        let s = Schedule::new(jan1(), Interval::Daily);
        let logs = [jan1(), jan1() + DAY, jan1() + 3 * DAY + 30 * 60];
        let a = s.adherence(&logs, jan1(), jan1() + 4 * DAY, HOUR).unwrap();
        assert!((a - 75.0).abs() < 1e-9);
        assert_eq!(s.adherence(&[], jan1(), jan1() + 4 * DAY, HOUR), Some(0.0));
        assert_eq!(
            s.adherence(&logs, jan1() - 9 * DAY, jan1() - DAY, HOUR),
            None
        );
    }

    #[test]
    fn adherence_ignores_off_weeks() {
        let s = Schedule::new(jan1(), Interval::Daily).with_cycle(Cycle::days(2, 2));
        let logs = [jan1(), jan1() + DAY, jan1() + 4 * DAY, jan1() + 5 * DAY];
        assert_eq!(
            s.adherence(&logs, jan1(), jan1() + 8 * DAY, HOUR),
            Some(100.0)
        );
    }
}
