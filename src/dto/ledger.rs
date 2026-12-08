use chrono::{DateTime, NaiveDate, Utc};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Deserialize;

use crate::{error::{AppError, AppResult}, ledger::spend::SpendBatch};

static BATCH_ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9:_.\-]{1,120}$").unwrap());
/// ₹10,00,000 per batch: far above any real minute of spend, catches unit bugs.
const MAX_BATCH_MICROS: i64 = 1_000_000_000_000;

/// One spend batch from the ad server. `batchId` must be stable across retries.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SpendInput {
    pub batch_id: String,
    pub campaign_id: String,
    #[serde(default)]
    pub placement_id: Option<String>,
    pub window_start: DateTime<Utc>,
    pub window_end: DateTime<Utc>,
    #[serde(default)]
    pub impressions: i64,
    #[serde(default)]
    pub clicks: i64,
    pub spend_micros: i64,
}

impl SpendInput {
    pub fn into_batch(self) -> AppResult<SpendBatch> {
        if !BATCH_ID.is_match(&self.batch_id) {
            return Err(AppError::Validation("batchId must be 1-120 letters, digits or :_.-".into()));
        }
        if !(0..=MAX_BATCH_MICROS).contains(&self.spend_micros) {
            return Err(AppError::Validation("spendMicros out of range".into()));
        }
        if self.window_end < self.window_start {
            return Err(AppError::Validation("windowEnd is before windowStart".into()));
        }
        let count = |v: i64, name: &str| i32::try_from(v).ok().filter(|n| *n >= 0).ok_or_else(|| AppError::Validation(format!("{name} out of range")));
        Ok(SpendBatch {
            impressions: count(self.impressions, "impressions")?,
            clicks: count(self.clicks, "clicks")?,
            batch_id: self.batch_id,
            campaign_id: self.campaign_id,
            placement_id: self.placement_id.filter(|p| !p.trim().is_empty()),
            window_start: self.window_start,
            window_end: self.window_end,
            spend_micros: self.spend_micros,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReconcileInput {
    pub day: NaiveDate,
}
