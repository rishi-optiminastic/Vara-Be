use super::*;
use crate::{ads_import::plan::MICROS, enums::DeviceType};
use serde_json::json;

fn src() -> SourceCampaign {
    SourceCampaign {
        name: "Diwali".into(),
        channel: "DISPLAY".into(),
        bidding: "MANUAL_CPC".into(),
        budget_micros: Some(500 * MICROS),
        budget_period: Some("DAILY".into()),
        start: Some("2026-10-01".into()),
        end: None,
        currency: "INR".into(),
        locations: vec![],
        excluded_devices: vec![],
        cpc_bid_micros: Some(12 * MICROS),
        cpm_bid_micros: None,
    }
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 15).unwrap()
}

#[test]
fn manual_cpc_inr_campaign_keeps_bid_cap_and_starts_today() {
    let p = plan_campaign(&src(), 20_000 * MICROS, today());
    assert_eq!((p.objective, p.pricing, p.strategy), (Objective::Traffic, PricingModel::Cpc, BidStrategy::Manual));
    assert_eq!((p.bid_micros, p.daily_cap_micros), (12 * MICROS, Some(500 * MICROS)));
    assert_eq!(p.start.date(), today());
    assert!(p.notes.is_empty(), "{:?}", p.notes);
}

#[test]
fn conversion_bidding_becomes_auto_cpc_with_a_note() {
    let s = SourceCampaign { bidding: "TARGET_CPA".into(), ..src() };
    let p = plan_campaign(&s, 20_000 * MICROS, today());
    assert_eq!((p.objective, p.pricing, p.strategy), (Objective::Conversions, PricingModel::Cpc, BidStrategy::Auto));
    assert!(p.notes[0].contains("Conversion bidding"));
}

#[test]
fn usd_account_gets_default_bid_and_no_cap() {
    let s = SourceCampaign { currency: "USD".into(), bidding: "TARGET_CPM".into(), ..src() };
    let p = plan_campaign(&s, 20_000 * MICROS, today());
    assert_eq!((p.pricing, p.bid_micros, p.daily_cap_micros), (PricingModel::Cpm, 100 * MICROS, None));
    assert_eq!(p.notes.len(), 2);
}

#[test]
fn cap_above_total_and_custom_period_are_dropped() {
    assert_eq!(plan_campaign(&src(), 400 * MICROS, today()).daily_cap_micros, None);
    let s = SourceCampaign { budget_period: Some("CUSTOM_PERIOD".into()), ..src() };
    assert_eq!(plan_campaign(&s, 20_000 * MICROS, today()).daily_cap_micros, None);
}

#[test]
fn future_start_kept_past_end_dropped() {
    let s = SourceCampaign { start: Some("2027-01-10".into()), end: Some("2027-02-01".into()), ..src() };
    let p = plan_campaign(&s, 20_000 * MICROS, today());
    assert_eq!(p.start.date().to_string(), "2027-01-10");
    assert_eq!(p.end.unwrap().date().to_string(), "2027-02-01");
    let s = SourceCampaign { end: Some("2026-11-30".into()), ..src() };
    let p = plan_campaign(&s, 20_000 * MICROS, today());
    assert!(p.end.is_none() && p.notes.iter().any(|n| n.contains("end date has passed")));
}

#[test]
fn locations_become_countries_with_notes() {
    let s = SourceCampaign {
        locations: vec![
            json!({"name": "Pune,Maharashtra,India", "countryCode": "IN", "negative": false}),
            json!({"name": "India", "countryCode": "IN", "negative": false}),
            json!({"name": "United States", "countryCode": "US", "negative": false}),
            json!({"name": "Mumbai,Maharashtra,India", "countryCode": "IN", "negative": true}),
            json!({"name": "Location 99", "countryCode": "", "negative": false}),
        ],
        ..src()
    };
    let p = plan_campaign(&s, 20_000 * MICROS, today());
    assert_eq!(p.geos, vec!["IN", "US"]);
    assert_eq!(p.notes.len(), 3, "{:?}", p.notes);
    assert!(p.notes[0].contains("Pune, Maharashtra, India"));
}

#[test]
fn devices_follow_switched_off_types() {
    let with = |d: &[&str]| plan_campaign(&SourceCampaign { excluded_devices: d.iter().map(|s| s.to_string()).collect(), ..src() }, 20_000 * MICROS, today()).devices;
    assert_eq!(with(&["DESKTOP"]), vec![DeviceType::Mobile]);
    assert_eq!(with(&["MOBILE", "TABLET"]), vec![DeviceType::Desktop]);
    assert!(with(&["TABLET"]).is_empty());
}

fn ad(kind: &str) -> SourceAd {
    SourceAd {
        name: None,
        google_id: "701".into(),
        kind: kind.into(),
        headlines: vec!["A headline that is definitely far too long for a native ad slot".into(), "Diwali lamps".into()],
        descriptions: vec!["Order by Friday".into()],
        final_urls: vec!["https://acme.example/diwali".into()],
        image_url: Some("https://tpc.googlesyndication.com/simgad/1".into()),
        width: Some(600),
        height: Some(500),
        business_name: None,
        cta_text: Some("Shop now".into()),
        image_asset_ids: vec!["801".into()],
        square_image_asset_ids: vec!["803".into()],
        logo_asset_ids: vec!["804".into()],
    }
}

fn images(id: &str) -> Option<SourceImage> {
    let (w, h) = match id { "801" => (600, 314), "803" => (1200, 1200), "804" => (128, 128), _ => return None };
    Some(SourceImage { url: format!("https://x/{id}"), size: Some(Dims { width: w, height: h }) })
}

#[test]
fn retina_image_ad_becomes_a_banner() {
    let p = plan_ad(&ad("IMAGE_AD"), "Acme", &images).unwrap();
    assert_eq!((p.format, p.slot), (CreativeFormat::Banner, Dims { width: 300, height: 250 }));
    let odd = SourceAd { width: Some(468), height: Some(60), ..ad("IMAGE_AD") };
    assert!(plan_ad(&odd, "Acme", &images).unwrap_err().contains("468×60"));
}

#[test]
fn responsive_display_becomes_native_using_a_fitting_image() {
    let p = plan_ad(&ad("RESPONSIVE_DISPLAY_AD"), "Acme India", &images).unwrap();
    assert_eq!(p.format, CreativeFormat::Native);
    // 600×314 is too small for 1200×628, so the square image is used.
    assert_eq!((p.slot, p.image_url.as_str()), (Dims { width: 1200, height: 1200 }, "https://x/803"));
    let n = p.native.unwrap();
    assert_eq!((n.headline.as_str(), n.cta.as_str(), n.brand.as_str()), ("Diwali lamps", "Shop now", "Acme India"));
    let no_logo = SourceAd { logo_asset_ids: vec![], ..ad("RESPONSIVE_DISPLAY_AD") };
    assert!(plan_ad(&no_logo, "Acme", &images).unwrap_err().contains("logo"));
}

#[test]
fn search_video_and_http_ads_are_skipped_with_reasons() {
    assert!(plan_ad(&ad("RESPONSIVE_SEARCH_AD"), "A", &images).unwrap_err().contains("search text ads"));
    assert!(plan_ad(&ad("VIDEO_RESPONSIVE_AD"), "A", &images).unwrap_err().contains("video"));
    let http = SourceAd { final_urls: vec!["http://acme.example".into()], ..ad("IMAGE_AD") };
    assert!(plan_ad(&http, "A", &images).unwrap_err().contains("https://"));
}
