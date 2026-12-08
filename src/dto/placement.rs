use once_cell::sync::Lazy;
use regex::Regex;
use serde::Deserialize;

use crate::dto::ensure;
use crate::enums::*;
use crate::error::AppResult;

static NAME_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-zA-Z0-9_-]+$").unwrap());

/// Smallest and largest custom display size, in pixels.
pub const DISPLAY_MIN: i32 = 50;
pub const DISPLAY_MAX: i32 = 1200;

/// Fonts an in-article ad can use ("SITE" = the page's own font).
pub const AD_FONTS: [&str; 15] = [
    "SITE", "ARIAL", "VERDANA", "TIMES", "GEORGIA", "TREBUCHET", "TAHOMA", "LORA", "OPEN_SANS",
    "OPEN_SANS_LIGHT", "UBUNTU", "ROBOTO", "ROBOTO_LIGHT", "MERRIWEATHER", "POPPINS",
];

static COLOR_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^#[0-9a-fA-F]{6}$").unwrap());

/// Custom look of an in-article ad. Absent = Varaads-optimized styles.
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct InArticleStyle {
    pub font: String,
    pub title_color: String,
    pub description_color: String,
    pub background_color: String,
}

impl InArticleStyle {
    fn validate(&self) -> AppResult<()> {
        ensure(AD_FONTS.contains(&self.font.as_str()), "Choose a font from the list")?;
        for c in [&self.title_color, &self.description_color, &self.background_color] {
            ensure(COLOR_RE.is_match(c), "Colours must look like #1A2B3C")?;
        }
        Ok(())
    }
}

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
    /// In-article only.
    #[serde(default)]
    pub style: Option<InArticleStyle>,
}

impl CreatePlacementInput {
    pub fn validate(&self) -> AppResult<()> {
        ensure(self.name.len() >= 2 && self.name.len() <= 80, "Name must be 2–80 chars")?;
        ensure(NAME_RE.is_match(&self.name), "Letters, numbers, _ or - only")?;
        let in_range = |v: i32| (DISPLAY_MIN..=DISPLAY_MAX).contains(&v);
        match self.format {
            // Responsive (no size) or any custom size within limits.
            AdFormat::Banner => {
                ensure(
                    match (self.width, self.height) {
                        (None, None) => true,
                        (Some(w), Some(h)) => in_range(w) && in_range(h),
                        _ => false,
                    },
                    "Custom size must be 50–1200 px wide and 50–1200 px high",
                )?;
                ensure(self.style.is_none(), "Display ads don't take style settings")?;
            }
            // In-article ads fill the article's width, so they have no fixed size.
            AdFormat::InArticle => {
                ensure(self.width.is_none() && self.height.is_none(), "In-article ads don't take a size")?;
                if let Some(style) = &self.style {
                    style.validate()?;
                }
            }
            _ => ensure(false, "This ad type isn't available yet")?,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn input(format: AdFormat, size: Option<(i32, i32)>) -> CreatePlacementInput {
        CreatePlacementInput {
            name: "home_top".into(),
            format,
            width: size.map(|s| s.0),
            height: size.map(|s| s.1),
            floor_cpm_inr: 50.0,
            style: None,
        }
    }

    fn style(font: &str, color: &str) -> Option<InArticleStyle> {
        Some(InArticleStyle { font: font.into(), title_color: color.into(), description_color: "#444444".into(), background_color: "#FFFFFF".into() })
    }

    #[test]
    fn display_is_responsive_or_custom_size() {
        assert!(input(AdFormat::Banner, None).validate().is_ok());
        assert!(input(AdFormat::Banner, Some((300, 250))).validate().is_ok());
        assert!(input(AdFormat::Banner, Some((970, 90))).validate().is_ok());
        assert!(input(AdFormat::Banner, Some((40, 250))).validate().is_err());
        assert!(input(AdFormat::Banner, Some((300, 1300))).validate().is_err());
        let mut half = input(AdFormat::Banner, None);
        half.width = Some(300);
        assert!(half.validate().is_err());
        let mut styled = input(AdFormat::Banner, None);
        styled.style = style("ARIAL", "#111111");
        assert!(styled.validate().is_err());
    }

    #[test]
    fn in_article_style_is_checked() {
        assert!(input(AdFormat::InArticle, None).validate().is_ok());
        assert!(input(AdFormat::InArticle, Some((300, 250))).validate().is_err());
        let mut ok = input(AdFormat::InArticle, None);
        ok.style = style("GEORGIA", "#1A2B3C");
        assert!(ok.validate().is_ok());
        let mut bad_font = input(AdFormat::InArticle, None);
        bad_font.style = style("COMIC", "#1A2B3C");
        assert!(bad_font.validate().is_err());
        let mut bad_color = input(AdFormat::InArticle, None);
        bad_color.style = style("ARIAL", "red;}");
        assert!(bad_color.validate().is_err());
        for f in [AdFormat::Native, AdFormat::Interstitial, AdFormat::Video] {
            assert!(input(f, None).validate().is_err());
        }
    }
}
