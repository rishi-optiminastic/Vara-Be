//! Tool descriptions sent to the model (OpenAI-style function schemas).

use serde_json::{json, Value};

use super::tool;

fn range_props() -> Value {
    json!({
        "start_date": { "type": "string", "description": "First day, YYYY-MM-DD. Default: 29 days before end_date." },
        "end_date": { "type": "string", "description": "Last day, YYYY-MM-DD, inclusive. Default: today. Max range 120 days." }
    })
}

fn merge(mut a: Value, b: Value) -> Value {
    if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
    a
}

fn sort_prop() -> Value {
    json!({ "type": "string", "enum": ["cost", "clicks", "impressions", "conversions"], "description": "Sort, highest first. Default cost." })
}

pub fn definitions() -> Value {
    let account = json!({ "type": "string", "description": "Only this ad account (account_id from list_ad_accounts)." });
    let campaign = json!({ "type": "string", "description": "campaign_id from list_campaigns." });
    let terms_props = json!({
        "account_id": account, "campaign_id": campaign, "sort_by": sort_prop(),
        "only_without_conversions": { "type": "boolean", "description": "Only rows with spend but zero conversions." },
        "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Default 25." }
    });
    json!([
        tool("list_ad_accounts", "The Google Ads and Meta Ads accounts connected to this Varaads ad account: currency, time zone, whether import is on, when it last synced and the last day with daily data.", json!({}), &[]),
        tool("list_campaigns", "Campaigns with their status, type/objective, bidding, budget and results (impressions, clicks, cost, conversions, CTR, CPC, cost per conversion) in a date range.",
            merge(json!({
                "platform": { "type": "string", "enum": ["all", "google", "meta"], "description": "Default all." },
                "account_id": account, "sort_by": sort_prop(),
                "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Default 20." }
            }), range_props()), &[]),
        tool("get_campaign", "One campaign in detail: its settings, and its ad groups (Google) or ad sets with targeting (Meta), each with its ads and results in a date range.",
            merge(json!({ "campaign_id": campaign }), range_props()), &["campaign_id"]),
        tool("daily_metrics", "Day-by-day totals per platform (impressions, clicks, cost, conversions, CTR, CPC), for all accounts, one account or one campaign. Use it for trends and to compare periods.",
            merge(json!({ "account_id": account, "campaign_id": campaign }), range_props()), &[]),
        tool("search_terms", "Google Ads only, last 30 days: the searches that triggered ads, with their results. Use it to find wasted spend.", terms_props.clone(), &[]),
        tool("keywords", "Google Ads only, last 30 days: keywords with match type, status and results.", terms_props, &[])
    ])
}
