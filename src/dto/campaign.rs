use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::dto::campaign_rules::CampaignRules;
use crate::dto::conversion_tracking::ensure_offerable;
use crate::dto::ensure;
use crate::dto::geo::check_geos;
use crate::entities::Campaign;
use crate::helpers::validation::{is_click_url, CLICK_URL_ERROR};
use crate::enums::*;
use crate::error::AppResult;
use crate::helpers::money::inr_to_micros;

/// INR validation ranges (rupees) for campaign and ad-group money inputs.
pub const MIN_BUDGET_INR: f64 = 500.0;
pub const MAX_BUDGET_INR: f64 = 100_000_000.0;
pub const MIN_BID_INR: f64 = 1.0;
pub const MAX_BID_INR: f64 = 10_000.0;
pub const MIN_DAILY_CAP_INR: f64 = 100.0;

pub fn validate_budget_inr(v: f64) -> AppResult<()> {
    ensure(
        v.is_finite() && (MIN_BUDGET_INR..=MAX_BUDGET_INR).contains(&v),
        "Budget must be ₹500 – ₹10,00,00,000",
    )
}

pub fn validate_bid_inr(v: f64) -> AppResult<()> {
    ensure(v.is_finite() && (MIN_BID_INR..=MAX_BID_INR).contains(&v), "Bid must be ₹1 – ₹10,000")
}

pub fn validate_daily_cap_inr(v: Option<f64>) -> AppResult<()> {
    match v {
        Some(cap) => {
            ensure(cap.is_finite() && cap >= MIN_DAILY_CAP_INR, "Daily cap must be at least ₹100")
        }
        None => Ok(()),
    }
}

#[derive(Debug, Deserialize)]
pub struct AdDraft {
    pub name: String,
    pub format: CreativeFormat,
    #[serde(rename = "clickUrl")]
    pub click_url: String,
    /// Size, image/video (link or library file) and native text parts.
    #[serde(flatten)]
    pub content: crate::dto::creative_content::CreativeContent,
}

/// The wizard's ad group: created with the campaign (audit #21/#23).
#[derive(Debug, Deserialize)]
pub struct WizardAdGroup {
    pub name: String,
    /// Optional saved audience (must belong to the same advertiser).
    #[serde(default, rename = "audienceId")]
    pub audience_id: Option<String>,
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
    #[serde(rename = "budgetInr")]
    pub budget_inr: f64,
    #[serde(default, rename = "dailyCapInr")]
    pub daily_cap_inr: Option<f64>,
    #[serde(rename = "bidInr")]
    pub bid_inr: f64,
    #[serde(default, rename = "frequencyCapPerUser")]
    pub frequency_cap_per_user: Option<i32>,
    #[serde(default, rename = "frequencyCapHours")]
    pub frequency_cap_hours: Option<i32>,
    #[serde(rename = "startDate")]
    pub start_date: DateTime<Utc>,
    #[serde(default, rename = "endDate")]
    pub end_date: Option<DateTime<Utc>>,
    #[serde(default, rename = "brandSafetyKeywords")]
    pub brand_safety_keywords: Vec<String>,
    #[serde(default)]
    pub geos: Vec<String>,
    #[serde(default, rename = "deviceTypes")]
    pub device_types: Vec<DeviceType>,
    #[serde(default)]
    pub ads: Vec<AdDraft>,
    /// Library folders/files to give this campaign.
    #[serde(default)]
    pub assets: crate::dto::asset_assignment::AssetSelection,
    /// Existing creatives (from other campaigns) to reuse.
    #[serde(default, rename = "creativeIds")]
    pub creative_ids: Vec<String>,
    /// The ad group from the wizard's "Ad group" step; older clients omit it.
    #[serde(default, rename = "adGroup")]
    pub ad_group: Option<WizardAdGroup>,
}

impl CreateCampaignWizardInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.name.len() >= 2 && self.name.len() <= 120, "Name must be 2–120 chars")?;
        validate_budget_inr(self.budget_inr)?;
        validate_bid_inr(self.bid_inr)?;
        validate_daily_cap_inr(self.daily_cap_inr)?;
        ensure_offerable(Some(self.pricing_model), Some(self.bid_strategy))?;
        self.rules().check()?;
        check_geos(&self.geos)?;
        if let Some(g) = &self.ad_group {
            let len = g.name.trim().chars().count();
            ensure((2..=120).contains(&len), "Ad group name must be 2–120 chars")?;
        }
        ensure(self.ads.len() <= 3, "Max 3 ads")?;
        for ad in &self.ads {
            ensure(is_click_url(&ad.click_url), CLICK_URL_ERROR)?;
            ad.content.validate(ad.format)?;
        }
        ensure(self.brand_safety_keywords.len() <= 50, "Max 50 keywords")?;
        Ok(())
    }

    fn rules(&self) -> CampaignRules {
        CampaignRules {
            budget_micros: Some(inr_to_micros(self.budget_inr)),
            daily_cap_micros: self.daily_cap_inr.map(inr_to_micros),
            start: Some(self.start_date.naive_utc()),
            end: self.end_date.map(|d| d.naive_utc()),
            frequency_cap_per_user: self.frequency_cap_per_user,
            frequency_cap_hours: self.frequency_cap_hours,
            conversion_window_days: None,
        }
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
    #[serde(default, rename = "budgetInr")]
    pub budget_inr: Option<f64>,
    #[serde(default, rename = "dailyCapInr")]
    pub daily_cap_inr: Option<f64>,
    #[serde(default, rename = "bidInr")]
    pub bid_inr: Option<f64>,
    #[serde(default, rename = "frequencyCapPerUser")]
    pub frequency_cap_per_user: Option<i32>,
    #[serde(default, rename = "frequencyCapHours")]
    pub frequency_cap_hours: Option<i32>,
    #[serde(default, rename = "startDate")]
    pub start_date: Option<DateTime<Utc>>,
    #[serde(default, rename = "endDate")]
    pub end_date: Option<DateTime<Utc>>,
    #[serde(default, rename = "conversionWindowDays")]
    pub conversion_window_days: Option<i32>,
    #[serde(default, rename = "brandSafetyKeywords")]
    pub brand_safety_keywords: Option<Vec<String>>,
}

impl UpdateCampaignInput {
    pub fn validate(&self) -> AppResult<()> {
        if let Some(b) = self.budget_inr {
            validate_budget_inr(b)?;
        }
        if let Some(b) = self.bid_inr {
            validate_bid_inr(b)?;
        }
        validate_daily_cap_inr(self.daily_cap_inr)?;
        ensure_offerable(self.pricing_model, self.bid_strategy)?;
        if let Some(name) = &self.name {
            ensure(name.len() >= 2 && name.len() <= 120, "Name must be 2–120 chars")?;
        }
        if let Some(words) = &self.brand_safety_keywords {
            ensure(words.len() <= 50, "Max 50 keywords")?;
        }
        Ok(())
    }

    /// True when the request changes a field covered by [`CampaignRules`].
    fn touches_rules(&self) -> bool {
        self.budget_inr.is_some()
            || self.daily_cap_inr.is_some()
            || self.start_date.is_some()
            || self.end_date.is_some()
            || self.frequency_cap_per_user.is_some()
            || self.frequency_cap_hours.is_some()
            || self.conversion_window_days.is_some()
    }

    /// Check the campaign rules on the stored campaign with this update
    /// applied. Status-only edits skip it, so an old campaign that predates a
    /// rule can still be paused.
    pub fn check_rules(&self, prev: &Campaign) -> AppResult<()> {
        if !self.touches_rules() {
            return Ok(());
        }
        CampaignRules {
            budget_micros: Some(self.budget_inr.map(inr_to_micros).unwrap_or(prev.budget_micros)),
            daily_cap_micros: self.daily_cap_inr.map(inr_to_micros).or(prev.daily_cap_micros),
            start: Some(self.start_date.map(|d| d.naive_utc()).unwrap_or(prev.start_date)),
            end: self.end_date.map(|d| d.naive_utc()).or(prev.end_date),
            frequency_cap_per_user: self.frequency_cap_per_user.or(prev.frequency_cap_per_user),
            frequency_cap_hours: self.frequency_cap_hours.or(prev.frequency_cap_hours),
            conversion_window_days: self.conversion_window_days.or(prev.conversion_window_days),
        }
        .check()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wizard(budget_inr: f64, bid_inr: f64) -> CreateCampaignWizardInput {
        let body = serde_json::json!({
            "name": "Diwali sale",
            "vertical": "ECOMMERCE",
            "objective": "TRAFFIC",
            "budgetInr": budget_inr,
            "bidInr": bid_inr,
            "startDate": "2026-12-01T00:00:00Z",
        });
        match serde_json::from_value(body) {
            Ok(v) => v,
            Err(e) => panic!("wizard fixture should deserialize: {e}"),
        }
    }

    #[test]
    fn valid_inr_campaign_passes() {
        assert!(wizard(5_000.0, 150.0).validate().is_ok());
        assert!(wizard(MIN_BUDGET_INR, MIN_BID_INR).validate().is_ok());
        assert!(wizard(MAX_BUDGET_INR, MAX_BID_INR).validate().is_ok());
    }

    #[test]
    fn budget_out_of_range_is_rejected() {
        assert!(wizard(499.99, 150.0).validate().is_err());
        assert!(wizard(MAX_BUDGET_INR + 1.0, 150.0).validate().is_err());
    }

    #[test]
    fn bid_out_of_range_is_rejected() {
        assert!(wizard(5_000.0, 0.5).validate().is_err());
        assert!(wizard(5_000.0, MAX_BID_INR + 0.01).validate().is_err());
    }

    #[test]
    fn daily_cap_must_be_at_least_100_inr() {
        let mut w = wizard(5_000.0, 150.0);
        w.daily_cap_inr = Some(99.0);
        assert!(w.validate().is_err());
        w.daily_cap_inr = Some(100.0);
        assert!(w.validate().is_ok());
    }

    #[test]
    fn legacy_usd_fields_are_not_accepted() {
        let body = serde_json::json!({
            "name": "Old client",
            "vertical": "OTHER",
            "objective": "AWARENESS",
            "budgetUsd": 100.0,
            "bidUsd": 2.0,
            "startDate": "2026-12-01T00:00:00Z",
        });
        assert!(serde_json::from_value::<CreateCampaignWizardInput>(body).is_err());
    }
}
