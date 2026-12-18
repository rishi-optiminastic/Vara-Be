//! Platform-neutral rules for a copied campaign: budget cap, bid, dates,
//! countries and devices. Each platform maps its own bidding and ads; anything
//! that can't carry over becomes a plain-language note naming the platform.

use chrono::{NaiveDate, NaiveDateTime};
use serde_json::Value;

use crate::{
    dto::geo::is_country,
    enums::{BidStrategy, CreativeFormat, DeviceType, Objective, PricingModel},
    helpers::creatives::{allowed_sizes, fits, Dims},
};

pub const MICROS: i64 = 1_000_000;
const DEFAULT_CPC_INR: i64 = 10;
const DEFAULT_CPM_INR: i64 = 100;

pub type Bidding = (Objective, PricingModel, BidStrategy);

/// The campaign facts every platform provides, already in Varaads terms.
pub struct Basics<'a> {
    /// "Google" or "Meta", used in notes.
    pub platform: &'static str,
    /// Budget in micros of the account currency.
    pub budget_micros: Option<i64>,
    /// True when the budget is for the whole run, false when it's per day.
    pub budget_is_total: bool,
    /// Dates as YYYY-MM-DD.
    pub start: Option<&'a str>,
    pub end: Option<&'a str>,
    pub currency: &'a str,
    /// [{"name","countryCode","negative"}]
    pub locations: &'a [Value],
    /// Switched-off device types: DESKTOP, MOBILE, TABLET.
    pub excluded_devices: &'a [String],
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

/// "MAXIMIZE_CLICKS" -> "maximize clicks"
pub fn label(e: &str) -> String {
    e.to_lowercase().replace('_', " ")
}

fn bid(src: &Basics, pricing: PricingModel, notes: &mut Vec<String>) -> i64 {
    let (source, default_inr) = match pricing {
        PricingModel::Cpm => (src.cpm_bid_micros, DEFAULT_CPM_INR),
        _ => (src.cpc_bid_micros, DEFAULT_CPC_INR),
    };
    match source.filter(|_| src.currency == "INR") {
        Some(m) => m.clamp(MICROS, 10_000 * MICROS),
        None => {
            notes.push(format!("Bid set to ₹{default_inr}. Check it before launching."));
            default_inr * MICROS
        }
    }
}

fn daily_cap(src: &Basics, budget_micros: i64, notes: &mut Vec<String>) -> Option<i64> {
    let p = src.platform;
    if src.currency != "INR" {
        notes.push(format!("The {p} budget is in {}; Varaads budgets are in rupees, so no daily cap was set.", src.currency));
        return None;
    }
    let daily = src.budget_micros.filter(|_| !src.budget_is_total)?;
    if daily < 100 * MICROS {
        notes.push(format!("{p}'s daily budget is under ₹100, the Varaads minimum daily cap, so no cap was set."));
        return None;
    }
    if daily > budget_micros {
        notes.push(format!("{p}'s daily budget is more than the total budget you chose, so no daily cap was set."));
        return None;
    }
    Some(daily)
}

fn dates(src: &Basics, today: NaiveDate, notes: &mut Vec<String>) -> (NaiveDateTime, Option<NaiveDateTime>) {
    let parse = |s: Option<&str>| s.and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    let start = parse(src.start).filter(|d| *d > today).unwrap_or(today);
    let end = match parse(src.end) {
        Some(e) if e > start => Some(e),
        Some(_) => {
            notes.push(format!("{}'s end date has passed, so the copy has no end date.", src.platform));
            None
        }
        None => None,
    };
    let at = |d: NaiveDate| d.and_hms_opt(0, 0, 0).expect("valid midnight");
    (at(start), end.map(|d| d.and_hms_opt(23, 59, 59).expect("valid time")))
}

fn geos(src: &Basics, notes: &mut Vec<String>) -> Vec<String> {
    let (mut out, mut narrowed, mut excluded, mut unknown) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for l in src.locations {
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

fn devices(src: &Basics, notes: &mut Vec<String>) -> Vec<DeviceType> {
    let off = |d: &str| src.excluded_devices.iter().any(|x| x == d);
    match (off("DESKTOP"), off("MOBILE")) {
        (true, false) => vec![DeviceType::Mobile],
        (false, true) => vec![DeviceType::Desktop],
        (true, true) => {
            notes.push(format!("{} had both computers and phones switched off; the copy shows on all devices.", src.platform));
            Vec::new()
        }
        (false, false) => Vec::new(),
    }
}

/// The draft's settings for a total budget the advertiser chose (in micros).
/// `notes` already holds what the platform's bidding mapping reported.
pub fn plan_campaign(src: &Basics, (bidding, mut notes): (Bidding, Vec<String>), budget_micros: i64, today: NaiveDate) -> CampaignPlan {
    let (objective, pricing, strategy) = bidding;
    let bid_micros = bid(src, pricing, &mut notes);
    let daily_cap_micros = daily_cap(src, budget_micros, &mut notes);
    let (start, end) = dates(src, today, &mut notes);
    let geos = geos(src, &mut notes);
    let devices = devices(src, &mut notes);
    CampaignPlan { objective, pricing, strategy, bid_micros, daily_cap_micros, start, end, geos, devices, notes }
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

pub fn first_fitting(texts: &[String], max: usize) -> Option<String> {
    texts.iter().map(|t| t.trim()).find(|t| !t.is_empty() && t.chars().count() <= max).map(str::to_string)
}

pub fn cut(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect::<String>().trim_end().to_string()
}

pub fn slot_for(format: CreativeFormat, size: Dims) -> Option<Dims> {
    allowed_sizes(format).iter().map(|&(width, height)| Dims { width, height }).find(|s| fits(size, *s))
}
