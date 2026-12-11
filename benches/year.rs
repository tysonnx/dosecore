// 1 year of schedule + hourly level curve for 10 compounds.
// run with `cargo bench`. no harness, just percentiles over many runs.

use dosecore::levels::{DoseEvent, Model};
use dosecore::schedule::{Cycle, Interval, Schedule, FRI, MON, WED};
use dosecore::time::{utc, DAY, HOUR};
use std::hint::black_box;
use std::time::{Duration, Instant};

struct Compound {
    schedule: Schedule,
    model: Model,
    mg: f64,
}

fn compounds(start: i64) -> Vec<Compound> {
    let intervals = [
        Interval::Daily,
        Interval::EveryDays { days: 2 },
        Interval::EveryDays { days: 3 },
        Interval::Weekly,
        Interval::Weekdays {
            mask: MON | WED | FRI,
        },
    ];
    (0..10)
        .map(|i| {
            // odd minutes so doses don't sit on the hourly grid
            let mut schedule = Schedule::new(
                start + i * HOUR + i * 7 * 60,
                intervals[i as usize % 5].clone(),
            );
            if i % 2 == 0 {
                schedule = schedule.with_cycle(Cycle::weeks(8, 4));
            }
            Compound {
                schedule,
                model: Model::new((4 + i * 15) as f64 * HOUR as f64, (i + 1) as f64 * 1800.0),
                mg: 0.25 * (i + 1) as f64,
            }
        })
        .collect()
}

fn doses(c: &Compound, from: i64, to: i64) -> Vec<DoseEvent> {
    c.schedule
        .due_between(from, to)
        .into_iter()
        .map(|at| DoseEvent { at, mg: c.mg })
        .collect()
}

fn with_points(cs: &[Compound], from: i64, to: i64) -> f64 {
    cs.iter()
        .map(|c| {
            let curve = c.model.curve(&doses(c, from, to), from, to, HOUR);
            curve.last().map_or(0.0, |p| p.amount)
        })
        .sum()
}

fn values_only(cs: &[Compound], from: i64, to: i64) -> f64 {
    cs.iter()
        .map(|c| {
            let curve = c.model.curve_values(&doses(c, from, to), from, to, HOUR);
            curve.last().copied().unwrap_or(0.0)
        })
        .sum()
}

fn time(name: &str, f: impl Fn() -> f64) {
    for _ in 0..50 {
        black_box(f());
    }
    let runs = 1000;
    let mut times: Vec<Duration> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            black_box(f());
            t.elapsed()
        })
        .collect();
    times.sort();
    println!(
        "{name:<28} median {:>9.1?}  p10 {:>9.1?}  p90 {:>9.1?}",
        times[runs / 2],
        times[runs / 10],
        times[runs * 9 / 10]
    );
}

fn main() {
    let from = utc(2026, 1, 1, 0, 0);
    let to = from + 365 * DAY;
    let cs = compounds(from + 8 * HOUR);
    let n_doses: usize = cs.iter().map(|c| doses(c, from, to).len()).sum();
    let points = 10 * ((to - from) / HOUR + 1);
    println!("10 compounds, 1 year: {n_doses} doses, {points} hourly curve points, 1000 runs");
    time("schedule + curve (t, mg)", || {
        with_points(black_box(&cs), from, to)
    });
    time("schedule + curve values", || {
        values_only(black_box(&cs), from, to)
    });
}
