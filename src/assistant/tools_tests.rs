use serde_json::json;

use super::*;

#[test]
fn derive_adds_rates_and_skips_division_by_zero() {
    let mut row = json!({ "impressions": 2000, "clicks": 50, "cost": 125.0, "conversions": 4.0 });
    derive(&mut row);
    assert_eq!(row["ctr_percent"], json!(2.5));
    assert_eq!(row["cpc"], json!(2.5));
    assert_eq!(row["cost_per_conversion"], json!(31.25));
    let mut empty = json!({ "impressions": 0, "clicks": 0, "cost": 0, "conversions": 0 });
    derive(&mut empty);
    assert!(
        empty["ctr_percent"].is_null()
            && empty["cpc"].is_null()
            && empty["cost_per_conversion"].is_null()
    );
}

#[test]
fn definitions_are_strict_and_named_once() {
    let defs = definitions();
    let names: Vec<&str> =
        defs.as_array().unwrap().iter().map(|d| d["function"]["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "list_ad_accounts",
            "list_campaigns",
            "get_campaign",
            "daily_metrics",
            "search_terms",
            "keywords"
        ]
    );
    for d in defs.as_array().unwrap() {
        assert_eq!(d["function"]["parameters"]["additionalProperties"], json!(false));
    }
    assert_eq!(defs[2]["function"]["parameters"]["required"], json!(["campaign_id"]));
}

#[test]
fn sort_and_limits_are_checked() {
    assert!(Sort::parse(Some("cost; DROP TABLE x")).is_err());
    assert_eq!(Sort::parse(None).unwrap(), Sort::Cost);
    assert_eq!(limit(&json!({ "limit": 500 }), 20, 50), 50);
    assert_eq!(limit(&json!({ "limit": -3 }), 20, 50), 1);
    assert_eq!(limit(&json!({}), 20, 50), 20);
}
