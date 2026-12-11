//! small time helpers. everything is unix seconds, utc.

pub const MINUTE: i64 = 60;
pub const HOUR: i64 = 3_600;
pub const DAY: i64 = 86_400;
pub const WEEK: i64 = 7 * DAY;

/// days since 1970-01-01 for a civil (proleptic gregorian) date.
/// howard hinnant's days_from_civil.
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// inverse of `days_from_civil`.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// unix seconds for a utc date and time.
pub fn utc(y: i64, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    days_from_civil(y, mo, d) * DAY + h as i64 * HOUR + mi as i64 * MINUTE
}

/// 0 = monday .. 6 = sunday. `offset` is the utc offset in seconds used to
/// decide which local day a timestamp falls on.
pub fn weekday(t: i64, offset: i64) -> u32 {
    // 1970-01-01 was a thursday (3)
    ((t + offset).div_euclid(DAY) + 3).rem_euclid(7) as u32
}

/// "2026-03-01 08:00" in utc shifted by `offset` seconds.
pub fn fmt_datetime(t: i64, offset: i64) -> String {
    let t = t + offset;
    let (y, m, d) = civil_from_days(t.div_euclid(DAY));
    let secs = t.rem_euclid(DAY);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        secs / HOUR,
        (secs % HOUR) / MINUTE
    )
}

/// "2026-03-01".
pub fn fmt_date(t: i64, offset: i64) -> String {
    let (y, m, d) = civil_from_days((t + offset).div_euclid(DAY));
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_roundtrip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }

    #[test]
    fn leap_days() {
        // 2024 is a leap year, 2100 is not, 2000 is
        let feb28 = days_from_civil(2024, 2, 28);
        assert_eq!(civil_from_days(feb28 + 1), (2024, 2, 29));
        assert_eq!(civil_from_days(feb28 + 2), (2024, 3, 1));
        let feb28 = days_from_civil(2100, 2, 28);
        assert_eq!(civil_from_days(feb28 + 1), (2100, 3, 1));
        let feb28 = days_from_civil(2000, 2, 28);
        assert_eq!(civil_from_days(feb28 + 1), (2000, 2, 29));
    }

    #[test]
    fn roundtrip_many_days() {
        for z in -800_000..800_000 {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
    }

    #[test]
    fn known_timestamp() {
        assert_eq!(utc(2026, 1, 1, 0, 0), 1_767_225_600);
        assert_eq!(
            fmt_datetime(1_767_225_600 + 8 * HOUR, 0),
            "2026-01-01 08:00"
        );
    }

    #[test]
    fn weekdays() {
        assert_eq!(weekday(0, 0), 3); // thursday
        assert_eq!(weekday(utc(2026, 12, 14, 12, 0), 0), 0); // monday
                                                             // 23:00 utc sunday is monday in utc+2
        let t = utc(2026, 12, 13, 23, 0);
        assert_eq!(weekday(t, 0), 6);
        assert_eq!(weekday(t, 2 * HOUR), 0);
        // negative times still work
        assert_eq!(weekday(-1, 0), 2);
    }
}
