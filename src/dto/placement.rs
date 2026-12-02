use once_cell::sync::Lazy;
use regex::Regex;
use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::*;
use crate::error::AppResult;

static NAME_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-zA-Z0-9_-]+$").unwrap());

/// Highest floor a publisher may set, in rupees per 1,000 impressions.
pub const MAX_FLOOR_CPM_INR: f64 = 10_000.0;

#[derive(Debug, Deserialize)]
pub struct CreatePlacementInput {
    pub name: String,
    pub format: AdFormat,
    #[serde(default)]
    pub width: Option<i32>,
    #[serde(default)]
    pub height: Option<i32>,
    /// Floor price in rupees per 1,000 impressions (CPM).
    #[serde(default, rename = "floorCpmInr")]
    pub floor_cpm_inr: f64,
}

impl CreatePlacementInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.name.len() >= 2 && self.name.len() <= 80, "Name must be 2–80 chars")?;
        ensure(NAME_RE.is_match(&self.name), "Letters, numbers, _ or - only")?;
        if matches!(self.format, AdFormat::Banner) {
            ensure(
                self.width.is_some() && self.height.is_some(),
                "Banner requires width and height",
            )?;
        }
        if let Some(w) = self.width {
            ensure(w > 0 && w <= 4096, "Width out of range")?;
        }
        if let Some(h) = self.height {
            ensure(h > 0 && h <= 4096, "Height out of range")?;
        }
        ensure(
            self.floor_cpm_inr.is_finite()
                && (0.0..=MAX_FLOOR_CPM_INR).contains(&self.floor_cpm_inr),
            "Floor CPM must be ₹0 – ₹10,000",
        )?;
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdatePlacementStatusInput {
    pub status: PlacementStatus,
}
