//! wasm-bindgen exports. times are js numbers (unix seconds as f64), which is
//! exact for any realistic date. amounts are mg, volumes ml.

use crate::demo;
use crate::levels::{DoseEvent, Model};
use crate::schedule::{Cycle, Interval, Schedule};
use crate::sites::RestRules;
use crate::store::{self, Event};
use crate::vial::{Compound, Vial};
use wasm_bindgen::prelude::*;

fn secs(t: f64) -> i64 {
    t as i64
}

fn times(v: Vec<i64>) -> Vec<f64> {
    v.into_iter().map(|t| t as f64).collect()
}

#[wasm_bindgen(js_name = Schedule)]
pub struct JsSchedule {
    inner: Schedule,
}

#[wasm_bindgen(js_class = Schedule)]
impl JsSchedule {
    /// kind is "daily", "every" (uses `every_days`), "weekly" or "weekdays"
    /// (uses `weekday_mask`, bit 0 = monday).
    #[wasm_bindgen(constructor)]
    pub fn new(
        start: f64,
        kind: &str,
        every_days: u32,
        weekday_mask: u8,
    ) -> Result<JsSchedule, JsError> {
        let interval = match kind {
            "daily" => Interval::Daily,
            "every" => Interval::EveryDays { days: every_days },
            "weekly" => Interval::Weekly,
            "weekdays" => Interval::Weekdays { mask: weekday_mask },
            other => return Err(JsError::new(&format!("unknown interval {other:?}"))),
        };
        let inner = Schedule::new(secs(start), interval);
        inner.validate().map_err(|e| JsError::new(&e.to_string()))?;
        Ok(JsSchedule { inner })
    }

    #[wasm_bindgen(js_name = setCycle)]
    pub fn set_cycle(&mut self, on_days: u32, off_days: u32) {
        self.inner.cycle = Some(Cycle::days(on_days, off_days));
    }

    #[wasm_bindgen(js_name = setEnd)]
    pub fn set_end(&mut self, end: f64) {
        self.inner.end = Some(secs(end));
    }

    #[wasm_bindgen(js_name = setUtcOffset)]
    pub fn set_utc_offset(&mut self, offset_secs: f64) {
        self.inner.utc_offset = secs(offset_secs);
    }

    #[wasm_bindgen(js_name = dueBetween)]
    pub fn due_between(&self, from: f64, to: f64) -> Vec<f64> {
        times(self.inner.due_between(secs(from), secs(to)))
    }

    #[wasm_bindgen(js_name = nextDue)]
    pub fn next_due(&self, now: f64) -> Option<f64> {
        self.inner.next_due(secs(now)).map(|t| t as f64)
    }

    pub fn missed(&self, logs: &[f64], now: f64, grace: f64) -> Vec<f64> {
        let logs: Vec<i64> = logs.iter().map(|t| secs(*t)).collect();
        times(self.inner.missed(&logs, secs(now), secs(grace)))
    }

    /// percent, or undefined when nothing was due
    pub fn adherence(&self, logs: &[f64], from: f64, to: f64, grace: f64) -> Option<f64> {
        let logs: Vec<i64> = logs.iter().map(|t| secs(*t)).collect();
        self.inner
            .adherence(&logs, secs(from), secs(to), secs(grace))
    }
}

#[wasm_bindgen(js_name = Vial)]
pub struct JsVial {
    inner: Vial,
}

#[wasm_bindgen(js_class = Vial)]
impl JsVial {
    #[wasm_bindgen(constructor)]
    pub fn new(lot: &str, water_ml: f64) -> JsVial {
        JsVial {
            inner: Vial::new(lot, Vec::new(), water_ml),
        }
    }

    #[wasm_bindgen(js_name = addCompound)]
    pub fn add_compound(&mut self, name: &str, mg: f64) {
        self.inner.compounds.push(Compound {
            name: name.to_string(),
            mg,
        });
    }

    #[wasm_bindgen(js_name = setExpiry)]
    pub fn set_expiry(&mut self, expiry: f64) {
        self.inner.expiry = Some(secs(expiry));
    }

    #[wasm_bindgen(js_name = setUsedMl)]
    pub fn set_used_ml(&mut self, ml: f64) {
        self.inner.used_ml = ml;
    }

    #[wasm_bindgen(js_name = mgPerMl)]
    pub fn mg_per_ml(&self) -> f64 {
        self.inner.mg_per_ml()
    }

    #[wasm_bindgen(js_name = remainingMl)]
    pub fn remaining_ml(&self) -> f64 {
        self.inner.remaining_ml()
    }

    /// ml to draw for `mg` of one compound
    #[wasm_bindgen(js_name = mlFor)]
    pub fn ml_for(&self, compound: &str, mg: f64) -> Option<f64> {
        self.inner.ml_for_compound_mg(compound, mg)
    }

    /// mg of each compound in a draw of `ml`, same order as added
    #[wasm_bindgen(js_name = perCompoundMg)]
    pub fn per_compound_mg(&self, ml: f64) -> Vec<f64> {
        self.inner.per_compound(ml).iter().map(|c| c.mg).collect()
    }

    pub fn draw(&mut self, ml: f64, now: f64) -> Result<(), JsError> {
        self.inner
            .draw(ml, secs(now))
            .map_err(|e| JsError::new(&e.to_string()))
    }

    #[wasm_bindgen(js_name = dosesLeft)]
    pub fn doses_left(&self, dose_ml: f64) -> u32 {
        self.inner.doses_left(dose_ml)
    }

    pub fn runout(&self, schedule: &JsSchedule, dose_ml: f64, now: f64) -> Option<f64> {
        self.inner
            .runout(&schedule.inner, dose_ml, secs(now))
            .map(|t| t as f64)
    }

    #[wasm_bindgen(js_name = reorderAt)]
    pub fn reorder_at(
        &self,
        schedule: &JsSchedule,
        dose_ml: f64,
        now: f64,
        lead_days: u32,
    ) -> Option<f64> {
        self.inner
            .reorder_at(&schedule.inner, dose_ml, secs(now), lead_days)
            .map(|t| t as f64)
    }
}

/// u-100 syringe units for a volume in ml
#[wasm_bindgen(js_name = mlToUnits)]
pub fn ml_to_units(ml: f64) -> f64 {
    crate::vial::ml_to_units(ml)
}

/// estimated mg in the body at `from`, `from + step`, ... `to`.
/// an estimate, not medical advice.
#[wasm_bindgen(js_name = levelCurve)]
pub fn level_curve(
    dose_times: &[f64],
    dose_mg: &[f64],
    half_life_secs: f64,
    absorption_half_life_secs: f64,
    from: f64,
    to: f64,
    step: f64,
) -> Vec<f64> {
    let doses: Vec<DoseEvent> = dose_times
        .iter()
        .zip(dose_mg)
        .map(|(t, mg)| DoseEvent {
            at: secs(*t),
            mg: *mg,
        })
        .collect();
    Model::new(half_life_secs, absorption_half_life_secs).curve_values(
        &doses,
        secs(from),
        secs(to),
        secs(step),
    )
}

/// a parsed log file.
#[wasm_bindgen(js_name = Log)]
pub struct JsLog {
    events: Vec<Event>,
    errors: Vec<String>,
}

#[wasm_bindgen(js_class = Log)]
impl JsLog {
    #[wasm_bindgen(constructor)]
    pub fn new(text: &str) -> JsLog {
        let p = store::parse(text);
        JsLog {
            events: p.events,
            errors: p
                .errors
                .iter()
                .map(|e| format!("line {}: {}", e.line, e.reason))
                .collect(),
        }
    }

    #[wasm_bindgen(getter)]
    pub fn length(&self) -> usize {
        self.events.len()
    }

    /// "line 3: missing mg" for every skipped line
    pub fn errors(&self) -> Vec<String> {
        self.errors.clone()
    }

    #[wasm_bindgen(js_name = doseTimes)]
    pub fn dose_times(&self, compound: &str) -> Vec<f64> {
        times(store::dose_times(&self.events, compound))
    }

    #[wasm_bindgen(js_name = doseMg)]
    pub fn dose_mg(&self, compound: &str) -> Vec<f64> {
        store::dose_events(&self.events, compound)
            .iter()
            .map(|d| d.mg)
            .collect()
    }

    #[wasm_bindgen(js_name = nextSite)]
    pub fn next_site(&self, now: f64) -> Option<String> {
        store::site_log(&self.events)
            .suggest_next(secs(now), &RestRules::default())
            .map(|s| s.as_str().to_string())
    }

    /// the vial for `lot` as of now (refill minus later doses)
    pub fn vial(&self, lot: &str) -> Option<JsVial> {
        store::vial_state(&self.events, lot).map(|inner| JsVial { inner })
    }

    #[wasm_bindgen(js_name = toText)]
    pub fn to_text(&self) -> String {
        store::serialize(&self.events)
    }
}

#[wasm_bindgen(js_name = sampleLog)]
pub fn sample_log(now: f64) -> String {
    demo::sample_log(secs(now))
}

/// the same text report the cli prints, for the given log text.
#[wasm_bindgen(js_name = demoReport)]
pub fn demo_report(log_text: &str, now: f64) -> String {
    let now = secs(now);
    demo::report_from_log(log_text, &demo::sample_protocols(now), now)
}

#[wasm_bindgen(js_name = demoCompounds)]
pub fn demo_compounds(now: f64) -> Vec<String> {
    demo::sample_protocols(secs(now))
        .into_iter()
        .map(|p| p.compound)
        .collect()
}

/// estimated level samples for demo compound `index`, using the log text.
#[wasm_bindgen(js_name = demoLevels)]
pub fn demo_levels(
    log_text: &str,
    index: usize,
    now: f64,
    from: f64,
    to: f64,
    step: f64,
) -> Vec<f64> {
    let now = secs(now);
    let protocols = demo::sample_protocols(now);
    let Some(p) = protocols.get(index) else {
        return Vec::new();
    };
    let events = store::parse(log_text).events;
    demo::level_values(p, &events, now, secs(from), secs(to), secs(step))
}

#[wasm_bindgen]
pub fn disclaimer() -> String {
    crate::levels::DISCLAIMER.to_string()
}
