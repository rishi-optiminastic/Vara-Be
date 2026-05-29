//! Asset DTOs for the new multi-format ads pipeline. Two creation paths:
//! `CreateTextAssetInput` (headlines/descriptions/CTAs/click URLs) and
//! `CreateFileAssetInput` (already-uploaded image/video/HTML URLs). Both
//! share the same `Asset` row shape — exactly one of `text_value` /
//! `file_url` is populated per row.

use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::AssetType;
use crate::error::AppResult;
use crate::helpers::validation::is_url;

const HEADLINE_MAX: usize = 30;
const LONG_HEADLINE_MAX: usize = 90;
const DESCRIPTION_MAX: usize = 90;
const CTA_MAX: usize = 25;

#[derive(Debug, Deserialize)]
pub struct CreateTextAssetInput {
    #[serde(rename = "type")]
    pub r#type: AssetType,
    #[serde(rename = "textValue")]
    pub text_value: String,
}

impl CreateTextAssetInput {
    pub fn validate(&self) -> AppResult<()> {
        let v = self.text_value.trim();
        ensure(!v.is_empty(), "Text value is required")?;
        let max = match self.r#type {
            AssetType::Headline => HEADLINE_MAX,
            AssetType::LongHeadline => LONG_HEADLINE_MAX,
            AssetType::Description => DESCRIPTION_MAX,
            AssetType::CallToAction => CTA_MAX,
            AssetType::ClickUrl => 2048,
            _ => {
                return Err(crate::error::AppError::Validation(
                    "Type is not a text asset".to_string(),
                ));
            }
        };
        ensure(v.chars().count() <= max, "Text value exceeds maximum length")?;
        if matches!(self.r#type, AssetType::ClickUrl) {
            ensure(is_url(v), "Click URL must be a valid URL")?;
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateFileAssetInput {
    #[serde(rename = "type")]
    pub r#type: AssetType,
    #[serde(rename = "fileUrl")]
    pub file_url: String,
    #[serde(default, rename = "fileMimeType")]
    pub file_mime_type: Option<String>,
    #[serde(default, rename = "fileBytes")]
    pub file_bytes: Option<i32>,
    #[serde(default)]
    pub width: Option<i32>,
    #[serde(default)]
    pub height: Option<i32>,
    #[serde(default, rename = "durationMs")]
    pub duration_ms: Option<i32>,
    #[serde(default, rename = "aspectRatio")]
    pub aspect_ratio: Option<String>,
    #[serde(default, rename = "gatedByContract")]
    pub gated_by_contract: Option<String>,
}

impl CreateFileAssetInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(is_url(&self.file_url), "fileUrl must be a valid URL")?;
        let ok = matches!(
            self.r#type,
            AssetType::Image | AssetType::Video | AssetType::Logo | AssetType::HtmlBundle
        );
        ensure(ok, "Type is not a file asset")?;
        if let Some(b) = self.file_bytes {
            ensure(b > 0 && b < 25 * 1024 * 1024, "File size must be <25MB")?;
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct PresignUploadInput {
    pub filename: String,
    #[serde(rename = "contentType")]
    pub content_type: String,
    #[serde(rename = "fileBytes")]
    pub file_bytes: i32,
}

impl PresignUploadInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(!self.filename.is_empty() && self.filename.len() <= 200, "Invalid filename")?;
        let ct_ok = self.content_type.starts_with("image/")
            || self.content_type.starts_with("video/")
            || self.content_type == "application/zip";
        ensure(ct_ok, "Unsupported content type")?;
        ensure(
            self.file_bytes > 0 && self.file_bytes < 25 * 1024 * 1024,
            "File size must be 1B–25MB",
        )?;
        Ok(())
    }
}
