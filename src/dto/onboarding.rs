use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::*;
use crate::error::AppResult;
use crate::helpers::validation::{is_email, is_url};

/// Values the frontend business-type select can send. Stored as a plain
/// string on `advertiser.businessType`.
pub const BUSINESS_TYPES: &[&str] = &[
    "ECOMMERCE",
    "FINANCE",
    "EDUCATION",
    "TECHNOLOGY",
    "GAMING",
    "ENTERTAINMENT",
    "TRAVEL",
    "HEALTH",
    "REAL_ESTATE",
    "AUTOMOTIVE",
    "FOOD",
    "AGENCY",
    "OTHER",
];

// DSP advertiser onboarding.
#[derive(Debug, Deserialize)]
pub struct AdvertiserOnboardingInput {
    #[serde(rename = "projectName")]
    pub project_name: String,
    #[serde(default, rename = "websiteUrl")]
    pub website_url: Option<String>,
    #[serde(default, rename = "contactEmail")]
    pub contact_email: Option<String>,
    #[serde(default, rename = "telegramHandle")]
    pub telegram_handle: Option<String>,
    #[serde(default, rename = "discordHandle")]
    pub discord_handle: Option<String>,
    #[serde(default, rename = "businessType")]
    pub business_type: Option<String>,
}

/// Trim an optional string and collapse blank values to `None`.
pub fn non_blank(v: &Option<String>) -> Option<String> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

impl AdvertiserOnboardingInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.project_name.trim().len() >= 2, "Project name too short")?;
        if let Some(url) = non_blank(&self.website_url) {
            ensure(is_url(&url), "Enter a valid URL")?;
        }
        if let Some(e) = non_blank(&self.contact_email) {
            ensure(is_email(&e), "Enter a valid email")?;
        }
        for (handle, label) in
            [(&self.telegram_handle, "Telegram handle"), (&self.discord_handle, "Discord handle")]
        {
            if let Some(h) = non_blank(handle) {
                ensure(h.len() <= 64, &format!("{label} too long"))?;
            }
        }
        if let Some(bt) = non_blank(&self.business_type) {
            ensure(BUSINESS_TYPES.contains(&bt.as_str()), "Pick a valid business type")?;
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct SspOnboardingInput {
    #[serde(rename = "siteName")]
    pub site_name: String,
    #[serde(rename = "primaryUrl")]
    pub primary_url: String,
    #[serde(default, rename = "contactEmail")]
    pub contact_email: Option<String>,
    #[serde(rename = "inventoryCategory")]
    pub inventory_category: InventoryCategory,
    #[serde(default, rename = "adFormats")]
    pub ad_formats: Vec<AdFormat>,
}

impl SspOnboardingInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.site_name.trim().len() >= 2, "Site name too short")?;
        ensure(is_url(&self.primary_url), "Enter a valid URL")?;
        ensure(!self.ad_formats.is_empty(), "Pick at least one ad format")?;
        Ok(())
    }
}
