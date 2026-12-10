//! Cross-field campaign rules, checked on the values a campaign will have
//! after a create or an update is applied (stored values merged with the
//! request), so a partial update can't sneak past a rule.

use chrono::NaiveDateTime;

use crate::dto::ensure;
use crate::error::AppResult;

pub const MAX_FREQUENCY_CAP: i32 = 1_000;
pub const MAX_FREQUENCY_HOURS: i32 = 720;
pub const MAX_CONVERSION_WINDOW_DAYS: i32 = 90;

pub const END_BEFORE_START_ERROR: &str = "End date must be after start date";
pub const CAP_ABOVE_BUDGET_ERROR: &str = "Daily cap can't be more than the total budget";

#[derive(Debug, Clone, Default)]
pub struct CampaignRules {
    pub budget_micros: Option<i64>,
    pub daily_cap_micros: Option<i64>,
    pub start: Option<NaiveDateTime>,
    pub end: Option<NaiveDateTime>,
    pub frequency_cap_per_user: Option<i32>,
    pub frequency_cap_hours: Option<i32>,
    pub conversion_window_days: Option<i32>,
}

impl CampaignRules {
    pub fn check(&self) -> AppResult<()> {
        if let (Some(start), Some(end)) = (self.start, self.end) {
            ensure(end > start, END_BEFORE_START_ERROR)?;
        }
        if let (Some(cap), Some(budget)) = (self.daily_cap_micros, self.budget_micros) {
            ensure(cap <= budget, CAP_ABOVE_BUDGET_ERROR)?;
        }
        if let Some(n) = self.frequency_cap_per_user {
            ensure(
                (1..=MAX_FREQUENCY_CAP).contains(&n),
                "Frequency cap must be 1 – 1,000 impressions per user",
            )?;
        }
        if let Some(h) = self.frequency_cap_hours {
            ensure((1..=MAX_FREQUENCY_HOURS).contains(&h), "Frequency window must be 1 – 720 hours")?;
        }
        if let Some(d) = self.conversion_window_days {
            ensure(
                (1..=MAX_CONVERSION_WINDOW_DAYS).contains(&d),
                "Attribution window must be 1 – 90 days",
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn day(d: u32) -> Option<NaiveDateTime> {
        NaiveDate::from_ymd_opt(2026, 12, d).and_then(|x| x.and_hms_opt(0, 0, 0))
    }

    fn base() -> CampaignRules {
        CampaignRules {
            budget_micros: Some(40_000_000_000),
            daily_cap_micros: Some(4_000_000_000),
            start: day(10),
            end: day(24),
            frequency_cap_per_user: Some(4),
            frequency_cap_hours: Some(24),
            conversion_window_days: Some(30),
        }
    }

    #[test]
    fn sensible_campaign_passes() {
        assert!(base().check().is_ok());
        assert!(CampaignRules::default().check().is_ok());
    }

    #[test]
    fn end_must_be_after_start() {
        let mut r = base();
        r.end = day(5);
        assert!(r.check().is_err());
        r.end = day(10);
        assert!(r.check().is_err(), "same instant is not after");
    }

    #[test]
    fn daily_cap_may_not_exceed_budget() {
        let mut r = base();
        r.daily_cap_micros = Some(40_000_000_001);
        assert!(r.check().is_err());
        r.daily_cap_micros = Some(40_000_000_000);
        assert!(r.check().is_ok(), "cap equal to budget is allowed");
    }

    #[test]
    fn frequency_and_window_ranges() {
        for (per_user, hours, window) in
            [(0, 24, 30), (1_001, 24, 30), (4, 0, 30), (4, 721, 30), (4, 24, 0), (4, 24, 91)]
        {
            let mut r = base();
            r.frequency_cap_per_user = Some(per_user);
            r.frequency_cap_hours = Some(hours);
            r.conversion_window_days = Some(window);
            assert!(r.check().is_err(), "{per_user}/{hours}h/{window}d should fail");
        }
    }
}
