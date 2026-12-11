use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::dto::campaign::{validate_bid_inr, validate_daily_cap_inr};
use crate::dto::campaign_rules::CampaignRules;
use crate::dto::conversion_tracking::ensure_offerable;
use crate::dto::ensure;
use crate::dto::geo::check_geos;
use crate::entities::AdGroup;
use crate::enums::*;
use crate::error::AppResult;

fn default_status() -> CampaignStatus {
    CampaignStatus::Draft
}
fn default_pricing() -> PricingModel {
    PricingModel::Cpm
}
fn default_bid() -> BidStrategy {
    BidStrategy::Manual
}

#[derive(Debug, Deserialize)]
pub struct CreateAdGroupInput {
    #[serde(rename = "campaignId")]
    pub campaign_id: String,
    pub name: String,
    #[serde(default = "default_status")]
    pub status: CampaignStatus,
    #[serde(rename = "bidInr")]
    pub bid_inr: f64,
    #[serde(default = "default_pricing", rename = "pricingModel")]
    pub pricing_model: PricingModel,
    #[serde(default = "default_bid", rename = "bidStrategy")]
    pub bid_strategy: BidStrategy,
    #[serde(default, rename = "dailyCapInr")]
    pub daily_cap_inr: Option<f64>,
    #[serde(default, rename = "startDate")]
    pub start_date: Option<DateTime<Utc>>,
    #[serde(default, rename = "endDate")]
    pub end_date: Option<DateTime<Utc>>,
    #[serde(default)]
    pub geos: Vec<String>,
    #[serde(default, rename = "deviceTypes")]
    pub device_types: Vec<DeviceType>,
    /// Optional saved audience (must belong to the same advertiser).
    #[serde(default, rename = "audienceId")]
    pub audience_id: Option<String>,
    /// Library folders/files to give this ad group.
    #[serde(default)]
    pub assets: crate::dto::asset_assignment::AssetSelection,
}

impl CreateAdGroupInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(!self.campaign_id.is_empty(), "Campaign is required")?;
        ensure(self.name.len() >= 2 && self.name.len() <= 120, "Name must be 2–120 chars")?;
        validate_bid_inr(self.bid_inr)?;
        validate_daily_cap_inr(self.daily_cap_inr)?;
        ensure_offerable(Some(self.pricing_model), Some(self.bid_strategy))?;
        check_geos(&self.geos)?;
        CampaignRules {
            start: self.start_date.map(|d| d.naive_utc()),
            end: self.end_date.map(|d| d.naive_utc()),
            ..CampaignRules::default()
        }
        .check()
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateAdGroupInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub status: Option<CampaignStatus>,
    #[serde(default, rename = "bidInr")]
    pub bid_inr: Option<f64>,
    #[serde(default, rename = "pricingModel")]
    pub pricing_model: Option<PricingModel>,
    #[serde(default, rename = "bidStrategy")]
    pub bid_strategy: Option<BidStrategy>,
    #[serde(default, rename = "dailyCapInr")]
    pub daily_cap_inr: Option<f64>,
    #[serde(default, rename = "startDate")]
    pub start_date: Option<DateTime<Utc>>,
    #[serde(default, rename = "endDate")]
    pub end_date: Option<DateTime<Utc>>,
}

impl UpdateAdGroupInput {
    pub fn validate(&self) -> AppResult<()> {
        if let Some(b) = self.bid_inr {
            validate_bid_inr(b)?;
        }
        validate_daily_cap_inr(self.daily_cap_inr)?;
        ensure_offerable(self.pricing_model, self.bid_strategy)?;
        if let Some(name) = &self.name {
            ensure(name.len() >= 2 && name.len() <= 120, "Name must be 2–120 chars")?;
        }
        Ok(())
    }

    /// Dates are checked with this update applied to the stored ad group.
    pub fn check_rules(&self, prev: &AdGroup) -> AppResult<()> {
        if self.start_date.is_none() && self.end_date.is_none() {
            return Ok(());
        }
        CampaignRules {
            start: self.start_date.map(|d| d.naive_utc()).or(prev.start_date),
            end: self.end_date.map(|d| d.naive_utc()).or(prev.end_date),
            ..CampaignRules::default()
        }
        .check()
    }
}
