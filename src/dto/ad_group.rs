use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::dto::ensure;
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
    #[serde(rename = "bidUsd")]
    pub bid_usd: f64,
    #[serde(default = "default_pricing", rename = "pricingModel")]
    pub pricing_model: PricingModel,
    #[serde(default = "default_bid", rename = "bidStrategy")]
    pub bid_strategy: BidStrategy,
    #[serde(default, rename = "dailyCapUsd")]
    pub daily_cap_usd: Option<f64>,
    #[serde(default, rename = "startDate")]
    pub start_date: Option<DateTime<Utc>>,
    #[serde(default, rename = "endDate")]
    pub end_date: Option<DateTime<Utc>>,
    #[serde(default)]
    pub chains: Vec<Chain>,
    #[serde(default)]
    pub geos: Vec<String>,
    #[serde(default, rename = "deviceTypes")]
    pub device_types: Vec<DeviceType>,
}

impl CreateAdGroupInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(!self.campaign_id.is_empty(), "Campaign is required")?;
        ensure(self.name.len() >= 2 && self.name.len() <= 120, "Name must be 2–120 chars")?;
        ensure(self.bid_usd >= 0.1 && self.bid_usd <= 1000.0, "Bid must be $0.10 – $1000")?;
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateAdGroupInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub status: Option<CampaignStatus>,
    #[serde(default, rename = "bidUsd")]
    pub bid_usd: Option<f64>,
    #[serde(default, rename = "pricingModel")]
    pub pricing_model: Option<PricingModel>,
    #[serde(default, rename = "bidStrategy")]
    pub bid_strategy: Option<BidStrategy>,
    #[serde(default, rename = "dailyCapUsd")]
    pub daily_cap_usd: Option<f64>,
    #[serde(default, rename = "startDate")]
    pub start_date: Option<DateTime<Utc>>,
    #[serde(default, rename = "endDate")]
    pub end_date: Option<DateTime<Utc>>,
}
