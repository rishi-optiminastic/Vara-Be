use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::*;
use crate::error::AppResult;

#[derive(Debug, Deserialize)]
pub struct AdDraft {
    pub name: String,
    pub format: CreativeFormat,
    #[serde(rename = "clickUrl")]
    pub click_url: String,
    #[serde(rename = "assetUrl")]
    pub asset_url: String,
    #[serde(rename = "walletConnectCta", default)]
    pub wallet_connect_cta: bool,
}

fn default_status() -> CampaignStatus {
    CampaignStatus::Draft
}
fn default_pricing() -> PricingModel {
    PricingModel::Cpm
}
fn default_bid() -> BidStrategy {
    BidStrategy::Manual
}
fn default_pacing() -> Pacing {
    Pacing::Standard
}

#[derive(Debug, Deserialize)]
pub struct CreateCampaignWizardInput {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub vertical: Vertical,
    pub objective: Objective,
    #[serde(default = "default_status")]
    pub status: CampaignStatus,
    #[serde(default = "default_pricing", rename = "pricingModel")]
    pub pricing_model: PricingModel,
    #[serde(default = "default_bid", rename = "bidStrategy")]
    pub bid_strategy: BidStrategy,
    #[serde(default = "default_pacing")]
    pub pacing: Pacing,
    #[serde(rename = "budgetUsd")]
    pub budget_usd: f64,
    #[serde(default, rename = "dailyCapUsd")]
    pub daily_cap_usd: Option<f64>,
    #[serde(rename = "bidUsd")]
    pub bid_usd: f64,
    #[serde(default, rename = "frequencyCapPerWallet")]
    pub frequency_cap_per_wallet: Option<i32>,
    #[serde(default, rename = "frequencyCapHours")]
    pub frequency_cap_hours: Option<i32>,
    #[serde(rename = "startDate")]
    pub start_date: DateTime<Utc>,
    #[serde(default, rename = "endDate")]
    pub end_date: Option<DateTime<Utc>>,
    #[serde(default, rename = "brandSafetyKeywords")]
    pub brand_safety_keywords: Vec<String>,
    #[serde(default)]
    pub chains: Vec<Chain>,
    #[serde(default)]
    pub geos: Vec<String>,
    #[serde(default, rename = "deviceTypes")]
    pub device_types: Vec<DeviceType>,
    #[serde(default)]
    pub ads: Vec<AdDraft>,
}

impl CreateCampaignWizardInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.name.len() >= 2 && self.name.len() <= 120, "Name must be 2–120 chars")?;
        ensure(self.budget_usd >= 10.0 && self.budget_usd <= 10_000_000.0, "Budget out of range")?;
        ensure(self.bid_usd >= 0.1 && self.bid_usd <= 1000.0, "Bid out of range")?;
        if let Some(end) = self.end_date {
            ensure(end > self.start_date, "End date must be after start date")?;
        }
        ensure(self.ads.len() <= 3, "Max 3 ads")?;
        ensure(self.brand_safety_keywords.len() <= 50, "Max 50 keywords")?;
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateCampaignInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub vertical: Option<Vertical>,
    #[serde(default)]
    pub objective: Option<Objective>,
    #[serde(default)]
    pub status: Option<CampaignStatus>,
    #[serde(default, rename = "pricingModel")]
    pub pricing_model: Option<PricingModel>,
    #[serde(default, rename = "bidStrategy")]
    pub bid_strategy: Option<BidStrategy>,
    #[serde(default)]
    pub pacing: Option<Pacing>,
    #[serde(default, rename = "budgetUsd")]
    pub budget_usd: Option<f64>,
    #[serde(default, rename = "dailyCapUsd")]
    pub daily_cap_usd: Option<f64>,
    #[serde(default, rename = "bidUsd")]
    pub bid_usd: Option<f64>,
    #[serde(default, rename = "frequencyCapPerWallet")]
    pub frequency_cap_per_wallet: Option<i32>,
    #[serde(default, rename = "frequencyCapHours")]
    pub frequency_cap_hours: Option<i32>,
    #[serde(default, rename = "startDate")]
    pub start_date: Option<DateTime<Utc>>,
    #[serde(default, rename = "endDate")]
    pub end_date: Option<DateTime<Utc>>,
    #[serde(default, rename = "conversionContract")]
    pub conversion_contract: Option<String>,
    #[serde(default, rename = "conversionEvent")]
    pub conversion_event: Option<String>,
    #[serde(default, rename = "conversionWindowDays")]
    pub conversion_window_days: Option<i32>,
    #[serde(default, rename = "brandSafetyKeywords")]
    pub brand_safety_keywords: Option<Vec<String>>,
}
