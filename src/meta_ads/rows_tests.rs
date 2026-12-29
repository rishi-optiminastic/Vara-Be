use super::*;
use serde_json::json;

#[test]
fn amounts_become_micros_by_currency() {
    assert_eq!(to_micros(50_000, "INR"), 500_000_000); // ₹500.00
    assert_eq!(to_micros(500, "JPY"), 500_000_000); // ¥500
}

#[test]
fn account_status_and_numeric_ids() {
    let a = account(&json!({ "account_id": "123", "name": "Acme", "currency": "INR", "account_status": 3,
        "business": { "name": "Acme Pvt" } }))
    .unwrap();
    assert_eq!((a.status.as_str(), a.business.as_deref()), ("UNPAID", Some("Acme Pvt")));
    assert!(account(&json!({ "account_id": "12/../x" })).is_none());
}

#[test]
fn campaign_budget_prefers_daily_and_dates_are_days() {
    let c = campaign(&json!({ "id": "9", "name": "Diwali", "effective_status": "ACTIVE", "objective": "OUTCOME_TRAFFIC",
        "daily_budget": "50000", "start_time": "2026-10-01T10:00:00+0530" }))
    .unwrap();
    assert_eq!((c.budget, c.start.as_deref()), (Some((50_000, false)), Some("2026-10-01")));
    let life = campaign(&json!({ "id": "9", "lifetime_budget": "900000", "daily_budget": "0" })).unwrap();
    assert_eq!(life.budget, Some((900_000, true)));
}

#[test]
fn insights_add_conversion_actions_only() {
    let (id, m) = metrics(&json!({ "campaign_id": "9", "impressions": "1000", "clicks": "40", "spend": "123.45",
        "actions": [{ "action_type": "purchase", "value": "3" }, { "action_type": "link_click", "value": "40" },
                    { "action_type": "lead", "value": "2" }] }))
    .unwrap();
    assert_eq!((id.as_str(), m.impressions, m.clicks, m.cost_micros, m.conversions), ("9", 1000, 40, 123_450_000, 5.0));
}

#[test]
fn daily_rows_need_every_id_and_a_real_date() {
    let row = json!({ "date_start": "2026-12-20", "date_stop": "2026-12-20", "campaign_id": "1", "adset_id": "2",
        "ad_id": "3", "impressions": "50", "clicks": "2", "spend": "10.5", "actions": [{ "action_type": "lead", "value": "1" }] });
    let d = daily(&row).unwrap();
    assert_eq!((d.date.as_str(), d.campaign.as_str(), d.ad_set.as_str(), d.ad.as_str()), ("2026-12-20", "1", "2", "3"));
    assert_eq!((d.m.impressions, d.m.clicks, d.m.cost_micros, d.m.conversions), (50, 2, 10_500_000, 1.0));
    let mut no_ad = row.clone();
    no_ad.as_object_mut().unwrap().remove("ad_id");
    assert!(daily(&no_ad).is_none());
    let mut bad_date = row;
    bad_date["date_start"] = json!("2026-13-01");
    assert!(daily(&bad_date).is_none());
}

#[test]
fn targeting_locations_devices_and_unsupported() {
    let t = json!({
        "geo_locations": { "countries": ["IN"], "cities": [{ "key": "1", "name": "Pune", "region": "Maharashtra", "country": "IN" }] },
        "excluded_geo_locations": { "regions": [{ "key": "2", "name": "Goa", "country": "IN" }] },
        "device_platforms": ["mobile"], "age_min": 25, "age_max": 44, "genders": [1],
        "flexible_spec": [{ "interests": [{ "id": "6003", "name": "Cricket" }] }]
    });
    let l = locations(&t);
    assert_eq!(l[0], json!({ "name": "IN", "countryCode": "IN", "negative": false }));
    assert_eq!(l[1], json!({ "name": "Pune,Maharashtra,IN", "countryCode": "IN", "negative": false }));
    assert_eq!(l[2], json!({ "name": "Goa,IN", "countryCode": "IN", "negative": true }));
    assert_eq!(devices_off(&t), vec!["DESKTOP".to_string()]);
    assert_eq!(unsupported(&t), vec!["ages 25–44", "one gender", "interests and behaviours"]);
    assert!(unsupported(&json!({ "age_min": 18, "age_max": 65, "genders": [1, 2] })).is_empty());
}

#[test]
fn link_ad_carousel_video_feed_and_post_shapes() {
    let link = ad(&json!({ "id": "1", "adset_id": "5", "name": "A", "creative": { "image_url": "https://x.fbcdn.net/a.jpg",
        "object_story_spec": { "page_id": "77", "link_data": { "name": "Big sale", "message": "Up to 50% off",
            "link": "https://shop.example/", "image_hash": "h1", "call_to_action": { "type": "SHOP_NOW" } } } } }))
    .unwrap();
    assert_eq!((link.kind.as_str(), link.page_id.as_deref(), link.cta.as_deref()), ("IMAGE", Some("77"), Some("SHOP_NOW")));
    assert_eq!((link.headlines.clone(), link.link.as_deref(), link.image_hash.as_deref()), (vec!["Big sale".to_string()], Some("https://shop.example/"), Some("h1")));

    let carousel = ad(&json!({ "id": "2", "adset_id": "5", "creative": { "object_story_spec": { "link_data": {
        "link": "https://shop.example/", "child_attachments": [
            { "name": "Shoes", "picture": "https://x.fbcdn.net/s.jpg" },
            { "name": "Bags", "image_hash": "h2", "link": "https://shop.example/bags" }] } } } }))
    .unwrap();
    assert_eq!(carousel.kind, "CAROUSEL");
    assert_eq!(carousel.cards[0].link.as_deref(), Some("https://shop.example/"));
    assert_eq!(carousel.cards[1].image_hash.as_deref(), Some("h2"));

    let video = ad(&json!({ "id": "3", "adset_id": "5", "creative": { "video_id": "v", "object_story_spec": { "video_data": { "title": "T" } } } })).unwrap();
    assert_eq!(video.kind, "VIDEO");
    assert_eq!(video.video_id.as_deref(), Some("v"));

    let feed = ad(&json!({ "id": "4", "adset_id": "5", "creative": { "asset_feed_spec": {
        "images": [{ "hash": "h3" }], "titles": [{ "text": "One" }, { "text": "Two" }], "bodies": [{ "text": "Body" }],
        "link_urls": [{ "website_url": "https://shop.example/" }], "call_to_action_types": ["LEARN_MORE"] } } }))
    .unwrap();
    assert_eq!((feed.kind.as_str(), feed.headlines.len(), feed.image_hash.as_deref()), ("IMAGE", 2, Some("h3")));

    let post = ad(&json!({ "id": "6", "adset_id": "5", "creative": { "body": "Hello" } })).unwrap();
    assert_eq!(post.kind, "POST");
}

#[test]
fn targeting_summary_keeps_every_kind_of_targeting() {
    let t = json!({
        "age_min": 21, "age_max": 45, "genders": [2],
        "geo_locations": { "countries": ["IN"], "cities": [{ "key": "1", "name": "Mumbai", "region": "Maharashtra", "country": "IN" }],
                           "location_types": ["home", "recent"] },
        "excluded_geo_locations": { "countries": ["PK"] },
        "locales": [6, 24],
        "flexible_spec": [
            { "interests": [{ "id": "1", "name": "T-shirts" }, { "id": "2", "name": "Streetwear" }],
              "behaviors": [{ "id": "3", "name": "Engaged shoppers" }] },
            { "life_events": [{ "id": "4", "name": "Birthday in a week" }] }
        ],
        "exclusions": { "interests": [{ "id": "5", "name": "Formal wear" }] },
        "custom_audiences": [{ "id": "9", "name": "Site visitors 30d" }],
        "publisher_platforms": ["facebook", "instagram"],
        "instagram_positions": ["stream", "reels"],
        "device_platforms": ["mobile"],
        "targeting_automation": { "advantage_audience": 1 }
    });
    let out = super::targeting_summary(&t);
    let rows = out["rows"].as_array().unwrap();
    let get = |l: &str| rows.iter().find(|r| r["label"] == l).map(|r| r["values"].clone()).unwrap_or_else(|| panic!("no row {l}: {out}"));
    assert_eq!(get("Age"), json!(["21–45"]));
    assert_eq!(get("Gender"), json!(["Women"]));
    assert_eq!(get("Locations"), json!(["IN", "Mumbai, Maharashtra, IN"]));
    assert_eq!(get("Excluded locations"), json!(["PK"]));
    assert_eq!(get("Location type"), json!(["home", "recent"]));
    assert_eq!(get("Languages (Meta IDs)"), json!(["6", "24"]));
    assert_eq!(get("Interests"), json!(["T-shirts", "Streetwear"]));
    assert_eq!(get("Behaviors"), json!(["Engaged shoppers"]));
    assert_eq!(get("And also (2) · Life events"), json!(["Birthday in a week"]));
    assert_eq!(get("Excluded · Interests"), json!(["Formal wear"]));
    assert_eq!(get("Custom audiences"), json!(["Site visitors 30d"]));
    assert_eq!(get("Platforms"), json!(["Facebook", "Instagram"]));
    assert_eq!(get("Instagram positions"), json!(["Stream", "Reels"]));
    assert_eq!(get("Devices"), json!(["Mobile"]));
    assert_eq!(get("Advantage+ audience"), json!(["On"]));
    assert_eq!(out["raw"], t);
}

#[test]
fn no_placements_means_automatic() {
    let out = super::targeting_summary(&json!({ "geo_locations": { "countries": ["IN"] } }));
    let rows = out["rows"].as_array().unwrap();
    assert!(rows.iter().any(|r| r["values"] == json!(["Advantage+ placements (automatic)"])));
    assert!(rows.iter().any(|r| r["label"] == "Age" && r["values"] == json!(["18–65+"])));
}
