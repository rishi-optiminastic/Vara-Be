//! "Copy to Varaads": turns one imported Google Ads campaign into a draft
//! Varaads campaign with its ad groups and the ads that can run here. Images are
//! downloaded into the advertiser's Asset library first (outside the database
//! transaction); everything else is written in one transaction. One-time copy:
//! later changes in Google Ads don't touch the draft.

use std::collections::HashMap;

use chrono::Utc;
use serde_json::{json, Value};
use sqlx::Row;

use super::copy_map::{self, SourceAd, SourceCampaign, SourceImage};
pub use crate::ads_import::draft::CopyRequest;
use crate::{
    ads_import::{
        draft::{self, Draft, ReadyAd},
        images::{self, Downloaded, ImageFetcher},
    },
    error::{AppError, AppResult},
    helpers::creatives::Dims,
    state::AppState,
};

const MAX_AD_GROUPS: i64 = 20;
const MAX_ADS: usize = 50;
const FOLDER: &str = "Google Ads import";

struct Group {
    name: String,
    ads: Vec<SourceAd>,
}

struct Source {
    campaign: SourceCampaign,
    google_id: String,
    account: String,
    groups: Vec<Group>,
    images: HashMap<String, SourceImage>,
}

async fn load(state: &AppState, advertiser: &str, id: &str) -> AppResult<Source> {
    let r = sqlx::query(
        r#"SELECT gc.name, gc."channelType", gc."biddingStrategyType", gc."budgetMicros", gc."budgetPeriod",
                  gc."startDate", gc."endDate", a."currencyCode", gc.locations, gc."excludedDevices", gc."googleId",
                  a.name, a.id,
                  (SELECT g."cpcBidMicros" FROM google_ads_ad_group g WHERE g."campaignId" = gc.id ORDER BY g.name LIMIT 1),
                  (SELECT g."cpmBidMicros" FROM google_ads_ad_group g WHERE g."campaignId" = gc.id ORDER BY g.name LIMIT 1)
           FROM google_ads_campaign gc JOIN google_ads_account a ON a.id = gc."accountId"
           JOIN google_ads_connection c ON c.id = a."connectionId"
           WHERE gc.id = $1 AND c."advertiserId" = $2"#,
    )
    .bind(id)
    .bind(advertiser)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    let locations: Value = r.get(8);
    let campaign = SourceCampaign {
        name: r.get(0),
        channel: r.get(1),
        bidding: r.get(2),
        budget_micros: r.get(3),
        budget_period: r.get(4),
        start: r.get(5),
        end: r.get(6),
        currency: r.get(7),
        locations: locations.as_array().cloned().unwrap_or_default(),
        excluded_devices: r.get(9),
        cpc_bid_micros: r.get(13),
        cpm_bid_micros: r.get(14),
    };
    let account_id: String = r.get(12);
    Ok(Source {
        campaign,
        google_id: r.get(10),
        account: r.get(11),
        groups: load_groups(state, id).await?,
        images: load_images(state, &account_id).await?,
    })
}

async fn load_groups(state: &AppState, campaign: &str) -> AppResult<Vec<Group>> {
    let groups = sqlx::query(r#"SELECT id, name FROM google_ads_ad_group WHERE "campaignId" = $1 ORDER BY name LIMIT $2"#)
        .bind(campaign)
        .bind(MAX_AD_GROUPS)
        .fetch_all(&state.db)
        .await?;
    let mut out = Vec::new();
    for g in groups {
        let gid: String = g.get(0);
        let ads = sqlx::query(
            r#"SELECT name, "googleId", type, headlines, descriptions, "finalUrls", "imageUrl", width, height,
                      "businessName", "ctaText", "imageAssetIds", "squareImageAssetIds", "logoAssetIds"
               FROM google_ads_ad WHERE "adGroupId" = $1 ORDER BY "googleId""#,
        )
        .bind(&gid)
        .fetch_all(&state.db)
        .await?
        .iter()
        .map(|a| SourceAd {
            name: a.get(0), google_id: a.get(1), kind: a.get(2), headlines: a.get(3), descriptions: a.get(4),
            final_urls: a.get(5), image_url: a.get(6), width: a.get(7), height: a.get(8), business_name: a.get(9),
            cta_text: a.get(10), image_asset_ids: a.get(11), square_image_asset_ids: a.get(12), logo_asset_ids: a.get(13),
        })
        .collect();
        out.push(Group { name: g.get(1), ads });
    }
    Ok(out)
}

async fn load_images(state: &AppState, account: &str) -> AppResult<HashMap<String, SourceImage>> {
    let rows = sqlx::query(r#"SELECT "googleId", "imageUrl", width, height FROM google_ads_asset WHERE "accountId" = $1"#)
        .bind(account)
        .fetch_all(&state.db)
        .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let (w, h): (Option<i32>, Option<i32>) = (r.get(2), r.get(3));
            let size = w.zip(h).map(|(width, height)| Dims { width, height });
            (r.get::<String, _>(0), SourceImage { url: r.get(1), size })
        })
        .collect())
}

async fn prepare_ads(src: &Source, fetcher: &ImageFetcher, notes: &mut Vec<String>) -> (Vec<ReadyAd>, HashMap<String, Downloaded>) {
    let mut ready = Vec::new();
    let mut files: HashMap<String, Downloaded> = HashMap::new();
    let lookup = |id: &str| src.images.get(id).cloned();
    let mut all: Vec<(usize, &SourceAd)> = Vec::new();
    for (i, g) in src.groups.iter().enumerate() {
        all.extend(g.ads.iter().map(|a| (i, a)));
    }
    for (group, ad) in all {
        if ready.len() >= MAX_ADS {
            notes.push(format!("Only the first {MAX_ADS} ads were copied."));
            break;
        }
        let plan = match copy_map::plan_ad(ad, &src.account, &lookup) {
            Ok(p) => p,
            Err(why) => {
                notes.push(why);
                continue;
            }
        };
        let urls = [Some(plan.image_url.clone()), plan.native.as_ref().map(|n| n.logo_url.clone())];
        let mut failed = None;
        for url in urls.into_iter().flatten() {
            if files.contains_key(&url) {
                continue;
            }
            match fetcher.fetch(&url).await {
                Ok(d) => {
                    files.insert(url, d);
                }
                Err(why) => failed = Some(why),
            }
        }
        match failed {
            Some(why) => notes.push(format!("{}: {why}.", plan.name)),
            None => ready.push(ReadyAd { group, plan }),
        }
    }
    (ready, files)
}

/// Creates the draft. Returns the new campaign id, counts and notes.
pub async fn copy(state: &AppState, advertiser: &str, (id, req): (&str, CopyRequest)) -> AppResult<Value> {
    let src = load(state, advertiser, id).await?;
    if copy_map::is_search(&src.campaign.channel) {
        return Err(AppError::Validation("Search campaigns can't run on Varaads, so they can't be copied.".into()));
    }
    let plan = copy_map::plan_campaign(&src.campaign, req.budget_micros, Utc::now().date_naive());
    let mut notes = plan.notes.clone();
    let (ads, files) = prepare_ads(&src, &ImageFetcher::from_env(&images::GOOGLE), &mut notes).await;
    let d = Draft {
        advertiser,
        name: &src.campaign.name,
        fallback_name: format!("Google campaign {}", src.google_id),
        description: format!("Copied from Google Ads ({}, campaign {}).", src.account, src.google_id),
        folder: FOLDER,
        plan: &plan,
        groups: src.groups.iter().map(|g| draft::DraftGroup::named(g.name.clone())).collect(),
        ads,
        files,
    };
    let mut w = draft::write(state, d, &req).await?;
    notes.append(&mut w.notes);
    sqlx::query(r#"UPDATE google_ads_campaign SET "copiedCampaignId" = $2, "copiedAt" = NOW() WHERE id = $1"#)
        .bind(id).bind(&w.campaign_id)
        .execute(&mut *w.tx)
        .await?;
    w.tx.commit().await?;
    Ok(json!({ "campaignId": w.campaign_id, "adGroups": w.ad_groups, "ads": w.ads, "notes": notes }))
}
