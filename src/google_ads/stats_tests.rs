use chrono::NaiveDate;
use serde_json::json;

use super::*;

#[test]
fn queries_cover_90_days_up_to_today() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();
    let q = q_campaign_daily(today);
    assert!(q.contains("segments.date BETWEEN '2026-09-30' AND '2026-12-29'"), "{q}");
    assert!(q_ad_group_daily(today).contains("FROM ad_group WHERE segments.date BETWEEN"));
}

#[test]
fn daily_rows_parse_campaign_and_ad_group_levels() {
    let c = daily(&json!({"campaign": {"id": "501"}, "segments": {"date": "2026-12-01"},
        "metrics": {"impressions": "100", "clicks": 4, "costMicros": "2500000", "conversions": 1.5}})).unwrap();
    assert_eq!(
        (c.campaign.as_str(), c.ad_group.as_str(), c.date.as_str()),
        ("501", "", "2026-12-01")
    );
    assert_eq!(
        c.m,
        Figures { impressions: 100, clicks: 4, cost_micros: 2_500_000, conversions: 1.5 }
    );
    let g = daily(&json!({"campaign": {"id": "501"}, "adGroup": {"id": "601"}, "segments": {"date": "2026-12-02"}})).unwrap();
    assert_eq!(g.ad_group, "601");
    assert_eq!(g.m, Figures::default());
    assert!(daily(&json!({"campaign": {"id": "501"}, "segments": {"date": "yesterday"}})).is_none());
    assert!(daily(&json!({"segments": {"date": "2026-12-02"}})).is_none());
}

#[test]
fn keywords_and_terms_parse_and_merge() {
    let k = keyword(&json!({"campaign": {"id": "1"}, "adGroup": {"id": "2"}, "adGroupCriterion": {"criterionId": "33",
        "keyword": {"text": "brass lamp", "matchType": "PHRASE"}, "status": "ENABLED"}, "metrics": {"costMicros": "9"}})).unwrap();
    assert_eq!(
        (k.text.as_str(), k.match_type.as_str(), k.m.cost_micros),
        ("brass lamp", "PHRASE", 9)
    );
    let row = |term: &str, cost: &str| {
        json!({"campaign": {"id": "1"}, "adGroup": {"id": "2"},
        "searchTermView": {"searchTerm": term, "status": "NONE"}, "metrics": {"costMicros": cost, "clicks": "1"}})
    };
    assert!(search_term(&row("  ", "1")).is_none());
    let merged = merge_terms(vec![
        search_term(&row("Free lamps", "5")).unwrap(),
        search_term(&row("free lamps", "7")).unwrap(),
        search_term(&row("lamp shop", "1")).unwrap(),
    ]);
    assert_eq!(merged.len(), 2);
    assert_eq!((merged[0].m.cost_micros, merged[0].m.clicks), (12, 2));
}
