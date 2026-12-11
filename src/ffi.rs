//! uniffi exports for swift and kotlin. records are passed by value, so
//! anything that changes a vial returns the new vial.

use crate::levels::{self, DoseEvent, LevelPoint, Model};
use crate::schedule::Schedule;
use crate::sites::{RestRules, Site, SiteLog, SiteStatus};
use crate::store::{self, Event, Parsed};
use crate::vial::{self, CompoundDose, Vial, VialError};

// schedule

#[uniffi::export]
pub fn schedule_due_between(schedule: Schedule, from: i64, to: i64) -> Vec<i64> {
    schedule.due_between(from, to)
}

#[uniffi::export]
pub fn schedule_next_due(schedule: Schedule, now: i64) -> Option<i64> {
    schedule.next_due(now)
}

#[uniffi::export]
pub fn schedule_missed(schedule: Schedule, logs: Vec<i64>, now: i64, grace: i64) -> Vec<i64> {
    schedule.missed(&logs, now, grace)
}

#[uniffi::export]
pub fn schedule_adherence(
    schedule: Schedule,
    logs: Vec<i64>,
    from: i64,
    to: i64,
    grace: i64,
) -> Option<f64> {
    schedule.adherence(&logs, from, to, grace)
}

/// why a schedule will never produce doses, or nothing if it's fine
#[uniffi::export]
pub fn schedule_problem(schedule: Schedule) -> Option<String> {
    schedule.validate().err().map(|e| e.to_string())
}

// vial

#[uniffi::export]
pub fn vial_mg_per_ml(vial: Vial) -> f64 {
    vial.mg_per_ml()
}

#[uniffi::export]
pub fn vial_ml_for_compound_mg(vial: Vial, compound: String, mg: f64) -> Option<f64> {
    vial.ml_for_compound_mg(&compound, mg)
}

#[uniffi::export]
pub fn vial_per_compound(vial: Vial, ml: f64) -> Vec<CompoundDose> {
    vial.per_compound(ml)
}

#[uniffi::export]
pub fn vial_draw(vial: Vial, ml: f64, now: i64) -> Result<Vial, VialError> {
    let mut v = vial;
    v.draw(ml, now)?;
    Ok(v)
}

#[uniffi::export]
pub fn vial_doses_left(vial: Vial, dose_ml: f64) -> u32 {
    vial.doses_left(dose_ml)
}

#[uniffi::export]
pub fn vial_runout(vial: Vial, schedule: Schedule, dose_ml: f64, now: i64) -> Option<i64> {
    vial.runout(&schedule, dose_ml, now)
}

#[uniffi::export]
pub fn vial_reorder_at(
    vial: Vial,
    schedule: Schedule,
    dose_ml: f64,
    now: i64,
    lead_days: u32,
) -> Option<i64> {
    vial.reorder_at(&schedule, dose_ml, now, lead_days)
}

#[uniffi::export]
pub fn ml_to_units(ml: f64) -> f64 {
    vial::ml_to_units(ml)
}

#[uniffi::export]
pub fn units_to_ml(units: f64) -> f64 {
    vial::units_to_ml(units)
}

// sites

#[uniffi::export]
pub fn default_rest_rules() -> RestRules {
    RestRules::default()
}

#[uniffi::export]
pub fn sites_suggest_next(log: SiteLog, now: i64, rules: RestRules) -> Option<Site> {
    log.suggest_next(now, &rules)
}

#[uniffi::export]
pub fn sites_status(log: SiteLog, now: i64, rules: RestRules) -> Vec<SiteStatus> {
    log.status(now, &rules)
}

#[uniffi::export]
pub fn site_id(site: Site) -> String {
    site.as_str().to_string()
}

// levels

#[uniffi::export]
pub fn levels_curve(
    model: Model,
    doses: Vec<DoseEvent>,
    from: i64,
    to: i64,
    step: i64,
) -> Vec<LevelPoint> {
    model.curve(&doses, from, to, step)
}

#[uniffi::export]
pub fn levels_curve_values(
    model: Model,
    doses: Vec<DoseEvent>,
    from: i64,
    to: i64,
    step: i64,
) -> Vec<f64> {
    model.curve_values(&doses, from, to, step)
}

#[uniffi::export]
pub fn levels_amount_at(model: Model, doses: Vec<DoseEvent>, t: i64) -> f64 {
    model.amount_at(&doses, t)
}

#[uniffi::export]
pub fn levels_disclaimer() -> String {
    levels::DISCLAIMER.to_string()
}

// store

#[uniffi::export]
pub fn store_parse(text: String) -> Parsed {
    store::parse(&text)
}

#[uniffi::export]
pub fn store_serialize(events: Vec<Event>) -> String {
    store::serialize(&events)
}

/// one line to append to the log file, without the newline
#[uniffi::export]
pub fn store_to_line(event: Event) -> String {
    store::to_line(&event)
}

#[uniffi::export]
pub fn store_dose_events(events: Vec<Event>, compound: String) -> Vec<DoseEvent> {
    store::dose_events(&events, &compound)
}

#[uniffi::export]
pub fn store_site_log(events: Vec<Event>) -> SiteLog {
    store::site_log(&events)
}

#[uniffi::export]
pub fn store_vial_state(events: Vec<Event>, lot: String) -> Option<Vial> {
    store::vial_state(&events, &lot)
}

#[cfg(feature = "encrypt")]
mod crypto_ffi {
    use crate::store::crypto;

    #[derive(Debug, uniffi::Error)]
    #[uniffi(flat_error)]
    pub enum ExportError {
        BadKeyOrNonce,
        Crypto(crypto::CryptoError),
    }

    impl std::fmt::Display for ExportError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                ExportError::BadKeyOrNonce => f.write_str("key must be 32 bytes, nonce 12"),
                ExportError::Crypto(e) => e.fmt(f),
            }
        }
    }

    /// `key` is 32 bytes, `nonce` 12 random bytes, never reused with one key
    #[uniffi::export]
    pub fn store_encrypt_export(
        text: String,
        key: Vec<u8>,
        nonce: Vec<u8>,
    ) -> Result<Vec<u8>, ExportError> {
        let key: [u8; 32] = key.try_into().map_err(|_| ExportError::BadKeyOrNonce)?;
        let nonce: [u8; 12] = nonce.try_into().map_err(|_| ExportError::BadKeyOrNonce)?;
        Ok(crypto::encrypt_export(&text, &key, &nonce))
    }

    #[uniffi::export]
    pub fn store_decrypt_export(data: Vec<u8>, key: Vec<u8>) -> Result<String, ExportError> {
        let key: [u8; 32] = key.try_into().map_err(|_| ExportError::BadKeyOrNonce)?;
        crypto::decrypt_export(&data, &key).map_err(ExportError::Crypto)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::Interval;
    use crate::time::{DAY, HOUR};

    // the exported functions are thin, this just checks they wire through
    #[test]
    fn exports_wire_through() {
        let s = Schedule::new(0, Interval::Daily);
        assert_eq!(schedule_due_between(s.clone(), 0, 3 * DAY).len(), 3);
        assert_eq!(schedule_problem(s.clone()), None);
        let v = Vial::single("a", "x", 5.0, 2.0);
        let v = vial_draw(v, 0.5, 0).unwrap();
        assert_eq!(vial_doses_left(v.clone(), 0.5), 3);
        assert!(vial_draw(v, 5.0, 0).is_err());
        let m = Model::new(DAY as f64, HOUR as f64);
        let d = vec![DoseEvent { at: 0, mg: 1.0 }];
        assert_eq!(levels_curve(m, d.clone(), 0, DAY, HOUR).len(), 25);
        assert_eq!(levels_curve_values(m, d, 0, DAY, HOUR).len(), 25);
        let p = store_parse("1 site_sore site=glute-left\n".into());
        let log = store_site_log(p.events);
        assert_eq!(
            sites_suggest_next(log, 2, default_rest_rules()),
            Some(Site::AbdomenLeft)
        );
    }
}
