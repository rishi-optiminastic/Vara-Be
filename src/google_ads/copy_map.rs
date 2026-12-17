//! Pure rules for turning an imported Google Ads campaign into a Varaads draft:
//! bidding, budget, dates, countries, devices and which ads can be copied.
//! Anything that can't carry over becomes a plain-language note.

use chrono::{NaiveDate, NaiveDateTime};
use serde_json::Value;

use crate::{
    dto::geo::is_country,
    enums::{BidStrategy, CreativeFormat, DeviceType, Objective, PricingModel},
    helpers::creatives::{allowed_sizes, fits, Dims},
    helpers::validation::is_click_url,
};

const MICROS: i64 = 1_000_000;
const DEFAULT_CPC_INR: i64 = 10;
const DEFAULT_CPM_INR: i64 = 100;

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

#[derive(Debug, PartialEq)]
pub struct CampaignPlan {
    pub objective: Objective,
    pub pricing: PricingModel,
    pub strategy: BidStrategy,
    pub bid_micros: i64,
    pub daily_cap_micros: Option<i64>,
    pub start: NaiveDateTime,
    pub end: Option<NaiveDateTime>,
    pub geos: Vec<String>,
    pub devices: Vec<DeviceType>,
    pub notes: Vec<String>,
}

pub fn is_search(channel: &str) -> bool {
    channel == "SEARCH"
}

fn bidding(google: &str, notes: &mut Vec<String>) -> (Objective, PricingModel, BidStrategy) {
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

/// "MAXIMIZE_CLICKS" -> "maximize clicks"
pub fn label(e: &str) -> String {
    e.to_lowercase().replace('_', " ")
}

fn bid(src: &SourceCampaign, pricing: PricingModel, notes: &mut Vec<String>) -> i64 {
    let (google, default_inr) = match pricing {
        PricingModel::Cpm => (src.cpm_bid_micros, DEFAULT_CPM_INR),
        _ => (src.cpc_bid_micros, DEFAULT_CPC_INR),
    };
    match google.filter(|_| src.currency == "INR") {
        Some(m) => m.clamp(MICROS, 10_000 * MICROS),
        None => {
            notes.push(format!("Bid set to ₹{default_inr}. Check it before launching."));
            default_inr * MICROS
        }
    }
}

fn daily_cap(src: &SourceCampaign, budget_micros: i64, notes: &mut Vec<String>) -> Option<i64> {
    if src.currency != "INR" {
        notes.push(format!("The Google budget is in {}; Varaads budgets are in rupees, so no daily cap was set.", src.currency));
        return None;
    }
    let daily = src.budget_micros.filter(|_| src.budget_period.as_deref() != Some("CUSTOM_PERIOD"))?;
    if daily < 100 * MICROS {
        notes.push("Google's daily budget is under ₹100, the Varaads minimum daily cap, so no cap was set.".into());
        return None;
    }
    if daily > budget_micros {
        notes.push("Google's daily budget is more than the total budget you chose, so no daily cap was set.".into());
        return None;
    }
    Some(daily)
}

fn dates(src: &SourceCampaign, today: NaiveDate, notes: &mut Vec<String>) -> (NaiveDateTime, Option<NaiveDateTime>) {
    let parse = |s: &Option<String>| s.as_deref().and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    let start = parse(&src.start).filter(|d| *d > today).unwrap_or(today);
    let end = match parse(&src.end) {
        Some(e) if e > start => Some(e),
        Some(_) => {
            notes.push("Google's end date has passed, so the copy has no end date.".into());
            None
        }
        None => None,
    };
    let at = |d: NaiveDate| d.and_hms_opt(0, 0, 0).expect("valid midnight");
    (at(start), end.map(|d| d.and_hms_opt(23, 59, 59).expect("valid time")))
}

fn geos(src: &SourceCampaign, notes: &mut Vec<String>) -> Vec<String> {
    let (mut out, mut narrowed, mut excluded, mut unknown) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for l in &src.locations {
        let name = l.get("name").and_then(Value::as_str).unwrap_or("").replace(',', ", ");
        let cc = l.get("countryCode").and_then(Value::as_str).unwrap_or("");
        if l.get("negative").and_then(Value::as_bool).unwrap_or(false) {
            excluded.push(name);
        } else if !is_country(cc) {
            unknown.push(name);
        } else {
            if name.contains(',') {
                narrowed.push(name);
            }
            if !out.iter().any(|c: &String| c == cc) {
                out.push(cc.to_string());
            }
        }
    }
    if !narrowed.is_empty() {
        notes.push(format!("Varaads targets whole countries, so these became their country: {}.", narrowed.join("; ")));
    }
    if !excluded.is_empty() {
        notes.push(format!("Excluded locations aren't supported and were left out: {}.", excluded.join("; ")));
    }
    if !unknown.is_empty() {
        notes.push(format!("These locations couldn't be matched to a country: {}.", unknown.join("; ")));
    }
    out
}

fn devices(src: &SourceCampaign, notes: &mut Vec<String>) -> Vec<DeviceType> {
    let off = |d: &str| src.excluded_devices.iter().any(|x| x == d);
    match (off("DESKTOP"), off("MOBILE")) {
        (true, false) => vec![DeviceType::Mobile],
        (false, true) => vec![DeviceType::Desktop],
        (true, true) => {
            notes.push("Google had both computers and phones switched off; the copy shows on all devices.".into());
            Vec::new()
        }
        (false, false) => Vec::new(),
    }
}

/// The draft's settings for a total budget the advertiser chose (in micros).
pub fn plan_campaign(src: &SourceCampaign, budget_micros: i64, today: NaiveDate) -> CampaignPlan {
    let mut notes = Vec::new();
    let (objective, pricing, strategy) = bidding(&src.bidding, &mut notes);
    let bid_micros = bid(src, pricing, &mut notes);
    let daily_cap_micros = daily_cap(src, budget_micros, &mut notes);
    let (start, end) = dates(src, today, &mut notes);
    let geos = geos(src, &mut notes);
    let devices = devices(src, &mut notes);
    CampaignPlan { objective, pricing, strategy, bid_micros, daily_cap_micros, start, end, geos, devices, notes }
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

#[derive(Debug, PartialEq)]
pub struct NativePlan {
    pub headline: String,
    pub description: String,
    pub cta: String,
    pub brand: String,
    pub logo_url: String,
}

#[derive(Debug, PartialEq)]
pub struct AdPlan {
    pub name: String,
    pub format: CreativeFormat,
    pub slot: Dims,
    pub image_url: String,
    pub click_url: String,
    pub native: Option<NativePlan>,
}

fn first_fitting(texts: &[String], max: usize) -> Option<String> {
    texts.iter().map(|t| t.trim()).find(|t| !t.is_empty() && t.chars().count() <= max).map(str::to_string)
}

fn cut(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect::<String>().trim_end().to_string()
}

fn slot_for(format: CreativeFormat, size: Dims) -> Option<Dims> {
    allowed_sizes(format).iter().map(|&(width, height)| Dims { width, height }).find(|s| fits(size, *s))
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
