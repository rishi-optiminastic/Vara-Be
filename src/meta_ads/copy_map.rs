//! Pure rules for turning an imported Meta campaign into a Varaads draft:
//! the objective and bidding, and which ads (or carousel cards) can run here.
//! Budget, dates, countries and devices follow the shared rules. Anything that
//! can't carry over becomes a plain-language note.

use chrono::NaiveDate;
use serde_json::Value;

use crate::{
    ads_import::plan::{self, cut, first_fitting, label, slot_for, AdPlan, Basics, Bidding, CampaignPlan, NativePlan},
    enums::{BidStrategy, CreativeFormat, Objective, PricingModel},
    helpers::{creatives::Dims, validation::is_click_url},
};

pub struct SourceCampaign {
    pub objective: String,
    pub budget_micros: Option<i64>,
    pub budget_is_total: bool,
    pub start: Option<String>,
    pub end: Option<String>,
    pub currency: String,
    pub locations: Vec<Value>,
    pub excluded_devices: Vec<String>,
    pub unsupported: Vec<String>,
    /// The first ad set's bidding: (billing event, bid strategy, bid cap in micros).
    pub first_set: Option<(Option<String>, Option<String>, Option<i64>)>,
}

fn objective(meta: &str, notes: &mut Vec<String>) -> (Objective, PricingModel) {
    match meta {
        "OUTCOME_AWARENESS" | "BRAND_AWARENESS" | "REACH" | "VIDEO_VIEWS" => (Objective::Awareness, PricingModel::Cpm),
        "OUTCOME_TRAFFIC" | "LINK_CLICKS" => (Objective::Traffic, PricingModel::Cpc),
        "OUTCOME_SALES" | "OUTCOME_LEADS" | "OUTCOME_APP_PROMOTION" | "CONVERSIONS" | "LEAD_GENERATION"
        | "PRODUCT_CATALOG_SALES" | "APP_INSTALLS" => {
            notes.push("Conversion bidding isn't available on Varaads yet, so bidding is automatic cost-per-click.".into());
            (Objective::Conversions, PricingModel::Cpc)
        }
        other => {
            notes.push(format!("Meta's {} objective has no Varaads match, so the copy aims for clicks.", label(other)));
            (Objective::Traffic, PricingModel::Cpc)
        }
    }
}

/// Objective, pricing, strategy, and the CPC bid cap if Meta had one per click.
fn bidding(src: &SourceCampaign, notes: &mut Vec<String>) -> (Bidding, Option<i64>) {
    let (objective, pricing) = objective(&src.objective, notes);
    let capped = src.first_set.as_ref().and_then(|(billing, strategy, amount)| {
        let per_click = billing.as_deref() == Some("LINK_CLICKS");
        let cap = matches!(strategy.as_deref(), Some("LOWEST_COST_WITH_BID_CAP" | "COST_CAP"));
        (per_click && cap && pricing == PricingModel::Cpc).then_some(*amount).flatten()
    });
    let strategy = if capped.is_some() { BidStrategy::Manual } else { BidStrategy::Auto };
    ((objective, pricing, strategy), capped)
}

/// The draft's settings for a total budget the advertiser chose (in micros).
pub fn plan_campaign(src: &SourceCampaign, budget_micros: i64, today: NaiveDate) -> CampaignPlan {
    let mut notes = Vec::new();
    let (b, cpc) = bidding(src, &mut notes);
    if !src.unsupported.is_empty() {
        notes.push(format!(
            "Meta's targeting by {} is kept on each ad group for reference; Varaads delivers by country and device only.",
            src.unsupported.join(", ")
        ));
    }
    let basics = Basics {
        platform: "Meta",
        budget_micros: src.budget_micros,
        budget_is_total: src.budget_is_total,
        start: src.start.as_deref(),
        end: src.end.as_deref(),
        currency: &src.currency,
        locations: &src.locations,
        excluded_devices: &src.excluded_devices,
        cpc_bid_micros: cpc,
        cpm_bid_micros: None,
    };
    plan::plan_campaign(&basics, (b, notes), budget_micros, today)
}

/// One imported ad (or carousel card source).
pub struct SourceAd {
    pub meta_id: String,
    pub name: String,
    pub kind: String,
    pub headlines: Vec<String>,
    pub bodies: Vec<String>,
    pub descriptions: Vec<String>,
    pub link: Option<String>,
    pub cta: Option<String>,
    pub image_url: Option<String>,
    pub page_name: Option<String>,
    pub logo_url: Option<String>,
    /// [{headline, description, link, imageUrl}]
    pub cards: Vec<Value>,
    /// Video ads: {id, title, url, thumbUrl, seconds}.
    pub video: Option<Value>,
}

/// An ad that can be copied once its image is downloaded and fits a slot.
#[derive(Debug, PartialEq)]
pub struct Candidate {
    pub name: String,
    pub image_url: String,
    pub click_url: String,
    pub native: NativePlan,
}

fn cta_text(cta: Option<&str>) -> String {
    let t = match cta {
        None | Some("NO_BUTTON") => "Learn more".to_string(),
        Some(c) => {
            let l = label(c);
            let mut chars = l.chars();
            chars.next().map(|f| f.to_uppercase().chain(chars).collect()).unwrap_or_default()
        }
    };
    cut(&t, 20)
}

fn text(ad: &SourceAd, card: Option<&Value>) -> Result<(String, String), String> {
    let card_text = |k: &str| card.and_then(|c| c.get(k)).and_then(Value::as_str).map(str::to_string);
    let mut heads: Vec<String> = card_text("headline").into_iter().collect();
    heads.extend(ad.headlines.iter().cloned());
    heads.extend(ad.bodies.iter().filter(|b| !b.contains('\n')).cloned());
    let headline = first_fitting(&heads, 50).ok_or_else(|| format!("{}: no headline of 50 characters or fewer.", ad.name))?;
    let mut bodies: Vec<String> = ad.bodies.clone();
    bodies.extend(card_text("description"));
    bodies.extend(ad.descriptions.iter().cloned());
    let description = first_fitting(&bodies, 150)
        .or_else(|| bodies.iter().find(|b| !b.trim().is_empty()).map(|b| format!("{}…", cut(b, 149))))
        .ok_or_else(|| format!("{}: it has no text to use as the description.", ad.name))?;
    Ok((headline, description))
}

fn candidate(ad: &SourceAd, (name, card): (String, Option<&Value>), account: &str) -> Result<Candidate, String> {
    let from_card = |k: &str| card.and_then(|c| c.get(k)).and_then(Value::as_str).map(str::to_string);
    let link = from_card("link").or_else(|| ad.link.clone());
    let click_url = link.filter(|u| is_click_url(u)).ok_or_else(|| format!("{name}: its website link isn't an https:// address."))?;
    let image_url = from_card("imageUrl").or_else(|| ad.image_url.clone()).ok_or_else(|| format!("{name}: the image wasn't available."))?;
    let logo_url = ad.logo_url.clone().ok_or_else(|| format!("{name}: its Facebook Page picture couldn't be read, and native ads need a logo."))?;
    let (headline, description) = text(ad, card).map_err(|e| e.replacen(&ad.name, &name, 1))?;
    let brand = cut(ad.page_name.as_deref().unwrap_or(account), 30);
    let native = NativePlan { headline, description, cta: cta_text(ad.cta.as_deref()), brand, logo_url };
    Ok(Candidate { name, image_url, click_url, native })
}

/// The ads one Meta ad becomes (one per carousel card), or why it can't be copied.
pub fn candidates(ad: &SourceAd, account: &str) -> Vec<Result<Candidate, String>> {
    let name = if ad.name.trim().chars().count() >= 2 { cut(&ad.name, 110) } else { format!("Meta ad {}", ad.meta_id) };
    match ad.kind.as_str() {
        "VIDEO" => {
            let v = ad.video.as_ref();
            let title = v.and_then(|v| v.get("title")).and_then(Value::as_str);
            let secs = v.and_then(|v| v.get("seconds")).and_then(Value::as_f64);
            let video = super::copy_groups::video_label(title, secs);
            vec![Err(format!("{name}: video ad with the video \"{video}\". The video stays on Meta and wasn't copied; upload it in Varaads to run this ad."))]
        }
        "CATALOG" => vec![Err(format!("{name}: catalogue ads build themselves from a product feed, so they can't be copied."))],
        "POST" => vec![Err(format!("{name}: it has no image with a website link, so it can't run on Varaads."))],
        "CAROUSEL" => ad
            .cards
            .iter()
            .enumerate()
            .map(|(i, c)| candidate(ad, (format!("{name} · card {}", i + 1), Some(c)), account))
            .collect(),
        _ => vec![candidate(ad, (name, None), account)],
    }
}

/// The final ad once the image's real size is known: native if it fits a
/// native size, otherwise a banner if it fits a banner size.
pub fn finish(c: Candidate, size: Dims) -> Result<AdPlan, String> {
    if let Some(slot) = slot_for(CreativeFormat::Native, size) {
        return Ok(AdPlan { name: c.name, format: CreativeFormat::Native, slot, image_url: c.image_url, click_url: c.click_url, native: Some(c.native) });
    }
    if let Some(slot) = slot_for(CreativeFormat::Banner, size) {
        return Ok(AdPlan { name: c.name, format: CreativeFormat::Banner, slot, image_url: c.image_url, click_url: c.click_url, native: None });
    }
    Err(format!(
        "{}: the image is {}×{}; Varaads native ads need 1200×628, 1200×1200 or 300×250 (or larger at the same shape).",
        c.name, size.width, size.height
    ))
}

#[cfg(test)]
#[path = "copy_map_tests.rs"]
mod tests;
