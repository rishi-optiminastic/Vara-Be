//! Pure rules for turning an imported Google Ads campaign into a Varaads draft:
//! bidding, budget, dates, countries, devices and which ads can be copied.
//! Anything that can't carry over becomes a plain-language note.

use chrono::NaiveDate;
use serde_json::Value;

pub use crate::ads_import::plan::{label, AdPlan, CampaignPlan, NativePlan};
use crate::{
    ads_import::plan::{self, cut, first_fitting, slot_for, Basics, Bidding},
    enums::{BidStrategy, CreativeFormat, Objective, PricingModel},
    helpers::creatives::Dims,
    helpers::validation::is_click_url,
};

pub struct SourceCampaign {
    pub name: String,
    pub channel: String,
    pub bidding: String,
    pub budget_micros: Option<i64>,
    pub budget_period: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub currency: String,
    pub locations: Vec<Value>,
    pub excluded_devices: Vec<String>,
    /// First ad group bids (Google micros, account currency).
    pub cpc_bid_micros: Option<i64>,
    pub cpm_bid_micros: Option<i64>,
}

pub fn is_search(channel: &str) -> bool {
    channel == "SEARCH"
}

fn bidding(google: &str, notes: &mut Vec<String>) -> Bidding {
    match google {
        "MAXIMIZE_CONVERSIONS" | "TARGET_CPA" | "MAXIMIZE_CONVERSION_VALUE" | "TARGET_ROAS" => {
            notes.push("Conversion bidding isn't available on Varaads yet, so bidding is automatic cost-per-click.".into());
            (Objective::Conversions, PricingModel::Cpc, BidStrategy::Auto)
        }
        "MANUAL_CPC" | "ENHANCED_CPC" => (Objective::Traffic, PricingModel::Cpc, BidStrategy::Manual),
        "MAXIMIZE_CLICKS" | "TARGET_SPEND" => (Objective::Traffic, PricingModel::Cpc, BidStrategy::Auto),
        "MANUAL_CPM" | "TARGET_CPM" | "MANUAL_CPV" | "TARGET_IMPRESSION_SHARE" => {
            (Objective::Awareness, PricingModel::Cpm, BidStrategy::Manual)
        }
        other => {
            notes.push(format!("Google's {} bidding has no Varaads match, so bidding is automatic cost-per-click.", label(other)));
            (Objective::Traffic, PricingModel::Cpc, BidStrategy::Auto)
        }
    }
}

/// The draft's settings for a total budget the advertiser chose (in micros).
pub fn plan_campaign(src: &SourceCampaign, budget_micros: i64, today: NaiveDate) -> CampaignPlan {
    let mut notes = Vec::new();
    let b = bidding(&src.bidding, &mut notes);
    let basics = Basics {
        platform: "Google",
        budget_micros: src.budget_micros,
        budget_is_total: src.budget_period.as_deref() == Some("CUSTOM_PERIOD"),
        start: src.start.as_deref(),
        end: src.end.as_deref(),
        currency: &src.currency,
        locations: &src.locations,
        excluded_devices: &src.excluded_devices,
        cpc_bid_micros: src.cpc_bid_micros,
        cpm_bid_micros: src.cpm_bid_micros,
    };
    plan::plan_campaign(&basics, (b, notes), budget_micros, today)
}

pub struct SourceAd {
    pub name: Option<String>,
    pub google_id: String,
    pub kind: String,
    pub headlines: Vec<String>,
    pub descriptions: Vec<String>,
    pub final_urls: Vec<String>,
    pub image_url: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub business_name: Option<String>,
    pub cta_text: Option<String>,
    pub image_asset_ids: Vec<String>,
    pub square_image_asset_ids: Vec<String>,
    pub logo_asset_ids: Vec<String>,
}

/// An imported image (Google asset).
#[derive(Clone)]
pub struct SourceImage {
    pub url: String,
    pub size: Option<Dims>,
}

fn image_ad(ad: &SourceAd, name: String, click_url: String) -> Result<AdPlan, String> {
    let url = ad.image_url.clone().ok_or_else(|| format!("{name}: the image wasn't available."))?;
    let size = ad.width.zip(ad.height).map(|(width, height)| Dims { width, height });
    let size = size.ok_or_else(|| format!("{name}: the image size wasn't available."))?;
    let slot = slot_for(CreativeFormat::Banner, size)
        .ok_or_else(|| format!("{name}: {}×{} isn't a Varaads banner size.", size.width, size.height))?;
    Ok(AdPlan { name, format: CreativeFormat::Banner, slot, image_url: url, click_url, native: None })
}

fn native_ad(ad: &SourceAd, (name, click_url, account): (String, String, &str), images: &dyn Fn(&str) -> Option<SourceImage>) -> Result<AdPlan, String> {
    let picture = ad
        .image_asset_ids
        .iter()
        .chain(&ad.square_image_asset_ids)
        .filter_map(|id| images(id))
        .find_map(|img| Some((slot_for(CreativeFormat::Native, img.size?)?, img.url)));
    let (slot, image_url) = picture.ok_or_else(|| format!("{name}: no image of a Varaads native size (1200×628, 1200×1200 or 300×250)."))?;
    let logo_url = ad.logo_asset_ids.iter().find_map(|id| images(id)).map(|i| i.url);
    let logo_url = logo_url.ok_or_else(|| format!("{name}: it has no logo, which native ads need."))?;
    let headline = first_fitting(&ad.headlines, 50).ok_or_else(|| format!("{name}: no headline of 50 characters or fewer."))?;
    let description = first_fitting(&ad.descriptions, 150).ok_or_else(|| format!("{name}: it has no description."))?;
    let cta = ad.cta_text.as_deref().map(|c| cut(c, 20)).filter(|c| !c.is_empty()).unwrap_or_else(|| "Learn more".into());
    let brand = cut(ad.business_name.as_deref().unwrap_or(account), 30);
    let native = Some(NativePlan { headline, description, cta, brand, logo_url });
    Ok(AdPlan { name, format: CreativeFormat::Native, slot, image_url, click_url, native })
}

/// How one Google ad becomes a Varaads ad, or why it can't (a note).
pub fn plan_ad(ad: &SourceAd, account: &str, images: &dyn Fn(&str) -> Option<SourceImage>) -> Result<AdPlan, String> {
    let name = ad.name.clone().map(|n| cut(&n, 120)).filter(|n| n.chars().count() >= 2).unwrap_or_else(|| format!("Google ad {}", ad.google_id));
    let click_url = ad.final_urls.first().cloned().filter(|u| is_click_url(u));
    let skip_kind = |why: &str| Err(format!("{name}: {why}"));
    match ad.kind.as_str() {
        "RESPONSIVE_SEARCH_AD" | "EXPANDED_TEXT_AD" | "TEXT_AD" | "CALL_AD" => skip_kind("search text ads can't run on Varaads."),
        k if k.contains("VIDEO") => skip_kind("video ads aren't copied yet."),
        "IMAGE_AD" | "RESPONSIVE_DISPLAY_AD" => {
            let click_url = click_url.ok_or_else(|| format!("{name}: its landing page isn't an https:// address."))?;
            if ad.kind == "IMAGE_AD" {
                image_ad(ad, name, click_url)
            } else {
                native_ad(ad, (name, click_url, account), images)
            }
        }
        other => skip_kind(&format!("{} ads can't be copied.", label(other))),
    }
}

#[cfg(test)]
#[path = "copy_map_tests.rs"]
mod tests;
