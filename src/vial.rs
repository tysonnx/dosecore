//! vials: concentration math, blends, what's left, when it runs out.

use crate::schedule::Schedule;
use crate::time::DAY;

// float slack so 2.0 ml / 0.1 ml is 20 doses, not 19
const EPS: f64 = 1e-9;

/// one ingredient of a vial. a plain vial has one, a blend has several.
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, PartialEq)]
pub struct Compound {
    pub name: String,
    pub mg: f64,
}

/// how much of one compound ends up in a dose.
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, PartialEq)]
pub struct CompoundDose {
    pub name: String,
    pub mg: f64,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, PartialEq)]
pub struct Vial {
    pub lot: String,
    pub compounds: Vec<Compound>,
    /// bacteriostatic water added, ml. volume of the powder is ignored.
    pub water_ml: f64,
    pub expiry: Option<i64>,
    /// ml drawn so far
    pub used_ml: f64,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
#[derive(Debug, Clone, PartialEq)]
pub enum VialError {
    Overdraw { requested_ml: f64, left_ml: f64 },
    InvalidAmount,
    Expired,
}

impl std::fmt::Display for VialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VialError::Overdraw {
                requested_ml,
                left_ml,
            } => write!(f, "asked for {requested_ml} ml, only {left_ml} ml left"),
            VialError::InvalidAmount => f.write_str("amount must be a positive number"),
            VialError::Expired => f.write_str("vial is expired"),
        }
    }
}

impl std::error::Error for VialError {}

/// u-100 insulin syringe: 100 units per ml.
pub fn ml_to_units(ml: f64) -> f64 {
    ml * 100.0
}

pub fn units_to_ml(units: f64) -> f64 {
    units / 100.0
}

fn valid(x: f64) -> bool {
    x.is_finite() && x > 0.0
}

impl Vial {
    pub fn new(lot: &str, compounds: Vec<Compound>, water_ml: f64) -> Self {
        Vial {
            lot: lot.to_string(),
            compounds,
            water_ml,
            expiry: None,
            used_ml: 0.0,
        }
    }

    /// vial with a single compound.
    pub fn single(lot: &str, name: &str, mg: f64, water_ml: f64) -> Self {
        Vial::new(
            lot,
            vec![Compound {
                name: name.to_string(),
                mg,
            }],
            water_ml,
        )
    }

    pub fn with_expiry(mut self, expiry: i64) -> Self {
        self.expiry = Some(expiry);
        self
    }

    pub fn total_mg(&self) -> f64 {
        self.compounds.iter().map(|c| c.mg).sum()
    }

    /// total mg per ml across all compounds. 0 if there's no water.
    pub fn mg_per_ml(&self) -> f64 {
        if valid(self.water_ml) {
            self.total_mg() / self.water_ml
        } else {
            0.0
        }
    }

    pub fn compound_mg_per_ml(&self, name: &str) -> Option<f64> {
        if !valid(self.water_ml) {
            return None;
        }
        self.compounds
            .iter()
            .find(|c| c.name == name)
            .map(|c| c.mg / self.water_ml)
    }

    pub fn remaining_ml(&self) -> f64 {
        (self.water_ml - self.used_ml).max(0.0)
    }

    pub fn remaining_mg(&self) -> f64 {
        self.remaining_ml() * self.mg_per_ml()
    }

    /// volume to draw for `mg` of the whole vial content.
    pub fn ml_for_mg(&self, mg: f64) -> Option<f64> {
        let c = self.mg_per_ml();
        (valid(mg) && valid(c)).then(|| mg / c)
    }

    /// volume to draw for `mg` of one compound in a blend.
    pub fn ml_for_compound_mg(&self, name: &str, mg: f64) -> Option<f64> {
        let c = self.compound_mg_per_ml(name)?;
        (valid(mg) && valid(c)).then(|| mg / c)
    }

    /// u-100 syringe units for `mg` of the whole vial content.
    pub fn units_for_mg(&self, mg: f64) -> Option<f64> {
        self.ml_for_mg(mg).map(ml_to_units)
    }

    /// what each compound contributes to a draw of `ml`.
    pub fn per_compound(&self, ml: f64) -> Vec<CompoundDose> {
        let w = if valid(self.water_ml) {
            self.water_ml
        } else {
            f64::INFINITY
        };
        self.compounds
            .iter()
            .map(|c| CompoundDose {
                name: c.name.clone(),
                mg: c.mg * ml.max(0.0) / w,
            })
            .collect()
    }

    pub fn is_expired(&self, now: i64) -> bool {
        self.expiry.is_some_and(|e| now >= e)
    }

    /// take `ml` out of the vial. refuses to go below empty.
    pub fn draw(&mut self, ml: f64, now: i64) -> Result<(), VialError> {
        if !valid(ml) {
            return Err(VialError::InvalidAmount);
        }
        if self.is_expired(now) {
            return Err(VialError::Expired);
        }
        let left = self.remaining_ml();
        if ml > left + EPS {
            return Err(VialError::Overdraw {
                requested_ml: ml,
                left_ml: left,
            });
        }
        self.used_ml = (self.used_ml + ml).min(self.water_ml);
        Ok(())
    }

    /// whole doses of `dose_ml` still in the vial.
    pub fn doses_left(&self, dose_ml: f64) -> u32 {
        if !valid(dose_ml) {
            return 0;
        }
        ((self.remaining_ml() + EPS) / dose_ml)
            .floor()
            .min(u32::MAX as f64) as u32
    }

    /// due time of the first scheduled dose at or after `now` that this vial
    /// can't cover, because it's empty or expired by then. `None` if the
    /// schedule ends first.
    pub fn runout(&self, schedule: &Schedule, dose_ml: f64, now: i64) -> Option<i64> {
        if !valid(dose_ml) {
            return schedule.next_due(now);
        }
        let left = self.doses_left(dose_ml) as usize;
        schedule
            .occurrences(now)
            .enumerate()
            .find(|&(i, t)| i >= left || self.is_expired(t))
            .map(|(_, t)| t)
    }

    /// when to reorder: `lead_days` before runout.
    pub fn reorder_at(
        &self,
        schedule: &Schedule,
        dose_ml: f64,
        now: i64,
        lead_days: u32,
    ) -> Option<i64> {
        self.runout(schedule, dose_ml, now)
            .map(|t| t - lead_days as i64 * DAY)
    }

    pub fn needs_reorder(
        &self,
        schedule: &Schedule,
        dose_ml: f64,
        now: i64,
        lead_days: u32,
    ) -> bool {
        self.reorder_at(schedule, dose_ml, now, lead_days)
            .is_some_and(|t| now >= t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::{Cycle, Interval};
    use crate::time::utc;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn bpc() -> Vial {
        Vial::single("lot-a1", "bpc-157", 5.0, 2.0)
    }

    #[test]
    fn concentration() {
        let v = bpc();
        assert!(close(v.mg_per_ml(), 2.5));
        // 250 mcg = 0.1 ml = 10 units
        assert!(close(v.ml_for_mg(0.25).unwrap(), 0.1));
        assert!(close(v.units_for_mg(0.25).unwrap(), 10.0));
        assert!(close(units_to_ml(ml_to_units(0.37)), 0.37));
    }

    #[test]
    fn no_water_means_no_math() {
        let v = Vial::single("x", "a", 5.0, 0.0);
        assert_eq!(v.mg_per_ml(), 0.0);
        assert_eq!(v.ml_for_mg(1.0), None);
        assert_eq!(v.compound_mg_per_ml("a"), None);
        assert_eq!(v.doses_left(0.1), 0);
        assert!(v.per_compound(0.1).iter().all(|c| c.mg == 0.0));
    }

    #[test]
    fn bad_dose_amounts() {
        let v = bpc();
        assert_eq!(v.ml_for_mg(0.0), None);
        assert_eq!(v.ml_for_mg(-1.0), None);
        assert_eq!(v.ml_for_mg(f64::NAN), None);
        assert_eq!(v.doses_left(0.0), 0);
        assert_eq!(v.doses_left(f64::NAN), 0);
    }

    #[test]
    fn blend_per_compound() {
        let v = Vial::new(
            "blend-7",
            vec![
                Compound {
                    name: "bpc-157".into(),
                    mg: 5.0,
                },
                Compound {
                    name: "tb-500".into(),
                    mg: 5.0,
                },
                Compound {
                    name: "ghk-cu".into(),
                    mg: 50.0,
                },
            ],
            3.0,
        );
        assert!(close(v.total_mg(), 60.0));
        assert!(close(v.mg_per_ml(), 20.0));
        let ml = v.ml_for_compound_mg("bpc-157", 0.5).unwrap();
        assert!(close(ml, 0.3));
        let parts = v.per_compound(ml);
        assert_eq!(parts.len(), 3);
        assert!(close(parts[0].mg, 0.5));
        assert!(close(parts[1].mg, 0.5));
        assert!(close(parts[2].mg, 5.0));
        assert_eq!(v.ml_for_compound_mg("nope", 1.0), None);
    }

    #[test]
    fn draw_and_overdraw() {
        let mut v = bpc();
        assert_eq!(v.doses_left(0.1), 20);
        for _ in 0..19 {
            v.draw(0.1, 0).unwrap();
        }
        assert_eq!(v.doses_left(0.1), 1);
        let err = v.draw(0.2, 0).unwrap_err();
        assert!(matches!(err, VialError::Overdraw { .. }));
        // failed draw leaves the vial alone
        assert_eq!(v.doses_left(0.1), 1);
        v.draw(0.1, 0).unwrap();
        assert_eq!(v.doses_left(0.1), 0);
        assert!(v.remaining_ml() >= 0.0);
        assert!(v.draw(0.01, 0).is_err());
        assert_eq!(v.draw(-1.0, 0), Err(VialError::InvalidAmount));
    }

    #[test]
    fn expired_vial_refuses_draws() {
        let mut v = bpc().with_expiry(1000);
        assert!(v.draw(0.1, 999).is_ok());
        assert_eq!(v.draw(0.1, 1000), Err(VialError::Expired));
    }

    #[test]
    fn runout_daily() {
        let start = utc(2026, 1, 1, 8, 0);
        let s = Schedule::new(start, Interval::Daily);
        let v = bpc();
        // 20 doses: jan 1..jan 20, first uncovered dose is jan 21
        assert_eq!(v.runout(&s, 0.1, start), Some(utc(2026, 1, 21, 8, 0)));
        assert_eq!(
            v.reorder_at(&s, 0.1, start, 7),
            Some(utc(2026, 1, 14, 8, 0))
        );
        assert!(!v.needs_reorder(&s, 0.1, start, 7));
        // after 13 doses (jan 1..13) the same runout shows up from jan 14
        let mut v = v;
        for i in 0..13 {
            v.draw(0.1, start + i * DAY).unwrap();
        }
        let jan14 = utc(2026, 1, 14, 8, 0);
        assert_eq!(v.runout(&s, 0.1, jan14), Some(utc(2026, 1, 21, 8, 0)));
        assert!(v.needs_reorder(&s, 0.1, jan14, 7));
        assert!(!v.needs_reorder(&s, 0.1, jan14 - 1, 7));
    }

    #[test]
    fn runout_skips_off_weeks() {
        let start = utc(2026, 1, 1, 8, 0);
        let s = Schedule::new(start, Interval::Daily).with_cycle(Cycle::days(10, 5));
        let v = bpc();
        // 10 doses, 5 days off, 10 more doses -> 21st dose on day 30
        assert_eq!(v.runout(&s, 0.1, start), Some(start + 30 * DAY));
    }

    #[test]
    fn runout_by_expiry() {
        let start = utc(2026, 1, 1, 8, 0);
        let s = Schedule::new(start, Interval::Daily);
        let v = bpc().with_expiry(start + 5 * DAY);
        assert_eq!(v.runout(&s, 0.1, start), Some(start + 5 * DAY));
    }

    #[test]
    fn runout_empty_vial_and_ending_schedule() {
        let start = utc(2026, 1, 1, 8, 0);
        let s = Schedule::new(start, Interval::Daily);
        let mut v = bpc();
        v.used_ml = 2.0;
        assert_eq!(v.runout(&s, 0.1, start + 3600), Some(start + DAY));
        let short = s.clone().with_end(start + 5 * DAY);
        assert_eq!(bpc().runout(&short, 0.1, start), None);
    }
}
