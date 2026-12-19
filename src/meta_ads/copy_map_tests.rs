use super::*;
use crate::{ads_import::plan::MICROS, enums::DeviceType};
use serde_json::json;

fn src() -> SourceCampaign {
    SourceCampaign {
        objective: "OUTCOME_TRAFFIC".into(),
        budget_micros: Some(500 * MICROS),
        budget_is_total: false,
        start: Some("2026-10-01".into()),
        end: None,
        currency: "INR".into(),
        locations: vec![json!({ "name": "IN", "countryCode": "IN", "negative": false })],
        excluded_devices: vec!["DESKTOP".into()],
        unsupported: vec![],
        first_set: Some((Some("IMPRESSIONS".into()), Some("LOWEST_COST_WITHOUT_CAP".into()), None)),
    }
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 17).unwrap()
}

#[test]
fn traffic_campaign_is_auto_cpc_with_daily_cap_country_and_mobile() {
    let p = plan_campaign(&src(), 20_000 * MICROS, today());
    assert_eq!((p.objective, p.pricing, p.strategy), (Objective::Traffic, PricingModel::Cpc, BidStrategy::Auto));
    assert_eq!((p.daily_cap_micros, p.geos.clone(), p.devices.clone()), (Some(500 * MICROS), vec!["IN".to_string()], vec![DeviceType::Mobile]));
    assert!(p.notes.iter().any(|n| n.contains("Bid set to ₹10")));
}

#[test]
fn per_click_bid_cap_becomes_a_manual_bid() {
    let mut s = src();
    s.first_set = Some((Some("LINK_CLICKS".into()), Some("LOWEST_COST_WITH_BID_CAP".into()), Some(15 * MICROS)));
    let p = plan_campaign(&s, 20_000 * MICROS, today());
    assert_eq!((p.strategy, p.bid_micros), (BidStrategy::Manual, 15 * MICROS));
}

#[test]
fn sales_and_awareness_objectives_and_unsupported_targeting() {
    let mut s = src();
    s.objective = "OUTCOME_SALES".into();
    s.unsupported = vec!["ages 25–44".into(), "interests and behaviours".into()];
    let p = plan_campaign(&s, 20_000 * MICROS, today());
    assert_eq!(p.objective, Objective::Conversions);
    assert!(p.notes.iter().any(|n| n.contains("Conversion bidding")));
    assert!(p.notes.iter().any(|n| n.contains("ages 25–44, interests and behaviours")));
    s.objective = "OUTCOME_AWARENESS".into();
    assert_eq!(plan_campaign(&s, 20_000 * MICROS, today()).pricing, PricingModel::Cpm);
}

#[test]
fn usd_account_and_total_budget_get_no_cap() {
    let mut s = src();
    s.currency = "USD".into();
    assert_eq!(plan_campaign(&s, 20_000 * MICROS, today()).daily_cap_micros, None);
    let mut t = src();
    t.budget_is_total = true;
    assert_eq!(plan_campaign(&t, 20_000 * MICROS, today()).daily_cap_micros, None);
}

fn ad(kind: &str) -> SourceAd {
    SourceAd {
        meta_id: "42".into(),
        name: "Sale ad".into(),
        kind: kind.into(),
        headlines: vec!["Big Diwali sale".into()],
        bodies: vec!["Up to 50% off everything this week only.".into()],
        descriptions: vec![],
        link: Some("https://shop.example/".into()),
        cta: Some("SHOP_NOW".into()),
        image_url: Some("https://x.fbcdn.net/a.jpg".into()),
        page_name: Some("Acme Store".into()),
        logo_url: Some("https://x.fbcdn.net/logo.jpg".into()),
        cards: vec![],
        video: None,
    }
}

const D: fn(i32, i32) -> Dims = |width, height| Dims { width, height };

#[test]
fn image_ad_becomes_native_with_page_logo_and_cta() {
    let c = candidates(&ad("IMAGE"), "Acct").pop().unwrap().unwrap();
    assert_eq!((c.native.headline.as_str(), c.native.cta.as_str(), c.native.brand.as_str()), ("Big Diwali sale", "Shop now", "Acme Store"));
    let p = finish(c, D(1200, 628)).unwrap();
    assert_eq!((p.format, p.slot), (CreativeFormat::Native, D(1200, 628)));
}

#[test]
fn sizes_decide_native_banner_or_a_note() {
    let c = || candidates(&ad("IMAGE"), "Acct").pop().unwrap().unwrap();
    assert_eq!(finish(c(), D(2400, 2400)).unwrap().slot, D(1200, 1200));
    assert_eq!(finish(c(), D(728, 90)).unwrap().format, CreativeFormat::Banner);
    assert!(finish(c(), D(1080, 1080)).unwrap_err().contains("1080×1080"));
}

#[test]
fn carousel_cards_each_become_an_ad() {
    let mut a = ad("CAROUSEL");
    a.cards = vec![
        json!({ "headline": "Shoes", "link": "https://shop.example/shoes", "imageUrl": "https://x.fbcdn.net/s.jpg" }),
        json!({ "headline": "Bags", "link": "http://shop.example/bags", "imageUrl": "https://x.fbcdn.net/b.jpg" }),
    ];
    let out = candidates(&a, "Acct");
    let first = out[0].as_ref().unwrap();
    assert_eq!((first.name.as_str(), first.native.headline.as_str(), first.click_url.as_str()), ("Sale ad · card 1", "Shoes", "https://shop.example/shoes"));
    assert!(out[1].as_ref().unwrap_err().contains("card 2: its website link isn't an https://"));
}

#[test]
fn long_text_is_shortened_and_missing_parts_are_explained() {
    let mut a = ad("IMAGE");
    a.bodies = vec!["x".repeat(400)];
    let c = candidates(&a, "Acct").pop().unwrap().unwrap();
    assert_eq!(c.native.description.chars().count(), 150);
    let mut no_logo = ad("IMAGE");
    no_logo.logo_url = None;
    assert!(candidates(&no_logo, "Acct")[0].as_ref().unwrap_err().contains("logo"));
    assert!(candidates(&ad("VIDEO"), "A")[0].as_ref().unwrap_err().contains("video"));
    let mut v = ad("VIDEO");
    v.video = Some(serde_json::json!({ "title": "Moon Tee reel", "seconds": 75.4 }));
    let why = candidates(&v, "A")[0].as_ref().unwrap_err().clone();
    assert!(why.contains("\"Moon Tee reel (1:15)\"") && why.contains("stays on Meta"), "{why}");
    assert!(candidates(&ad("CATALOG"), "A")[0].as_ref().unwrap_err().contains("catalogue"));
    assert!(candidates(&ad("POST"), "A")[0].as_ref().unwrap_err().contains("no image with a website link"));
}
