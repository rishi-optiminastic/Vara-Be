use once_cell::sync::Lazy;
use regex::Regex;
use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::*;
use crate::error::AppResult;

static NAME_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-zA-Z0-9_-]+$").unwrap());

fn default_floor() -> i32 {
    0
}

#[derive(Debug, Deserialize)]
pub struct CreatePlacementInput {
    pub name: String,
    pub format: AdFormat,
    pub chains: Vec<Chain>,
    #[serde(default)]
    pub width: Option<i32>,
    #[serde(default)]
    pub height: Option<i32>,
    #[serde(default = "default_floor", rename = "floorPriceUsdcCents")]
    pub floor_price_usdc_cents: i32,
}

impl CreatePlacementInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.name.len() >= 2 && self.name.len() <= 80, "Name must be 2–80 chars")?;
        ensure(NAME_RE.is_match(&self.name), "Letters, numbers, _ or - only")?;
        ensure(!self.chains.is_empty(), "Pick at least one chain")?;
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
        ensure(self.floor_price_usdc_cents >= 0, "Floor price must be non-negative")?;
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdatePlacementStatusInput {
    pub status: PlacementStatus,
}
