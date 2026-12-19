//! What a copied ad group keeps from its Meta ad set: the ad set's settings,
//! its full targeting and its video ads, shown on the Varaads campaign for
//! reference (Varaads delivers by country and device only), plus the ad
//! set's daily budget as the ad group's daily cap where it can apply.

use serde_json::{json, Value};
use sqlx::Row;

use super::copy_map::SourceAd;
use crate::{
    ads_import::plan::{label, MICROS},
    error::AppResult,
    state::AppState,
};

const MAX_AD_SETS: i64 = 20;

/// One imported ad set, as stored.
pub struct SourceSet {
    pub meta_id: String,
    pub name: String,
    pub goal: Option<String>,
    pub billing: Option<String>,
    pub strategy: Option<String>,
    pub bid_micros: Option<i64>,
    pub budget_micros: Option<i64>,
    pub budget_is_total: bool,
    pub start: Option<String>,
    pub end: Option<String>,
    /// {"rows": [{"label", "values"}], "raw": {...}}
    pub targeting: Value,
    /// (ad name, video title, seconds) of each video ad.
    pub videos: Vec<(String, Option<String>, Option<f64>)>,
}

fn money(micros: i64, currency: &str) -> String {
    let amount = micros as f64 / MICROS as f64;
    if currency == "INR" { format!("₹{amount:.2}") } else { format!("{amount:.2} {currency}") }
}

fn row(rows: &mut Vec<Value>, label: &str, value: Option<String>) {
    if let Some(v) = value {
        rows.push(json!({ "label": label, "values": [v] }));
    }
}

/// "Moon Tee (0:15)" for a video's title and length.
pub fn video_label(title: Option<&str>, seconds: Option<f64>) -> String {
    let len = seconds.filter(|s| *s > 0.0).map(|s| {
        let s = s.round() as i64;
        format!(" ({}:{:02})", s / 60, s % 60)
    });
    format!("{}{}", title.unwrap_or("untitled video"), len.unwrap_or_default())
}

fn settings(s: &SourceSet, currency: &str) -> Vec<Value> {
    let mut rows = Vec::new();
    row(&mut rows, "Meta ad set", Some(format!("{} ({})", s.name, s.meta_id)));
    row(&mut rows, "Optimisation goal", s.goal.as_deref().map(label));
    row(&mut rows, "Billing event", s.billing.as_deref().map(label));
    row(&mut rows, "Bid strategy", s.strategy.as_deref().map(label));
    row(&mut rows, "Bid amount", s.bid_micros.map(|b| money(b, currency)));
    let period = if s.budget_is_total { "total" } else { "per day" };
    row(&mut rows, "Ad set budget", s.budget_micros.map(|b| format!("{} {period}", money(b, currency))));
    let schedule = s.start.as_ref().map(|st| format!("{st} → {}", s.end.as_deref().unwrap_or("no end date")));
    row(&mut rows, "Schedule", schedule);
    rows
}

/// The ad group's kept settings and its daily cap (rupee daily budgets of
/// ₹100 or more only; Varaads' minimum daily cap is ₹100).
pub fn imported(s: &SourceSet, currency: &str) -> (Value, Option<i64>) {
    let targeting = s.targeting.get("rows").cloned().unwrap_or_else(|| json!([]));
    let videos: Vec<Value> = s
        .videos
        .iter()
        .map(|(ad, title, secs)| json!({ "ad": ad, "video": video_label(title.as_deref(), *secs) }))
        .collect();
    let value = json!({
        "platform": "Meta",
        "settings": settings(s, currency),
        "targeting": targeting,
        "rawTargeting": s.targeting.get("raw").cloned().unwrap_or(Value::Null),
        "videoAds": videos,
    });
    let cap = s.budget_micros.filter(|b| currency == "INR" && !s.budget_is_total && *b >= 100 * MICROS);
    (value, cap)
}

async fn load_ads(state: &AppState, set: &str) -> AppResult<Vec<SourceAd>> {
    let rows = sqlx::query(
        r#"SELECT "metaId", name, kind, headlines, bodies, descriptions, "linkUrl", "ctaType", "imageUrl",
                  "pageName", "logoUrl", cards, video
           FROM meta_ads_ad WHERE "adSetId" = $1 ORDER BY "metaId""#,
    )
    .bind(set)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .iter()
        .map(|a| SourceAd {
            meta_id: a.get(0), name: a.get(1), kind: a.get(2), headlines: a.get(3), bodies: a.get(4),
            descriptions: a.get(5), link: a.get(6), cta: a.get(7), image_url: a.get(8), page_name: a.get(9),
            logo_url: a.get(10), cards: a.get::<Value, _>(11).as_array().cloned().unwrap_or_default(),
            video: a.get(12),
        })
        .collect())
}

fn source_set(r: &sqlx::postgres::PgRow, ads: &[SourceAd]) -> SourceSet {
    let videos = ads
        .iter()
        .filter(|a| a.kind == "VIDEO")
        .map(|a| {
            let v = a.video.clone().unwrap_or(Value::Null);
            (a.name.clone(), v.get("title").and_then(Value::as_str).map(str::to_string), v.get("seconds").and_then(Value::as_f64))
        })
        .collect();
    SourceSet {
        meta_id: r.get(1), name: r.get(2), goal: r.get(3), billing: r.get(4), strategy: r.get(5), bid_micros: r.get(6),
        budget_micros: r.get(7), budget_is_total: r.get(8), start: r.get(9), end: r.get(10), targeting: r.get(11), videos,
    }
}

/// The campaign's ad sets (first 20 by name) with their ads.
pub async fn load(state: &AppState, campaign: &str) -> AppResult<Vec<(SourceSet, Vec<SourceAd>)>> {
    let sets = sqlx::query(
        r#"SELECT id, "metaId", name, "optimizationGoal", "billingEvent", "bidStrategy", "bidAmountMicros",
                  "budgetMicros", "budgetIsTotal", "startDate", "endDate", targeting
           FROM meta_ads_ad_set WHERE "campaignId" = $1 ORDER BY name LIMIT $2"#,
    )
    .bind(campaign)
    .bind(MAX_AD_SETS)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for r in &sets {
        let ads = load_ads(state, &r.get::<String, _>(0)).await?;
        out.push((source_set(r, &ads), ads));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{imported, video_label, SourceSet, MICROS};

    fn set(budget: Option<i64>, total: bool) -> SourceSet {
        SourceSet {
            meta_id: "77".into(), name: "Moon Tee".into(), goal: Some("LANDING_PAGE_VIEWS".into()),
            billing: Some("IMPRESSIONS".into()), strategy: Some("LOWEST_COST_WITHOUT_CAP".into()), bid_micros: None,
            budget_micros: budget, budget_is_total: total, start: Some("2025-07-18".into()), end: None,
            targeting: json!({ "rows": [{ "label": "Age", "values": ["18–65+"] }], "raw": { "age_min": 18 } }),
            videos: vec![("Moon Tee".into(), Some("Moon reel".into()), Some(15.0))],
        }
    }

    #[test]
    fn keeps_settings_targeting_and_videos() {
        let (v, cap) = imported(&set(Some(500 * MICROS), false), "INR");
        assert_eq!(cap, Some(500 * MICROS));
        let settings = v["settings"].to_string();
        for want in ["Moon Tee (77)", "landing page views", "impressions", "₹500.00 per day", "2025-07-18 → no end date"] {
            assert!(settings.contains(want), "{want} missing from {settings}");
        }
        assert_eq!(v["targeting"], json!([{ "label": "Age", "values": ["18–65+"] }]));
        assert_eq!(v["rawTargeting"], json!({ "age_min": 18 }));
        assert_eq!(v["videoAds"], json!([{ "ad": "Moon Tee", "video": "Moon reel (0:15)" }]));
    }

    #[test]
    fn daily_cap_only_for_rupee_daily_budgets_of_100_or_more() {
        assert_eq!(imported(&set(Some(99 * MICROS), false), "INR").1, None);
        assert_eq!(imported(&set(Some(500 * MICROS), true), "INR").1, None);
        assert_eq!(imported(&set(Some(500 * MICROS), false), "USD").1, None);
    }

    #[test]
    fn video_labels() {
        assert_eq!(video_label(None, None), "untitled video");
        assert_eq!(video_label(Some("Reel"), Some(125.0)), "Reel (2:05)");
    }
}
