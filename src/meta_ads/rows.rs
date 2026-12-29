//! The Graph API fields Varaads reads, and how each reply row becomes a plain
//! struct. Amounts arrive in the account currency's smallest unit (paise for
//! INR) and are stored as micros.

use serde_json::{json, Value};

// No business{name}: it needs business_management, and Varaads asks only for ads_read.
pub const F_ACCOUNTS: &str = "account_id,name,currency,timezone_name,account_status";
pub const F_CAMPAIGNS: &str =
    "id,name,effective_status,objective,daily_budget,lifetime_budget,bid_strategy,start_time,stop_time";
pub const F_AD_SETS: &str = "id,name,campaign_id,effective_status,daily_budget,lifetime_budget,bid_amount,\
bid_strategy,billing_event,optimization_goal,targeting,start_time,end_time";
pub const F_ADS: &str = "id,name,adset_id,effective_status,creative{id,title,body,image_url,image_hash,thumbnail_url,\
link_url,object_url,call_to_action_type,object_story_spec,asset_feed_spec,video_id}";
pub const F_INSIGHTS: &str = "campaign_id,impressions,clicks,spend,actions";
/// Daily results per ad (ad sets and campaigns are added up from these).
pub const F_DAILY: &str = "campaign_id,adset_id,ad_id,impressions,clicks,spend,actions";

/// Currencies Meta counts in whole units (no cents).
const WHOLE_UNIT: [&str; 11] = ["CLP", "COP", "CRC", "HUF", "ISK", "IDR", "JPY", "KRW", "PYG", "TWD", "VND"];

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty()).map(str::to_string)
}

fn num(v: &Value, k: &str) -> Option<i64> {
    match v.get(k)? {
        Value::String(x) => x.parse().ok(),
        Value::Number(n) => n.as_i64(),
        _ => None,
    }
}

/// An amount in the currency's smallest unit -> micros.
pub fn to_micros(minor: i64, currency: &str) -> i64 {
    let per_unit = if WHOLE_UNIT.contains(&currency) { 1 } else { 100 };
    minor.saturating_mul(1_000_000 / per_unit)
}

/// "2026-10-01T10:00:00+0530" -> "2026-10-01"
fn day(v: &Value, k: &str) -> Option<String> {
    s(v, k).filter(|d| d.len() >= 10).map(|d| d[..10].to_string())
}

pub struct Account {
    pub account_id: String,
    pub name: String,
    pub currency: String,
    pub time_zone: Option<String>,
    pub status: String,
    pub business: Option<String>,
}

pub fn account(v: &Value) -> Option<Account> {
    let status = match num(v, "account_status") {
        Some(1) => "ACTIVE",
        Some(2) => "DISABLED",
        Some(3 | 8 | 9) => "UNPAID",
        Some(7) => "IN_REVIEW",
        Some(100 | 101) => "CLOSED",
        _ => "OTHER",
    };
    Some(Account {
        account_id: s(v, "account_id").filter(|id| id.chars().all(|c| c.is_ascii_digit()))?,
        name: s(v, "name").unwrap_or_else(|| "Ad account".into()),
        currency: s(v, "currency").unwrap_or_else(|| "USD".into()),
        time_zone: s(v, "timezone_name"),
        status: status.into(),
        business: v.pointer("/business/name").and_then(Value::as_str).map(str::to_string),
    })
}

pub struct Campaign {
    pub meta_id: String,
    pub name: String,
    pub status: String,
    pub objective: String,
    pub bid_strategy: Option<String>,
    /// (amount in minor units, is it for the whole run)
    pub budget: Option<(i64, bool)>,
    pub start: Option<String>,
    pub end: Option<String>,
}

pub fn campaign(v: &Value) -> Option<Campaign> {
    let budget = num(v, "daily_budget").filter(|b| *b > 0).map(|b| (b, false))
        .or_else(|| num(v, "lifetime_budget").filter(|b| *b > 0).map(|b| (b, true)));
    Some(Campaign {
        meta_id: s(v, "id")?,
        name: s(v, "name").unwrap_or_default(),
        status: s(v, "effective_status").unwrap_or_else(|| "UNKNOWN".into()),
        objective: s(v, "objective").unwrap_or_else(|| "UNKNOWN".into()),
        bid_strategy: s(v, "bid_strategy"),
        budget,
        start: day(v, "start_time"),
        end: day(v, "stop_time"),
    })
}

pub struct AdSet {
    pub meta_id: String,
    pub campaign_meta_id: String,
    pub name: String,
    pub status: String,
    pub budget: Option<(i64, bool)>,
    pub bid_amount: Option<i64>,
    pub bid_strategy: Option<String>,
    pub billing_event: Option<String>,
    pub optimization_goal: Option<String>,
    pub targeting: Value,
    pub start: Option<String>,
    pub end: Option<String>,
}

pub fn ad_set(v: &Value) -> Option<AdSet> {
    let budget = num(v, "daily_budget").filter(|b| *b > 0).map(|b| (b, false))
        .or_else(|| num(v, "lifetime_budget").filter(|b| *b > 0).map(|b| (b, true)));
    Some(AdSet {
        meta_id: s(v, "id")?,
        campaign_meta_id: s(v, "campaign_id")?,
        name: s(v, "name").unwrap_or_default(),
        status: s(v, "effective_status").unwrap_or_else(|| "UNKNOWN".into()),
        budget,
        bid_amount: num(v, "bid_amount").filter(|b| *b > 0),
        bid_strategy: s(v, "bid_strategy"),
        billing_event: s(v, "billing_event"),
        optimization_goal: s(v, "optimization_goal"),
        targeting: v.get("targeting").cloned().unwrap_or(Value::Null),
        start: day(v, "start_time"),
        end: day(v, "end_time"),
    })
}

#[derive(Default, Clone, Copy)]
pub struct Metrics {
    pub impressions: i64,
    pub clicks: i64,
    pub cost_micros: i64,
    pub conversions: f64,
}

/// Results Meta reports that count as conversions here.
const CONVERSION_ACTIONS: [&str; 4] = ["purchase", "lead", "complete_registration", "app_install"];

fn values(v: &Value) -> Metrics {
    let spend: f64 = s(v, "spend").and_then(|x| x.parse().ok()).unwrap_or(0.0);
    let conversions = v
        .get("actions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|x| x.get("action_type").and_then(Value::as_str).is_some_and(|t| CONVERSION_ACTIONS.contains(&t)))
                .filter_map(|x| s(x, "value")?.parse::<f64>().ok())
                .sum()
        })
        .unwrap_or(0.0);
    Metrics {
        impressions: num(v, "impressions").unwrap_or(0),
        clicks: num(v, "clicks").unwrap_or(0),
        cost_micros: (spend * 1_000_000.0).round() as i64,
        conversions,
    }
}

pub fn metrics(v: &Value) -> Option<(String, Metrics)> {
    Some((s(v, "campaign_id")?, values(v)))
}

/// One ad's results on one day (the ad account's own calendar day).
pub struct Daily {
    pub date: String,
    pub campaign: String,
    pub ad_set: String,
    pub ad: String,
    pub m: Metrics,
}

pub fn daily(v: &Value) -> Option<Daily> {
    let date = s(v, "date_start").filter(|d| d.len() == 10 && chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok())?;
    Some(Daily { date, campaign: s(v, "campaign_id")?, ad_set: s(v, "adset_id")?, ad: s(v, "ad_id")?, m: values(v) })
}

/// Locations of one ad set as [{"name","countryCode","negative"}]: whole
/// countries, plus regions, cities and postcodes named with their country.
pub fn locations(targeting: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for (key, negative) in [("geo_locations", false), ("excluded_geo_locations", true)] {
        let Some(g) = targeting.get(key) else { continue };
        for cc in g.get("countries").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            out.push(json!({ "name": cc, "countryCode": cc, "negative": negative }));
        }
        for kind in ["regions", "cities", "zips", "custom_locations", "places", "geo_markets", "electoral_districts"] {
            for l in g.get(kind).and_then(Value::as_array).into_iter().flatten() {
                let cc = s(l, "country").unwrap_or_default();
                let place = s(l, "name").or_else(|| s(l, "address_string")).or_else(|| s(l, "key")).unwrap_or_else(|| kind.replace('_', " "));
                let region = s(l, "region").filter(|r| kind == "cities" && *r != place);
                let name = [Some(place), region, Some(cc.clone()).filter(|c| !c.is_empty())].into_iter().flatten().collect::<Vec<_>>().join(",");
                out.push(json!({ "name": name, "countryCode": cc, "negative": negative }));
            }
        }
    }
    out
}

/// Device types an ad set leaves out (Meta lists the ones it includes).
pub fn devices_off(targeting: &Value) -> Vec<String> {
    let on: Vec<&str> = targeting.get("device_platforms").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    match (on.contains(&"mobile"), on.contains(&"desktop")) {
        (true, false) => vec!["DESKTOP".into()],
        (false, true) => vec!["MOBILE".into()],
        _ => Vec::new(),
    }
}

/// Targeting Varaads can't copy, in words: age, gender, interests, audiences.
pub fn unsupported(targeting: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let (min, max) = (num(targeting, "age_min").unwrap_or(18), num(targeting, "age_max").unwrap_or(65));
    if min > 18 || max < 65 {
        out.push(format!("ages {min}–{max}"));
    }
    if targeting.get("genders").and_then(Value::as_array).is_some_and(|g| g.len() == 1) {
        out.push("one gender".into());
    }
    let has = |k: &str| targeting.get(k).is_some_and(|v| v.as_array().map_or(!v.is_null(), |a| !a.is_empty()));
    if has("flexible_spec") || has("interests") || has("behaviors") {
        out.push("interests and behaviours".into());
    }
    if has("custom_audiences") || has("excluded_custom_audiences") {
        out.push("custom audiences".into());
    }
    if has("locales") {
        out.push("languages".into());
    }
    out
}

#[path = "rows_ads.rs"]
mod ads;
pub use ads::{ad, Ad};

#[path = "rows_targeting.rs"]
mod targeting;
pub use targeting::targeting_summary;

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
