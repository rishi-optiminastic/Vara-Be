use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::CreativeFormat;
use crate::error::AppResult;
use crate::helpers::validation::{is_click_url, CLICK_URL_ERROR};

#[derive(Debug, Deserialize)]
pub struct CreateCreativeInput {
    #[serde(rename = "campaignId")]
    pub campaign_id: String,
    /// Optional ad group of the same campaign; empty or absent means campaign-wide (audit #23).
    #[serde(rename = "adGroupId", default)]
    pub ad_group_id: Option<String>,
    pub name: String,
    pub format: CreativeFormat,
    #[serde(rename = "clickUrl")]
    pub click_url: String,
    #[serde(flatten)]
    pub content: crate::dto::creative_content::CreativeContent,
}

impl CreateCreativeInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(!self.campaign_id.is_empty(), "Campaign is required")?;
        ensure(!self.name.is_empty() && self.name.len() <= 120, "Name must be 1–120 chars")?;
        ensure(is_click_url(&self.click_url), CLICK_URL_ERROR)?;
        self.content.validate(self.format)?;
        Ok(())
    }
}

/// Body of `PUT /api/creatives/:id/ad-group` (audit #23): an ad group of the ad's
/// campaign, or `null` / empty to serve in every ad group of the campaign.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetAdGroupInput {
    #[serde(rename = "adGroupId")]
    pub ad_group_id: Option<String>,
}

impl SetAdGroupInput {
    pub fn target(&self) -> Option<&str> {
        self.ad_group_id.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }
}

#[cfg(test)]
mod set_ad_group_tests {
    use super::SetAdGroupInput;

    fn parse(v: &str) -> Result<SetAdGroupInput, serde_json::Error> {
        serde_json::from_str(v)
    }

    #[test]
    fn null_or_empty_means_campaign_wide() {
        assert_eq!(parse(r#"{"adGroupId":null}"#).unwrap().target(), None);
        assert_eq!(parse(r#"{"adGroupId":"  "}"#).unwrap().target(), None);
        assert_eq!(parse(r#"{"adGroupId":"ag1"}"#).unwrap().target(), Some("ag1"));
    }

    #[test]
    fn rejects_unknown_fields() {
        assert!(parse(r#"{"adGroupId":"ag1","campaignId":"x"}"#).is_err());
    }
}
