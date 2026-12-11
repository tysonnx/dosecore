//! sample data + text report, used by the cli and the web page.
//! numbers are made up, not dosing guidance.

use crate::levels::{DoseEvent, Model, DISCLAIMER};
use crate::schedule::{Cycle, Interval, Schedule, MON};
use crate::sites::{RestRules, Site, SiteLog, SiteStatus};
use crate::store::{self, Event, LineError, Parsed};
use crate::time::{fmt_date, fmt_datetime, weekday, DAY, HOUR};
use crate::vial::{ml_to_units, Compound, CompoundDose, Vial};
use std::fmt::Write;

#[derive(Debug, Clone)]
pub struct Protocol {
    pub compound: String,
    pub dose_mg: f64,
    pub schedule: Schedule,
    pub model: Model,
    pub lot: String,
}

pub const GRACE: i64 = 2 * HOUR;
pub const REORDER_LEAD_DAYS: u32 = 5;

fn day_start(t: i64) -> i64 {
    t.div_euclid(DAY) * DAY
}

pub fn sample_protocols(now: i64) -> Vec<Protocol> {
    let today = day_start(now);
    // a monday 3+ weeks back
    let mut monday = today - 21 * DAY;
    while weekday(monday, 0) != 0 {
        monday -= DAY;
    }
    vec![
        Protocol {
            compound: "bpc-157".into(),
            dose_mg: 0.25,
            schedule: Schedule::new(today - 20 * DAY + 8 * HOUR, Interval::Daily)
                .with_cycle(Cycle::weeks(8, 4)),
            model: Model::new(6.0 * HOUR as f64, 0.5 * HOUR as f64),
            lot: "bt-2611".into(),
        },
        Protocol {
            compound: "semaglutide".into(),
            dose_mg: 0.5,
            schedule: Schedule::new(monday + 9 * HOUR, Interval::Weekdays { mask: MON }),
            model: Model::new(165.0 * HOUR as f64, 20.0 * HOUR as f64),
            lot: "sg-2609".into(),
        },
    ]
}

// skips a couple of bpc doses and marks a site sore so the report has something to show
pub fn sample_log(now: i64) -> String {
    let protocols = sample_protocols(now);
    let mut events = vec![
        Event::Refill {
            at: protocols[0].schedule.start - HOUR,
            lot: protocols[0].lot.clone(),
            compounds: vec![
                Compound {
                    name: "bpc-157".into(),
                    mg: 10.0,
                },
                Compound {
                    name: "tb-500".into(),
                    mg: 10.0,
                },
            ],
            water_ml: 2.0,
            expiry: Some(protocols[0].schedule.start + 60 * DAY),
        },
        Event::Refill {
            at: protocols[1].schedule.start - HOUR,
            lot: protocols[1].lot.clone(),
            compounds: vec![Compound {
                name: "semaglutide".into(),
                mg: 5.0,
            }],
            water_ml: 2.0,
            expiry: Some(protocols[1].schedule.start + 90 * DAY),
        },
    ];
    let mut doses: Vec<(i64, usize)> = Vec::new();
    for (pi, p) in protocols.iter().enumerate() {
        for (i, t) in p
            .schedule
            .due_between(p.schedule.start, now)
            .into_iter()
            .enumerate()
        {
            if pi == 0 && (i == 6 || i == 15) {
                continue;
            }
            doses.push((t + ((i as i64 * 37) % 50 - 20) * 60, pi));
        }
    }
    doses.sort();
    let rules = RestRules::default();
    let mut sites = SiteLog::new();
    for (t, pi) in doses {
        let p = &protocols[pi];
        let site = sites.suggest_next(t, &rules);
        if let Some(s) = site {
            sites.record_use(s, t);
        }
        events.push(Event::Dose {
            at: t,
            compound: p.compound.clone(),
            mg: p.dose_mg,
            site,
            lot: Some(p.lot.clone()),
        });
    }
    events.push(Event::SiteSore {
        at: now - DAY,
        site: Site::ThighLeft,
    });
    events.push(Event::Note {
        at: now - DAY,
        text: "left thigh a bit red".into(),
    });
    events.sort_by_key(|e| e.at());
    store::serialize(&events)
}

const RAMP: &[u8] = b"_.-:=+*#%@";

// each column = max of its bucket
pub fn sparkline(values: &[f64], width: usize, top: f64) -> String {
    if values.is_empty() || width == 0 {
        return String::new();
    }
    let width = width.min(values.len());
    (0..width)
        .map(|c| {
            let a = c * values.len() / width;
            let b = ((c + 1) * values.len() / width).max(a + 1);
            let v = values[a..b].iter().cloned().fold(0.0, f64::max);
            let i = if top > 0.0 {
                ((v / top) * (RAMP.len() - 1) as f64).round() as usize
            } else {
                0
            };
            RAMP[i.min(RAMP.len() - 1)] as char
        })
        .collect()
}

// logged doses up to now, then assume the schedule gets followed
pub fn level_values(
    p: &Protocol,
    events: &[Event],
    now: i64,
    from: i64,
    to: i64,
    step: i64,
) -> Vec<f64> {
    let mut doses: Vec<DoseEvent> = store::dose_events(events, &p.compound)
        .into_iter()
        .filter(|d| d.at <= now)
        .collect();
    doses.extend(
        p.schedule
            .due_between(now + 1, to + 1)
            .into_iter()
            .map(|at| DoseEvent { at, mg: p.dose_mg }),
    );
    p.model.curve_values(&doses, from, to, step)
}

pub fn report(now: i64) -> String {
    report_from_log(&sample_log(now), &sample_protocols(now), now)
}

/// one dose due soon. ml is set when the vial for its lot is known;
/// parts only for blends.
#[derive(Debug, Clone)]
pub struct Upcoming {
    pub at: i64,
    pub compound: String,
    pub mg: f64,
    pub ml: Option<f64>,
    pub parts: Vec<CompoundDose>,
}

/// adherence over the last 14 days, missed doses in that window
#[derive(Debug, Clone)]
pub struct Adherence {
    pub compound: String,
    pub percent: Option<f64>,
    pub missed: Vec<i64>,
}

#[derive(Debug, Clone)]
pub struct VialRow {
    pub compound: String,
    pub lot: String,
    pub vial: Option<Vial>,
    pub dose_ml: Option<f64>,
    pub doses_left: u32,
    pub runout: Option<i64>,
    pub reorder: Option<i64>,
}

/// everything the report shows, as data. the web page renders this.
#[derive(Debug, Clone)]
pub struct Summary {
    pub now: i64,
    pub events: usize,
    pub errors: Vec<LineError>,
    pub upcoming: Vec<Upcoming>,
    pub adherence: Vec<Adherence>,
    pub vials: Vec<VialRow>,
    pub next_site: Option<Site>,
    pub sites: Vec<SiteStatus>,
}

pub fn summarize(parsed: &Parsed, protocols: &[Protocol], now: i64) -> Summary {
    let ev = &parsed.events;

    let mut upcoming = Vec::new();
    for p in protocols {
        let vial = store::vial_state(ev, &p.lot);
        let draw = vial.as_ref().and_then(|v| {
            v.ml_for_compound_mg(&p.compound, p.dose_mg)
                .map(|ml| (v, ml))
        });
        for at in p.schedule.due_between(now, now + 7 * DAY) {
            upcoming.push(Upcoming {
                at,
                compound: p.compound.clone(),
                mg: p.dose_mg,
                ml: draw.map(|(_, ml)| ml),
                parts: match draw {
                    Some((v, ml)) if v.compounds.len() > 1 => v.per_compound(ml),
                    _ => Vec::new(),
                },
            });
        }
    }
    upcoming.sort_by_key(|u| u.at);

    let adherence = protocols
        .iter()
        .map(|p| {
            let logs = store::dose_times(ev, &p.compound);
            Adherence {
                compound: p.compound.clone(),
                percent: p
                    .schedule
                    .adherence(&logs, now - 14 * DAY, now - GRACE, GRACE),
                missed: p
                    .schedule
                    .missed(&logs, now, GRACE)
                    .into_iter()
                    .filter(|t| *t >= now - 14 * DAY)
                    .collect(),
            }
        })
        .collect();

    let vials = protocols
        .iter()
        .map(|p| {
            let vial = store::vial_state(ev, &p.lot);
            let dose_ml = vial
                .as_ref()
                .and_then(|v| v.ml_for_compound_mg(&p.compound, p.dose_mg));
            let (doses_left, runout, reorder) = match (&vial, dose_ml) {
                (Some(v), Some(ml)) => (
                    v.doses_left(ml),
                    v.runout(&p.schedule, ml, now),
                    v.reorder_at(&p.schedule, ml, now, REORDER_LEAD_DAYS),
                ),
                _ => (0, None, None),
            };
            VialRow {
                compound: p.compound.clone(),
                lot: p.lot.clone(),
                vial,
                dose_ml,
                doses_left,
                runout,
                reorder,
            }
        })
        .collect();

    let rules = RestRules::default();
    let sites = store::site_log(ev);
    Summary {
        now,
        events: ev.len(),
        errors: parsed.errors.clone(),
        upcoming,
        adherence,
        vials,
        next_site: sites.suggest_next(now, &rules),
        sites: sites.status(now, &rules),
    }
}

pub fn report_from_log(log_text: &str, protocols: &[Protocol], now: i64) -> String {
    let parsed = store::parse(log_text);
    let ev = &parsed.events;
    let s = summarize(&parsed, protocols, now);
    let mut o = String::new();
    let _ = writeln!(o, "dosecore demo, now {} utc", fmt_datetime(now, 0));
    let _ = writeln!(
        o,
        "loaded {} events, {} bad lines skipped",
        s.events,
        s.errors.len()
    );

    let _ = writeln!(o, "\nnext 7 days");
    for u in &s.upcoming {
        let _ = write!(
            o,
            "  {}  {:<12} {:>5} mg",
            fmt_datetime(u.at, 0),
            u.compound,
            u.mg
        );
        if let Some(ml) = u.ml {
            let _ = write!(o, "  {ml:.2} ml = {:.0} units", ml_to_units(ml));
            if !u.parts.is_empty() {
                let parts: Vec<String> = u
                    .parts
                    .iter()
                    .map(|c| format!("{} {:.2} mg", c.name, c.mg))
                    .collect();
                let _ = write!(o, "  ({})", parts.join(" + "));
            }
        }
        o.push('\n');
    }
    if s.upcoming.is_empty() {
        let _ = writeln!(o, "  nothing due");
    }

    let _ = writeln!(o, "\nlast 14 days");
    for a in &s.adherence {
        let adh = a.percent.map_or("n/a".to_string(), |p| format!("{p:.0}%"));
        let missed = if a.missed.is_empty() {
            "none".to_string()
        } else {
            let days: Vec<String> = a.missed.iter().map(|t| fmt_date(*t, 0)).collect();
            days.join(", ")
        };
        let _ = writeln!(
            o,
            "  {:<12} adherence {:>4}  missed: {}",
            a.compound, adh, missed
        );
    }

    let _ = writeln!(o, "\nvials");
    for r in &s.vials {
        let Some(v) = &r.vial else {
            let _ = writeln!(o, "  {:<12} no vial for lot {}", r.compound, r.lot);
            continue;
        };
        if r.dose_ml.is_none() {
            continue;
        }
        let _ = write!(
            o,
            "  {:<12} lot {}  {:.2} ml left, {} dose{}",
            r.compound,
            v.lot,
            v.remaining_ml(),
            r.doses_left,
            if r.doses_left == 1 { "" } else { "s" }
        );
        match r.runout {
            Some(t) => {
                let _ = write!(o, ", runs out {}", fmt_date(t, 0));
            }
            None => o.push_str(", outlasts the schedule"),
        }
        if let Some(t) = r.reorder {
            if now >= t {
                o.push_str(", reorder now");
            } else {
                let _ = write!(o, ", reorder by {}", fmt_date(t, 0));
            }
        }
        o.push('\n');
    }

    let _ = writeln!(o, "\nsites");
    match s.next_site {
        Some(site) => {
            let _ = writeln!(o, "  next site: {}", site.label());
        }
        None => {
            let _ = writeln!(o, "  next site: every site is marked sore");
        }
    }
    for st in &s.sites {
        let last = st.last_used.map_or("never".to_string(), |t| fmt_date(t, 0));
        let _ = writeln!(
            o,
            "  {:<15} {:<11} last {}{}",
            st.site.label(),
            format!("{:?}", st.rest).to_lowercase(),
            last,
            if st.sore { "  sore" } else { "" }
        );
    }

    let (from, to, width) = (now - 14 * DAY, now + 7 * DAY, 63);
    let _ = writeln!(
        o,
        "\nestimated levels, 14 days back, 7 ahead assuming doses on schedule"
    );
    let _ = writeln!(o, "  {DISCLAIMER}");
    for p in protocols {
        let current = p.model.amount_at(&store::dose_events(ev, &p.compound), now);
        let values = level_values(p, ev, now, from, to, HOUR);
        let top = values.iter().cloned().fold(0.0, f64::max);
        let _ = writeln!(
            o,
            "  {:<12} |{}| now {:.3} mg, peak {:.3} mg",
            p.compound,
            sparkline(&values, width, top),
            current,
            top
        );
    }
    let now_col = ((now - from) * width as i64 / (to - from)) as usize;
    let _ = writeln!(o, "  {:<12}  {}^ now", "", " ".repeat(now_col));
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::utc;

    #[test]
    fn sample_log_parses_clean() {
        let now = utc(2026, 12, 12, 10, 0);
        let p = store::parse(&sample_log(now));
        assert!(p.errors.is_empty());
        assert!(p.events.len() > 20);
        assert!(p.events.iter().all(|e| e.at() <= now));
    }

    #[test]
    fn report_has_sections_and_is_deterministic() {
        let now = utc(2026, 12, 12, 10, 0);
        let r = report(now);
        for s in [
            "next 7 days",
            "adherence",
            "runs out",
            "next site",
            "not medical advice",
        ] {
            assert!(r.contains(s), "missing {s}:\n{r}");
        }
        assert_eq!(r, report(now));
        assert!(!r.contains("next site: left thigh"));
    }

    #[test]
    fn sparkline_edges() {
        assert_eq!(sparkline(&[], 10, 1.0), "");
        assert_eq!(sparkline(&[0.0, 0.0], 10, 0.0), "__");
        assert_eq!(sparkline(&[0.0, 0.5, 1.0], 3, 1.0), "_+@");
        assert_eq!(sparkline(&[1.0; 100], 10, 1.0).len(), 10);
    }
}
