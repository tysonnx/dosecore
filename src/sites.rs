//! injection site rotation.

use crate::time::DAY;

#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Site {
    AbdomenLeft,
    AbdomenRight,
    ThighLeft,
    ThighRight,
    GluteLeft,
    GluteRight,
    DeltoidLeft,
    DeltoidRight,
}

impl Site {
    /// rotation order used to break ties.
    pub const ALL: [Site; 8] = [
        Site::AbdomenLeft,
        Site::AbdomenRight,
        Site::ThighLeft,
        Site::ThighRight,
        Site::GluteLeft,
        Site::GluteRight,
        Site::DeltoidLeft,
        Site::DeltoidRight,
    ];

    /// stable id used in the log file.
    pub fn as_str(self) -> &'static str {
        match self {
            Site::AbdomenLeft => "abdomen-left",
            Site::AbdomenRight => "abdomen-right",
            Site::ThighLeft => "thigh-left",
            Site::ThighRight => "thigh-right",
            Site::GluteLeft => "glute-left",
            Site::GluteRight => "glute-right",
            Site::DeltoidLeft => "deltoid-left",
            Site::DeltoidRight => "deltoid-right",
        }
    }

    pub fn parse(s: &str) -> Option<Site> {
        Site::ALL.into_iter().find(|site| site.as_str() == s)
    }

    /// "left abdomen"
    pub fn label(self) -> String {
        let (part, side) = self.as_str().split_once('-').unwrap_or((self.as_str(), ""));
        format!("{side} {part}")
    }
}

impl std::fmt::Display for Site {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rest {
    Rested,
    /// used within `recover_secs`
    Recovering,
    /// used `overuse_count` times or more within `overuse_window`
    Overused,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestRules {
    pub recover_secs: i64,
    pub overuse_window: i64,
    pub overuse_count: u32,
    /// how long a "sore" mark keeps a site out of rotation
    pub sore_secs: i64,
}

impl Default for RestRules {
    fn default() -> Self {
        RestRules {
            recover_secs: 3 * DAY,
            overuse_window: 14 * DAY,
            overuse_count: 4,
            sore_secs: 3 * DAY,
        }
    }
}

#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiteEvent {
    pub site: Site,
    pub at: i64,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteStatus {
    pub site: Site,
    pub last_used: Option<i64>,
    pub rest: Rest,
    pub sore: bool,
}

/// site uses and sore marks. anything after `now` is ignored, so you can ask
/// what the picture looked like at any point in time.
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SiteLog {
    pub uses: Vec<SiteEvent>,
    pub sore: Vec<SiteEvent>,
}

impl SiteLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_use(&mut self, site: Site, at: i64) {
        self.uses.push(SiteEvent { site, at });
    }

    pub fn mark_sore(&mut self, site: Site, at: i64) {
        self.sore.push(SiteEvent { site, at });
    }

    pub fn last_used(&self, site: Site, now: i64) -> Option<i64> {
        self.uses
            .iter()
            .filter(|e| e.site == site && e.at <= now)
            .map(|e| e.at)
            .max()
    }

    pub fn is_sore(&self, site: Site, now: i64, rules: &RestRules) -> bool {
        self.sore
            .iter()
            .any(|e| e.site == site && e.at <= now && now - e.at < rules.sore_secs)
    }

    pub fn rest(&self, site: Site, now: i64, rules: &RestRules) -> Rest {
        let recent = self
            .uses
            .iter()
            .filter(|e| e.site == site && e.at <= now && now - e.at < rules.overuse_window)
            .count();
        if rules.overuse_count > 0 && recent >= rules.overuse_count as usize {
            return Rest::Overused;
        }
        match self.last_used(site, now) {
            Some(t) if now - t < rules.recover_secs => Rest::Recovering,
            _ => Rest::Rested,
        }
    }

    pub fn status(&self, now: i64, rules: &RestRules) -> Vec<SiteStatus> {
        Site::ALL
            .into_iter()
            .map(|site| SiteStatus {
                site,
                last_used: self.last_used(site, now),
                rest: self.rest(site, now, rules),
                sore: self.is_sore(site, now, rules),
            })
            .collect()
    }

    /// least recently used site that isn't sore. never-used sites come
    /// first, ties go by `Site::ALL` order. `None` if every site is sore.
    pub fn suggest_next(&self, now: i64, rules: &RestRules) -> Option<Site> {
        Site::ALL
            .into_iter()
            .filter(|&s| !self.is_sore(s, now, rules))
            // None sorts before Some, so unused sites win
            .min_by_key(|&s| self.last_used(s, now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::HOUR;

    #[test]
    fn names_roundtrip() {
        for s in Site::ALL {
            assert_eq!(Site::parse(s.as_str()), Some(s));
        }
        assert_eq!(Site::parse("elbow"), None);
        assert_eq!(Site::ThighLeft.label(), "left thigh");
    }

    #[test]
    fn empty_log_suggests_first_site() {
        let log = SiteLog::new();
        let r = RestRules::default();
        assert_eq!(log.suggest_next(0, &r), Some(Site::AbdomenLeft));
        assert!(log.status(0, &r).iter().all(|s| s.rest == Rest::Rested));
    }

    #[test]
    fn rotates_through_all_sites() {
        let mut log = SiteLog::new();
        let r = RestRules::default();
        let mut seen = Vec::new();
        for i in 0..8 {
            let now = i * DAY;
            let s = log.suggest_next(now, &r).unwrap();
            seen.push(s);
            log.record_use(s, now);
        }
        assert_eq!(seen, Site::ALL.to_vec());
        // ninth goes back to the oldest
        assert_eq!(log.suggest_next(8 * DAY, &r), Some(Site::AbdomenLeft));
    }

    #[test]
    fn skips_sore_until_it_wears_off() {
        let mut log = SiteLog::new();
        let r = RestRules::default();
        log.mark_sore(Site::AbdomenLeft, 0);
        assert_eq!(log.suggest_next(HOUR, &r), Some(Site::AbdomenRight));
        assert_eq!(log.suggest_next(3 * DAY, &r), Some(Site::AbdomenLeft));
    }

    #[test]
    fn all_sore_gives_none() {
        let mut log = SiteLog::new();
        let r = RestRules::default();
        for s in Site::ALL {
            log.mark_sore(s, 0);
        }
        assert_eq!(log.suggest_next(HOUR, &r), None);
    }

    #[test]
    fn future_events_are_ignored() {
        let mut log = SiteLog::new();
        let r = RestRules::default();
        log.record_use(Site::AbdomenLeft, 10 * DAY);
        log.mark_sore(Site::AbdomenRight, 10 * DAY);
        assert_eq!(log.last_used(Site::AbdomenLeft, DAY), None);
        assert!(!log.is_sore(Site::AbdomenRight, DAY, &r));
        assert_eq!(log.suggest_next(DAY, &r), Some(Site::AbdomenLeft));
    }

    #[test]
    fn rest_states() {
        let mut log = SiteLog::new();
        let r = RestRules::default();
        let s = Site::ThighRight;
        log.record_use(s, 0);
        assert_eq!(log.rest(s, HOUR, &r), Rest::Recovering);
        assert_eq!(log.rest(s, 3 * DAY, &r), Rest::Rested);
        for d in [4, 5, 6] {
            log.record_use(s, d * DAY);
        }
        assert_eq!(log.rest(s, 6 * DAY, &r), Rest::Overused);
        // first use drops out of the 14 day window
        assert_eq!(log.rest(s, 14 * DAY, &r), Rest::Rested);
        assert_eq!(log.rest(s, 7 * DAY, &r), Rest::Overused);
    }

    #[test]
    fn zero_overuse_count_disables_overuse() {
        let mut log = SiteLog::new();
        let r = RestRules {
            overuse_count: 0,
            ..RestRules::default()
        };
        log.record_use(Site::GluteLeft, 0);
        assert_eq!(log.rest(Site::GluteLeft, 0, &r), Rest::Recovering);
    }
}
