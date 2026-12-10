//! Ad DTOs for the new multi-format pipeline. Mirrors the shape of the
//! Google-Ads-style data model: an Ad belongs to an AdGroup, has a `type`
//! and a click URL, and references reusable Assets through `AdAssetLink`
//! rows with named roles.

use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::{AdType, AssetRole};
use crate::error::AppResult;
use crate::helpers::validation::{is_click_url, CLICK_URL_ERROR};

#[derive(Debug, Deserialize)]
pub struct CreateAdInput {
    #[serde(rename = "adGroupId")]
    pub ad_group_id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub r#type: AdType,
    #[serde(rename = "clickUrl")]
    pub click_url: String,
    #[serde(default, rename = "finalUrlSuffix")]
    pub final_url_suffix: Option<String>,
    #[serde(default, rename = "trafficShare")]
    pub traffic_share: Option<i32>,
    pub assets: Vec<AdAssetLinkInput>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct AdAssetLinkInput {
    #[serde(rename = "assetId")]
    pub asset_id: String,
    pub role: AssetRole,
    #[serde(default)]
    pub weight: Option<i32>,
}

impl CreateAdInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(!self.ad_group_id.is_empty(), "adGroupId is required")?;
        ensure(!self.name.is_empty() && self.name.len() <= 120, "Name must be 1–120 chars")?;
        ensure(is_click_url(&self.click_url), CLICK_URL_ERROR)?;
        if let Some(s) = self.traffic_share {
            ensure((0..=100).contains(&s), "trafficShare must be 0–100")?;
        }
        ensure(!self.assets.is_empty(), "At least one asset is required")?;
        ensure(self.assets.len() <= 30, "Too many assets on one ad")?;
        // Each role can only be filled once per ad — matches the @@unique
        // ([adId, assetId, role]) constraint, but pre-check so we return a
        // 422 instead of a Postgres error.
        let mut seen: Vec<(String, AssetRole)> = Vec::new();
        for a in &self.assets {
            ensure(!a.asset_id.is_empty(), "assetId is required on each link")?;
            let key = (a.asset_id.clone(), a.role);
            ensure(!seen.contains(&key), "Duplicate (asset, role) entry")?;
            seen.push(key);
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateAdInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, rename = "clickUrl")]
    pub click_url: Option<String>,
    #[serde(default, rename = "finalUrlSuffix")]
    pub final_url_suffix: Option<String>,
    #[serde(default, rename = "trafficShare")]
    pub traffic_share: Option<i32>,
    #[serde(default)]
    pub status: Option<crate::enums::AdStatus>,
    /// When present, replaces the full asset link set atomically. When
    /// absent, leaves existing links alone.
    #[serde(default)]
    pub assets: Option<Vec<AdAssetLinkInput>>,
}

impl UpdateAdInput {
    pub fn validate(&self) -> AppResult<()> {
        if let Some(n) = &self.name {
            ensure(!n.is_empty() && n.len() <= 120, "Name must be 1–120 chars")?;
        }
        if let Some(u) = &self.click_url {
            ensure(is_click_url(u), CLICK_URL_ERROR)?;
        }
        if let Some(s) = self.traffic_share {
            ensure((0..=100).contains(&s), "trafficShare must be 0–100")?;
        }
        if let Some(assets) = &self.assets {
            ensure(!assets.is_empty(), "At least one asset is required")?;
            ensure(assets.len() <= 30, "Too many assets on one ad")?;
        }
        Ok(())
    }
}
