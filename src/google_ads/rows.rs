//! GAQL queries and parsing of the rows Google returns (JSON, camelCase keys,
//! 64-bit numbers usually as strings). Parsing is lenient: a missing field
//! becomes a default instead of failing the whole import.

use serde_json::Value;

pub const Q_CAMPAIGNS: &str = "SELECT campaign.id, campaign.name, campaign.status, campaign.advertising_channel_type, \
campaign.bidding_strategy_type, campaign.start_date_time, campaign.end_date_time, campaign_budget.amount_micros, \
campaign_budget.total_amount_micros, campaign_budget.period FROM campaign WHERE campaign.status != 'REMOVED' LIMIT 2000";

pub const Q_METRICS: &str = "SELECT campaign.id, metrics.impressions, metrics.clicks, metrics.cost_micros, \
metrics.conversions FROM campaign WHERE segments.date DURING LAST_30_DAYS AND campaign.status != 'REMOVED'";

pub const Q_AD_GROUPS: &str = "SELECT ad_group.id, ad_group.name, ad_group.status, ad_group.type, \
ad_group.cpc_bid_micros, ad_group.cpm_bid_micros, campaign.id \
FROM ad_group WHERE ad_group.status != 'REMOVED' AND campaign.status != 'REMOVED' LIMIT 10000";

pub const Q_ADS: &str = "SELECT ad_group_ad.ad.id, ad_group_ad.ad.name, ad_group_ad.ad.type, ad_group_ad.status, \
ad_group_ad.ad.final_urls, ad_group_ad.ad.responsive_search_ad.headlines, \
ad_group_ad.ad.responsive_search_ad.descriptions, ad_group_ad.ad.responsive_display_ad.headlines, \
ad_group_ad.ad.responsive_display_ad.descriptions, ad_group_ad.ad.responsive_display_ad.long_headline, \
ad_group_ad.ad.responsive_display_ad.business_name, ad_group_ad.ad.responsive_display_ad.call_to_action_text, \
ad_group_ad.ad.responsive_display_ad.marketing_images, ad_group_ad.ad.responsive_display_ad.square_marketing_images, \
ad_group_ad.ad.responsive_display_ad.logo_images, ad_group_ad.ad.responsive_display_ad.square_logo_images, \
ad_group_ad.ad.image_ad.image_url, ad_group_ad.ad.image_ad.pixel_width, ad_group_ad.ad.image_ad.pixel_height, ad_group.id \
FROM ad_group_ad WHERE ad_group_ad.status != 'REMOVED' AND ad_group.status != 'REMOVED' LIMIT 10000";

pub const Q_ASSETS: &str = "SELECT asset.id, asset.name, asset.image_asset.full_size.url, \
asset.image_asset.full_size.width_pixels, asset.image_asset.full_size.height_pixels \
FROM asset WHERE asset.type = 'IMAGE' LIMIT 1000";

pub const Q_CRITERIA: &str = "SELECT campaign.id, campaign_criterion.type, campaign_criterion.negative, \
campaign_criterion.location.geo_target_constant, campaign_criterion.device.type, campaign_criterion.bid_modifier \
FROM campaign_criterion WHERE campaign_criterion.type IN ('LOCATION', 'DEVICE') AND campaign.status != 'REMOVED'";

/// Names and countries of the given location ids (digits only, at most 500).
pub fn q_geo(ids: &[String]) -> Option<String> {
    let list: Vec<String> = ids
        .iter()
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .take(500)
        .map(|id| format!("'geoTargetConstants/{id}'"))
        .collect();
    (!list.is_empty()).then(|| {
        format!(
            "SELECT geo_target_constant.id, geo_target_constant.canonical_name, geo_target_constant.country_code \
FROM geo_target_constant WHERE geo_target_constant.resource_name IN ({})",
            list.join(", ")
        )
    })
}

pub const Q_CUSTOMER: &str = "SELECT customer.id, customer.descriptive_name, customer.currency_code, \
customer.time_zone, customer.manager, customer.test_account FROM customer LIMIT 1";

pub const Q_CLIENTS: &str = "SELECT customer_client.id, customer_client.descriptive_name, \
customer_client.currency_code, customer_client.time_zone, customer_client.manager, customer_client.test_account, \
customer_client.status FROM customer_client WHERE customer_client.manager = FALSE \
AND customer_client.status = 'ENABLED' LIMIT 200";

fn at<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(v, |cur, key| cur.get(key))
}

pub(super) fn text(v: &Value, path: &str) -> Option<String> {
    at(v, path).and_then(Value::as_str).map(|s| s.chars().take(500).collect())
}

pub(super) fn int(v: &Value, path: &str) -> Option<i64> {
    match at(v, path)? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

pub(super) fn float(v: &Value, path: &str) -> f64 {
    match at(v, path) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn boolean(v: &Value, path: &str) -> bool {
    at(v, path).and_then(Value::as_bool).unwrap_or(false)
}

pub(super) fn id(v: &Value, path: &str) -> Option<String> {
    int(v, path).map(|n| n.to_string())
}

fn ad_texts(v: &Value, path: &str) -> Vec<String> {
    at(v, path)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|t| text(t, "text")).take(20).collect())
        .unwrap_or_default()
}

/// "2026-01-31 00:00:00" or "2026-01-31" -> "2026-01-31".
pub(super) fn date(v: &Value, path: &str) -> Option<String> {
    text(v, path).map(|s| s.chars().take(10).collect())
}

#[derive(Debug, Clone)]
pub struct Customer {
    pub id: String,
    pub name: String,
    pub currency: String,
    pub time_zone: Option<String>,
    pub manager: bool,
    pub test: bool,
}

pub fn customer(row: &Value, prefix: &str) -> Option<Customer> {
    let p = |f: &str| format!("{prefix}.{f}");
    Some(Customer {
        id: id(row, &p("id"))?,
        name: text(row, &p("descriptiveName")).filter(|n| !n.is_empty()).unwrap_or_else(|| "Unnamed account".into()),
        currency: text(row, &p("currencyCode")).unwrap_or_else(|| "INR".into()),
        time_zone: text(row, &p("timeZone")),
        manager: boolean(row, &p("manager")),
        test: boolean(row, &p("testAccount")),
    })
}

#[derive(Debug, Default)]
pub struct Campaign {
    pub google_id: String,
    pub name: String,
    pub status: String,
    pub channel: String,
    pub bidding: String,
    pub budget_micros: Option<i64>,
    pub budget_period: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
}

pub fn campaign(row: &Value) -> Option<Campaign> {
    Some(Campaign {
        google_id: id(row, "campaign.id")?,
        name: text(row, "campaign.name").unwrap_or_default(),
        status: text(row, "campaign.status").unwrap_or_else(|| "UNKNOWN".into()),
        channel: text(row, "campaign.advertisingChannelType").unwrap_or_else(|| "UNKNOWN".into()),
        bidding: text(row, "campaign.biddingStrategyType").unwrap_or_else(|| "UNKNOWN".into()),
        budget_micros: int(row, "campaignBudget.amountMicros").or_else(|| int(row, "campaignBudget.totalAmountMicros")),
        budget_period: text(row, "campaignBudget.period"),
        start: date(row, "campaign.startDateTime"),
        end: date(row, "campaign.endDateTime"),
    })
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub impressions: i64,
    pub clicks: i64,
    pub cost_micros: i64,
    pub conversions: f64,
}

pub fn metrics(row: &Value) -> Option<(String, Metrics)> {
    Some((
        id(row, "campaign.id")?,
        Metrics {
            impressions: int(row, "metrics.impressions").unwrap_or(0),
            clicks: int(row, "metrics.clicks").unwrap_or(0),
            cost_micros: int(row, "metrics.costMicros").unwrap_or(0),
            conversions: float(row, "metrics.conversions"),
        },
    ))
}

#[derive(Debug)]
pub struct AdGroup {
    pub google_id: String,
    pub campaign_google_id: String,
    pub name: String,
    pub status: String,
    pub kind: String,
    pub cpc_bid_micros: Option<i64>,
    pub cpm_bid_micros: Option<i64>,
}

pub fn ad_group(row: &Value) -> Option<AdGroup> {
    Some(AdGroup {
        google_id: id(row, "adGroup.id")?,
        campaign_google_id: id(row, "campaign.id")?,
        name: text(row, "adGroup.name").unwrap_or_default(),
        status: text(row, "adGroup.status").unwrap_or_else(|| "UNKNOWN".into()),
        kind: text(row, "adGroup.type").unwrap_or_else(|| "UNKNOWN".into()),
        cpc_bid_micros: int(row, "adGroup.cpcBidMicros").filter(|n| *n > 0),
        cpm_bid_micros: int(row, "adGroup.cpmBidMicros").filter(|n| *n > 0),
    })
}

#[derive(Debug)]
pub struct Ad {
    pub google_id: String,
    pub ad_group_google_id: String,
    pub name: Option<String>,
    pub kind: String,
    pub status: String,
    pub headlines: Vec<String>,
    pub descriptions: Vec<String>,
    pub final_urls: Vec<String>,
    pub image_url: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub business_name: Option<String>,
    pub cta_text: Option<String>,
    pub long_headline: Option<String>,
    pub image_asset_ids: Vec<String>,
    pub square_image_asset_ids: Vec<String>,
    pub logo_asset_ids: Vec<String>,
}

/// Google asset ids from AdImageAsset items: [{"asset": "customers/1/assets/801"}] -> ["801"].
fn asset_ids(v: &Value, path: &str) -> Vec<String> {
    at(v, path)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|i| i.get("asset").and_then(Value::as_str))
                .filter_map(|r| r.rsplit('/').next())
                .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
                .take(15)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn small_int(v: &Value, path: &str) -> Option<i32> {
    int(v, path).and_then(|n| i32::try_from(n).ok())
}

pub fn ad(row: &Value) -> Option<Ad> {
    let a = "adGroupAd.ad";
    let mut headlines = ad_texts(row, &format!("{a}.responsiveSearchAd.headlines"));
    headlines.extend(ad_texts(row, &format!("{a}.responsiveDisplayAd.headlines")));
    let mut descriptions = ad_texts(row, &format!("{a}.responsiveSearchAd.descriptions"));
    descriptions.extend(ad_texts(row, &format!("{a}.responsiveDisplayAd.descriptions")));
    let final_urls = at(row, &format!("{a}.finalUrls"))
        .and_then(Value::as_array)
        .map(|u| u.iter().filter_map(Value::as_str).take(10).map(str::to_string).collect())
        .unwrap_or_default();
    Some(Ad {
        google_id: id(row, &format!("{a}.id"))?,
        ad_group_google_id: id(row, "adGroup.id")?,
        name: text(row, &format!("{a}.name")).filter(|n| !n.is_empty()),
        kind: text(row, &format!("{a}.type")).unwrap_or_else(|| "UNKNOWN".into()),
        status: text(row, "adGroupAd.status").unwrap_or_else(|| "UNKNOWN".into()),
        headlines,
        descriptions,
        final_urls,
        image_url: text(row, &format!("{a}.imageAd.imageUrl")),
        width: small_int(row, &format!("{a}.imageAd.pixelWidth")),
        height: small_int(row, &format!("{a}.imageAd.pixelHeight")),
        business_name: text(row, &format!("{a}.responsiveDisplayAd.businessName")).filter(|t| !t.is_empty()),
        cta_text: text(row, &format!("{a}.responsiveDisplayAd.callToActionText")).filter(|t| !t.is_empty()),
        long_headline: text(row, &format!("{a}.responsiveDisplayAd.longHeadline.text")).filter(|t| !t.is_empty()),
        image_asset_ids: asset_ids(row, &format!("{a}.responsiveDisplayAd.marketingImages")),
        square_image_asset_ids: asset_ids(row, &format!("{a}.responsiveDisplayAd.squareMarketingImages")),
        logo_asset_ids: {
            let mut l = asset_ids(row, &format!("{a}.responsiveDisplayAd.logoImages"));
            l.extend(asset_ids(row, &format!("{a}.responsiveDisplayAd.squareLogoImages")));
            l
        },
    })
}

#[derive(Debug)]
pub struct Asset {
    pub google_id: String,
    pub name: Option<String>,
    pub url: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

pub fn asset(row: &Value) -> Option<Asset> {
    let size = |f: &str| int(row, &format!("asset.imageAsset.fullSize.{f}")).and_then(|n| i32::try_from(n).ok());
    Some(Asset {
        google_id: id(row, "asset.id")?,
        name: text(row, "asset.name").filter(|n| !n.is_empty()),
        url: text(row, "asset.imageAsset.fullSize.url").filter(|u| u.starts_with("https://"))?,
        width: size("widthPixels"),
        height: size("heightPixels"),
    })
}

/// One LOCATION or DEVICE setting of a campaign.
#[derive(Debug, PartialEq)]
pub enum Criterion {
    Location { campaign: String, geo_id: String, negative: bool },
    /// A device type switched off (bid modifier 0).
    DeviceOff { campaign: String, device: String },
}

pub fn criterion(row: &Value) -> Option<Criterion> {
    let campaign = id(row, "campaign.id")?;
    match text(row, "campaignCriterion.type")?.as_str() {
        "LOCATION" => {
            let geo = text(row, "campaignCriterion.location.geoTargetConstant")?;
            let geo_id = geo.rsplit('/').next()?.to_string();
            Some(Criterion::Location { campaign, geo_id, negative: boolean(row, "campaignCriterion.negative") })
        }
        "DEVICE" => {
            let off = at(row, "campaignCriterion.bidModifier").and_then(Value::as_f64) == Some(0.0);
            off.then(|| Criterion::DeviceOff { campaign, device: text(row, "campaignCriterion.device.type").unwrap_or_default() })
        }
        _ => None,
    }
}

/// (geo id, "Pune,Maharashtra,India", "IN")
pub fn geo(row: &Value) -> Option<(String, String, String)> {
    Some((
        id(row, "geoTargetConstant.id")?,
        text(row, "geoTargetConstant.canonicalName").unwrap_or_default(),
        text(row, "geoTargetConstant.countryCode")?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_campaign_with_string_numbers() {
        let r = json!({"campaign": {"id": "123", "name": "Diwali", "status": "ENABLED",
            "advertisingChannelType": "SEARCH", "biddingStrategyType": "MAXIMIZE_CONVERSIONS",
            "startDateTime": "2026-10-01 00:00:00"}, "campaignBudget": {"amountMicros": "5000000000"}});
        let c = campaign(&r).unwrap();
        assert_eq!((c.google_id.as_str(), c.channel.as_str()), ("123", "SEARCH"));
        assert_eq!(c.budget_micros, Some(5_000_000_000));
        assert_eq!(c.start.as_deref(), Some("2026-10-01"));
        assert_eq!(c.end, None);
    }

    #[test]
    fn parses_metrics_numbers_or_strings_and_missing() {
        let (cid, m) = metrics(&json!({"campaign": {"id": 9}, "metrics": {"impressions": "1200", "clicks": 30,
            "costMicros": "4500000", "conversions": 2.5}})).unwrap();
        assert_eq!(cid, "9");
        assert_eq!(m, Metrics { impressions: 1200, clicks: 30, cost_micros: 4_500_000, conversions: 2.5 });
        let (_, empty) = metrics(&json!({"campaign": {"id": "9"}})).unwrap();
        assert_eq!(empty, Metrics::default());
    }

    #[test]
    fn parses_responsive_and_image_ads() {
        let r = json!({"adGroup": {"id": "77"}, "adGroupAd": {"status": "PAUSED", "ad": {"id": "5", "type": "RESPONSIVE_SEARCH_AD",
            "finalUrls": ["https://acme.example"], "responsiveSearchAd": {
            "headlines": [{"text": "Buy now", "pinnedField": "HEADLINE_1"}, {"text": "Free delivery"}],
            "descriptions": [{"text": "Fast shipping"}]}}}});
        let a = ad(&r).unwrap();
        assert_eq!(a.headlines, vec!["Buy now", "Free delivery"]);
        assert_eq!(a.descriptions, vec!["Fast shipping"]);
        assert_eq!((a.status.as_str(), a.ad_group_google_id.as_str()), ("PAUSED", "77"));
        let img = ad(&json!({"adGroup": {"id": "1"}, "adGroupAd": {"ad": {"id": "2", "type": "IMAGE_AD",
            "imageAd": {"imageUrl": "https://tpc.googlesyndication.com/x.png"}}}})).unwrap();
        assert!(img.headlines.is_empty() && img.image_url.is_some());
    }

    #[test]
    fn skips_rows_without_ids_and_non_https_images() {
        assert!(campaign(&json!({"campaign": {"name": "x"}})).is_none());
        assert!(asset(&json!({"asset": {"id": "1", "imageAsset": {"fullSize": {"url": "http://x/y.png"}}}})).is_none());
        let a = asset(&json!({"asset": {"id": "1", "imageAsset": {"fullSize": {"url": "https://x/y.png", "widthPixels": "1200", "heightPixels": 628}}}})).unwrap();
        assert_eq!((a.width, a.height), (Some(1200), Some(628)));
    }

    #[test]
    fn parses_display_ad_parts_and_criteria() {
        let r = json!({"adGroup": {"id": "1"}, "adGroupAd": {"ad": {"id": "2", "type": "RESPONSIVE_DISPLAY_AD",
            "responsiveDisplayAd": {"businessName": "Acme", "callToActionText": "Shop now",
            "longHeadline": {"text": "Lamps for every home"},
            "marketingImages": [{"asset": "customers/1111111111/assets/801"}], "squareMarketingImages": [{"asset": "customers/1/assets/803"}],
            "logoImages": [{"asset": "customers/1/assets/x"}], "squareLogoImages": [{"asset": "customers/1/assets/804"}]}}}});
        let a = ad(&r).unwrap();
        assert_eq!((a.image_asset_ids.clone(), a.square_image_asset_ids.clone(), a.logo_asset_ids.clone()),
            (vec!["801".to_string()], vec!["803".to_string()], vec!["804".to_string()]));
        assert_eq!((a.business_name.as_deref(), a.long_headline.as_deref()), (Some("Acme"), Some("Lamps for every home")));
        let loc = criterion(&json!({"campaign": {"id": "5"}, "campaignCriterion": {"type": "LOCATION", "negative": true,
            "location": {"geoTargetConstant": "geoTargetConstants/2356"}}})).unwrap();
        assert_eq!(loc, Criterion::Location { campaign: "5".into(), geo_id: "2356".into(), negative: true });
        let off = criterion(&json!({"campaign": {"id": "5"}, "campaignCriterion": {"type": "DEVICE", "bidModifier": 0.0, "device": {"type": "TABLET"}}}));
        assert_eq!(off, Some(Criterion::DeviceOff { campaign: "5".into(), device: "TABLET".into() }));
        assert_eq!(criterion(&json!({"campaign": {"id": "5"}, "campaignCriterion": {"type": "DEVICE", "bidModifier": 1.2, "device": {"type": "MOBILE"}}})), None);
        assert_eq!(q_geo(&["2356".into(), "x'".into()]).unwrap().matches("geoTargetConstants/").count(), 1);
    }

    #[test]
    fn parses_customer_rows_for_both_prefixes() {
        let c = customer(&json!({"customer": {"id": "1234567890", "descriptiveName": "Acme", "currencyCode": "INR",
            "manager": true, "testAccount": true}}), "customer").unwrap();
        assert!(c.manager && c.test);
        let k = customer(&json!({"customerClient": {"id": "42", "descriptiveName": ""}}), "customerClient").unwrap();
        assert_eq!((k.name.as_str(), k.manager), ("Unnamed account", false));
    }
}
