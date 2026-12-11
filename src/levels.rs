//! estimated amount in the body over time.
//!
//! this is an estimate from a textbook one-compartment model with first-order
//! absorption (the bateman equation). real levels depend on the person, the
//! product and a lot more. not medical advice.

use std::f64::consts::LN_2;

pub const DISCLAIMER: &str =
    "estimated levels from a simple pharmacokinetic model. not medical advice.";

#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Model {
    /// elimination half-life, seconds
    pub half_life_secs: f64,
    /// absorption half-life, seconds. 0 means instant (straight into the body)
    pub absorption_half_life_secs: f64,
    /// fraction of a dose that's absorbed, 0..=1
    pub bioavailability: f64,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoseEvent {
    pub at: i64,
    pub mg: f64,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelPoint {
    pub t: i64,
    /// estimated mg in the body
    pub amount: f64,
}

/// amount moved from depot to body over `dt` per mg in the depot:
/// ka / (ka - ke) * (e^-ke*dt - e^-ka*dt).
/// at ka == ke this is 0/0, so near there use the series of the same thing.
fn transfer(ka: f64, ke: f64, dt: f64) -> f64 {
    let ec = (-ke * dt).exp();
    let x = (ka - ke) * dt;
    if x.abs() < 1e-6 {
        ka * dt * ec * (1.0 - x / 2.0 + x * x / 6.0)
    } else {
        ka * (ec - (-ka * dt).exp()) / (ka - ke)
    }
}

/// depot (not absorbed yet) and body amounts.
#[derive(Clone, Copy)]
struct State {
    depot: f64,
    body: f64,
}

/// how the state moves over one fixed time span.
#[derive(Clone, Copy)]
struct Step {
    depot_keep: f64,
    body_keep: f64,
    move_to_body: f64,
}

impl Step {
    fn new(ka: Option<f64>, ke: f64, dt: f64) -> Self {
        match ka {
            Some(ka) => Step {
                depot_keep: (-ka * dt).exp(),
                body_keep: (-ke * dt).exp(),
                move_to_body: transfer(ka, ke, dt),
            },
            None => Step {
                depot_keep: 0.0,
                body_keep: (-ke * dt).exp(),
                move_to_body: 0.0,
            },
        }
    }

    fn apply(&self, s: &mut State) {
        s.body = s.body * self.body_keep + s.depot * self.move_to_body;
        s.depot *= self.depot_keep;
    }
}

impl Model {
    pub fn new(half_life_secs: f64, absorption_half_life_secs: f64) -> Self {
        Model {
            half_life_secs,
            absorption_half_life_secs,
            bioavailability: 1.0,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.half_life_secs.is_finite()
            && self.half_life_secs > 0.0
            && self.absorption_half_life_secs.is_finite()
            && self.absorption_half_life_secs >= 0.0
            && (0.0..=1.0).contains(&self.bioavailability)
    }

    fn ke(&self) -> f64 {
        LN_2 / self.half_life_secs
    }

    fn ka(&self) -> Option<f64> {
        (self.absorption_half_life_secs > 0.0).then(|| LN_2 / self.absorption_half_life_secs)
    }

    fn add_dose(&self, s: &mut State, mg: f64) {
        let mg = mg * self.bioavailability;
        if self.ka().is_some() {
            s.depot += mg;
        } else {
            s.body += mg;
        }
    }

    /// estimated amount at time `t`, summing every dose directly.
    /// fine for one point, use `curve` for many.
    pub fn amount_at(&self, doses: &[DoseEvent], t: i64) -> f64 {
        if !self.is_valid() {
            return 0.0;
        }
        let (ke, ka) = (self.ke(), self.ka());
        doses
            .iter()
            .filter(|d| usable(d) && d.at <= t)
            .map(|d| {
                let dt = (t - d.at) as f64;
                let per_mg = match ka {
                    Some(ka) => transfer(ka, ke, dt),
                    None => (-ke * dt).exp(),
                };
                d.mg * self.bioavailability * per_mg
            })
            .sum()
    }

    /// estimated amount at `from`, `from + step`, ... up to and including `to`.
    /// doses before `from` still count. a dose at exactly a sample time is
    /// included in that sample.
    pub fn curve(&self, doses: &[DoseEvent], from: i64, to: i64, step: i64) -> Vec<LevelPoint> {
        self.sample(doses, from, to, step, |t, amount| LevelPoint { t, amount })
    }

    /// same as `curve` but only the amounts. sample `i` is at `from + i * step`.
    pub fn curve_values(&self, doses: &[DoseEvent], from: i64, to: i64, step: i64) -> Vec<f64> {
        self.sample(doses, from, to, step, |_, amount| amount)
    }

    fn sample<T>(
        &self,
        doses: &[DoseEvent],
        from: i64,
        to: i64,
        step: i64,
        point: impl Fn(i64, f64) -> T,
    ) -> Vec<T> {
        if !self.is_valid() || step <= 0 || to < from {
            return Vec::new();
        }
        let mut doses: Vec<DoseEvent> = doses.iter().copied().filter(usable).collect();
        doses.sort_by_key(|d| d.at);

        let (ke, ka) = (self.ke(), self.ka());
        let fixed = Step::new(ka, ke, step as f64);
        let mut s = State {
            depot: 0.0,
            body: 0.0,
        };
        let mut ts = doses.first().map_or(from, |d| d.at.min(from));
        let mut j = 0;

        // take in every dose up to the sample time `t`, then land on `t`
        // doses tend to land at the same offset every time, so remember the
        // last odd-sized step instead of redoing the exps
        let mut last: Option<(i64, Step)> = None;
        let mut advance = |s: &mut State, dt: i64| {
            if dt == 0 {
                return;
            }
            if dt == step {
                return fixed.apply(s);
            }
            match last {
                Some((d, st)) if d == dt => st.apply(s),
                _ => {
                    let st = Step::new(ka, ke, dt as f64);
                    st.apply(s);
                    last = Some((dt, st));
                }
            }
        };
        let mut catch_up = |s: &mut State, ts: &mut i64, j: &mut usize, t: i64| {
            while *j < doses.len() && doses[*j].at <= t {
                let d = doses[*j];
                advance(s, d.at - *ts);
                *ts = d.at;
                self.add_dose(s, d.mg);
                *j += 1;
            }
            advance(s, t - *ts);
            *ts = t;
        };

        let n = ((to - from) / step + 1) as usize;
        let mut out = Vec::with_capacity(n);
        catch_up(&mut s, &mut ts, &mut j, from);
        out.push(point(from, s.body));
        let mut tables = Tables::new();
        let mut i = 1;
        while i < n {
            // samples before `stop` have no new dose, so each one is a plain
            // function of the current state and doesn't depend on the last
            let stop = match doses.get(j) {
                None => n,
                Some(d) => ((d.at - from + step - 1) / step).clamp(i as i64, n as i64) as usize,
            };
            if stop > i {
                // long gaps go in chunks so the tables stay small
                let m = (stop - i).min(CHUNK);
                tables.grow(m, &fixed);
                let (body, depot) = (s.body, s.depot);
                let mut t = ts;
                out.extend(
                    tables.body_keep[1..=m]
                        .iter()
                        .zip(&tables.moved[1..=m])
                        .map(|(e, mv)| {
                            t += step;
                            point(t, body * e + depot * mv)
                        }),
                );
                s.body = body * tables.body_keep[m] + depot * tables.moved[m];
                s.depot = depot * tables.depot_keep[m];
                ts += m as i64 * step;
                i += m;
            } else {
                let t = from + i as i64 * step;
                catch_up(&mut s, &mut ts, &mut j, t);
                out.push(point(t, s.body));
                i += 1;
            }
        }
        out
    }
}

const CHUNK: usize = 256;

/// state after k fixed steps, starting from 1 mg in the body (`body_keep`)
/// or 1 mg in the depot (`depot_keep` left there, `moved` now in the body).
struct Tables {
    body_keep: Vec<f64>,
    depot_keep: Vec<f64>,
    moved: Vec<f64>,
}

impl Tables {
    fn new() -> Self {
        let mut t = Tables {
            body_keep: Vec::with_capacity(CHUNK + 1),
            depot_keep: Vec::with_capacity(CHUNK + 1),
            moved: Vec::with_capacity(CHUNK + 1),
        };
        t.body_keep.push(1.0);
        t.depot_keep.push(1.0);
        t.moved.push(0.0);
        t
    }

    fn grow(&mut self, k: usize, step: &Step) {
        while self.body_keep.len() <= k {
            let last = self.body_keep.len() - 1;
            self.body_keep.push(self.body_keep[last] * step.body_keep);
            self.moved.push(
                self.moved[last] * step.body_keep + self.depot_keep[last] * step.move_to_body,
            );
            self.depot_keep
                .push(self.depot_keep[last] * step.depot_keep);
        }
    }
}

fn usable(d: &DoseEvent) -> bool {
    d.mg.is_finite() && d.mg > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::{DAY, HOUR};

    fn rel_close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1e-12)
    }

    #[test]
    fn instant_absorption_halves_each_half_life() {
        let m = Model::new(10.0 * HOUR as f64, 0.0);
        let d = [DoseEvent { at: 0, mg: 8.0 }];
        assert!(rel_close(m.amount_at(&d, 0), 8.0, 1e-12));
        assert!(rel_close(m.amount_at(&d, 10 * HOUR), 4.0, 1e-12));
        assert!(rel_close(m.amount_at(&d, 30 * HOUR), 1.0, 1e-12));
        assert_eq!(m.amount_at(&d, -1), 0.0);
    }

    #[test]
    fn bateman_peak_time() {
        let m = Model::new(24.0 * HOUR as f64, 2.0 * HOUR as f64);
        let (ka, ke) = (m.ka().unwrap(), m.ke());
        let tmax = (ka / ke).ln() / (ka - ke);
        let d = [DoseEvent { at: 0, mg: 1.0 }];
        let peak = m.amount_at(&d, tmax as i64);
        assert!(peak > m.amount_at(&d, tmax as i64 - 600));
        assert!(peak > m.amount_at(&d, tmax as i64 + 600));
    }

    #[test]
    fn equal_rates_no_nan() {
        let h = 6.0 * HOUR as f64;
        let m = Model::new(h, h);
        let k = LN_2 / h;
        let d = [DoseEvent { at: 0, mg: 1.0 }];
        // limit is k * t * e^(-k t), peak 1/e at t = 1/k
        let tpeak = (1.0 / k).round() as i64;
        let a = m.amount_at(&d, tpeak);
        assert!(a.is_finite());
        assert!(rel_close(a, (-1.0f64).exp(), 1e-6));
        let c = m.curve(&d, 0, 10 * DAY, HOUR);
        assert!(c.iter().all(|p| p.amount.is_finite() && p.amount >= 0.0));
    }

    #[test]
    fn nearly_equal_rates_are_continuous() {
        let h = 6.0 * HOUR as f64;
        let d = [DoseEvent { at: 0, mg: 1.0 }];
        let exact = Model::new(h, h).amount_at(&d, 5 * HOUR);
        for eps in [1e-12, 1e-9, 1e-7, 1e-5] {
            let near = Model::new(h, h * (1.0 + eps)).amount_at(&d, 5 * HOUR);
            assert!(rel_close(near, exact, 1e-4), "eps {eps}: {near} vs {exact}");
        }
    }

    #[test]
    fn slow_absorption_and_fast_elimination_dont_overflow() {
        // ka << ke, large dt
        let m = Model::new(60.0, 3.0 * DAY as f64);
        let d = [DoseEvent { at: 0, mg: 100.0 }];
        let c = m.curve(&d, 0, 60 * DAY, DAY);
        assert!(c.iter().all(|p| p.amount.is_finite() && p.amount >= 0.0));
        assert!(m.amount_at(&d, 365 * DAY).is_finite());
    }

    #[test]
    fn curve_matches_direct_sum() {
        let doses: Vec<DoseEvent> = (0..30)
            .map(|i| DoseEvent {
                at: i * 3 * DAY + (i % 4) * 1234,
                mg: 0.25 + (i % 3) as f64 * 0.1,
            })
            .collect();
        let models = [
            Model::new(36.0 * HOUR as f64, 4.0 * HOUR as f64),
            Model::new(4.0 * HOUR as f64, 36.0 * HOUR as f64),
            Model::new(8.0 * HOUR as f64, 8.0 * HOUR as f64),
            Model::new(5.0 * DAY as f64, 0.0),
        ];
        for m in models {
            let c = m.curve(&doses, 5 * DAY, 100 * DAY, 3 * HOUR + 7);
            assert!(!c.is_empty());
            for p in &c {
                let direct = m.amount_at(&doses, p.t);
                assert!(
                    (p.amount - direct).abs() < 1e-9,
                    "{m:?} t={} {} vs {}",
                    p.t,
                    p.amount,
                    direct
                );
            }
        }
    }

    #[test]
    fn values_match_points() {
        let m = Model::new(DAY as f64, HOUR as f64);
        let d = [
            DoseEvent { at: 0, mg: 1.0 },
            DoseEvent {
                at: 30 * HOUR + 5,
                mg: 2.0,
            },
        ];
        let pts = m.curve(&d, -HOUR, 5 * DAY, 1800);
        let vals = m.curve_values(&d, -HOUR, 5 * DAY, 1800);
        assert_eq!(pts.len(), vals.len());
        for (i, (p, v)) in pts.iter().zip(&vals).enumerate() {
            assert_eq!(p.t, -HOUR + i as i64 * 1800);
            assert_eq!(p.amount, *v);
        }
    }

    #[test]
    fn long_gaps_cross_chunks() {
        // more than CHUNK samples between doses
        let m = Model::new(30.0 * DAY as f64, 2.0 * HOUR as f64);
        let d = [
            DoseEvent { at: 0, mg: 1.0 },
            DoseEvent {
                at: 40 * DAY + 77,
                mg: 1.0,
            },
        ];
        for p in m.curve(&d, 0, 90 * DAY, 600) {
            assert!((p.amount - m.amount_at(&d, p.t)).abs() < 1e-9);
        }
    }

    #[test]
    fn curve_shape_and_bounds() {
        let m = Model::new(DAY as f64, HOUR as f64);
        let d = [DoseEvent { at: 0, mg: 1.0 }];
        let c = m.curve(&d, 0, 10 * DAY, HOUR);
        assert_eq!(c.len(), 241);
        assert_eq!(c[0].t, 0);
        assert_eq!(c.last().unwrap().t, 10 * DAY);
        // `to` not on the grid: stop before it
        assert_eq!(m.curve(&d, 0, 90, 60).len(), 2);
        assert_eq!(m.curve(&d, 0, 0, 60).len(), 1);
    }

    #[test]
    fn doses_before_window_count() {
        let m = Model::new(DAY as f64, 0.0);
        let d = [DoseEvent { at: -DAY, mg: 2.0 }];
        let c = m.curve(&d, 0, DAY, DAY);
        assert!(rel_close(c[0].amount, 1.0, 1e-12));
        assert!(rel_close(c[1].amount, 0.5, 1e-12));
    }

    #[test]
    fn empty_and_invalid_inputs() {
        let m = Model::new(DAY as f64, HOUR as f64);
        assert!(m.curve(&[], 0, DAY, HOUR).iter().all(|p| p.amount == 0.0));
        let d = [DoseEvent { at: 0, mg: 1.0 }];
        assert!(m.curve(&d, 0, DAY, 0).is_empty());
        assert!(m.curve(&d, 0, DAY, -5).is_empty());
        assert!(m.curve(&d, DAY, 0, HOUR).is_empty());
        let bad = [
            Model::new(0.0, HOUR as f64),
            Model::new(-1.0, HOUR as f64),
            Model::new(f64::NAN, HOUR as f64),
            Model::new(DAY as f64, -1.0),
            Model {
                bioavailability: 1.5,
                ..m
            },
        ];
        for b in bad {
            assert!(b.curve(&d, 0, DAY, HOUR).is_empty());
            assert_eq!(b.amount_at(&d, HOUR), 0.0);
        }
        // junk doses are dropped, not turned into nan
        let junk = [
            DoseEvent {
                at: 0,
                mg: f64::NAN,
            },
            DoseEvent { at: 0, mg: -3.0 },
            DoseEvent { at: 0, mg: 1.0 },
        ];
        let c = m.curve(&junk, 0, DAY, HOUR);
        assert!(c.iter().all(|p| p.amount.is_finite()));
        assert!((c[5].amount - m.amount_at(&d, c[5].t)).abs() < 1e-12);
    }

    #[test]
    fn bioavailability_scales_linearly() {
        let full = Model::new(DAY as f64, HOUR as f64);
        let half = Model {
            bioavailability: 0.5,
            ..full
        };
        let d = [DoseEvent { at: 0, mg: 1.0 }];
        let t = 7 * HOUR;
        assert!(rel_close(
            half.amount_at(&d, t),
            full.amount_at(&d, t) * 0.5,
            1e-12
        ));
    }

    #[test]
    fn unsorted_doses() {
        let m = Model::new(DAY as f64, HOUR as f64);
        let d = [
            DoseEvent {
                at: 2 * DAY,
                mg: 1.0,
            },
            DoseEvent { at: 0, mg: 1.0 },
            DoseEvent { at: DAY, mg: 1.0 },
        ];
        let c = m.curve(&d, 0, 4 * DAY, HOUR);
        for p in c {
            assert!((p.amount - m.amount_at(&d, p.t)).abs() < 1e-12);
        }
    }
}
