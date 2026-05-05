use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::CreativeFormat;
use crate::error::AppResult;
use crate::helpers::validation::is_url;

#[derive(Debug, Deserialize)]
pub struct CreateCreativeInput {
    #[serde(rename = "campaignId")]
    pub campaign_id: String,
    pub name: String,
    pub format: CreativeFormat,
    #[serde(rename = "assetUrl")]
    pub asset_url: String,
    #[serde(rename = "clickUrl")]
    pub click_url: String,
    #[serde(default, rename = "walletConnectCta")]
    pub wallet_connect_cta: bool,
}

impl CreateCreativeInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(!self.campaign_id.is_empty(), "Campaign is required")?;
        ensure(!self.name.is_empty() && self.name.len() <= 120, "Name must be 1–120 chars")?;
        ensure(is_url(&self.asset_url), "assetUrl must be a valid URL")?;
        ensure(is_url(&self.click_url), "clickUrl must be a valid URL")?;
        Ok(())
    }
}
