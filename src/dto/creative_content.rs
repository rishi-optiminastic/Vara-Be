use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::CreativeFormat;
use crate::error::AppResult;

/// What an ad shows, shared by the wizard's ads and the Creatives tab:
/// a size, the image or video (a link, or a file from the Asset library),
/// and for native ads the text parts (audit #24-#27).
#[derive(Debug, Default, Deserialize)]
pub struct CreativeContent {
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default, rename = "assetUrl")]
    pub asset_url: String,
    #[serde(default, rename = "assetId")]
    pub asset_id: Option<String>,
    #[serde(default)]
    pub native: Option<NativeFields>,
}

#[derive(Debug, Default, Deserialize)]
pub struct NativeFields {
    #[serde(default)]
    pub headline: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, rename = "ctaText")]
    pub cta_text: String,
    #[serde(default, rename = "brandName")]
    pub brand_name: String,
    #[serde(default, rename = "logoUrl")]
    pub logo_url: String,
    #[serde(default, rename = "logoAssetId")]
    pub logo_asset_id: Option<String>,
}

fn text(value: &str, label: &str, max: usize) -> AppResult<()> {
    let len = value.trim().chars().count();
    ensure(len > 0, &format!("Native ads need a {label}"))?;
    ensure(len <= max, &format!("{label} must be at most {max} characters"))
}

impl NativeFields {
    pub fn validate(&self) -> AppResult<()> {
        text(&self.headline, "headline", 50)?;
        text(&self.description, "description", 150)?;
        text(&self.cta_text, "button text", 20)?;
        text(&self.brand_name, "brand name", 30)?;
        let has_logo = self.logo_asset_id.as_deref().is_some_and(|s| !s.is_empty()) || !self.logo_url.trim().is_empty();
        ensure(has_logo, "Native ads need a logo")
    }
}

impl CreativeContent {
    /// Checks that don't need the database.
    pub fn validate(&self, format: CreativeFormat) -> AppResult<()> {
        crate::helpers::creatives::size_for(format, self.size.as_deref())?;
        if format == CreativeFormat::Native {
            self.native.as_ref().map_or_else(|| ensure(false, "Native ads need a headline"), NativeFields::validate)?;
        }
        Ok(())
    }
}
