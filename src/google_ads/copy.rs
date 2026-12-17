//! "Copy to Varaads": turns one imported Google Ads campaign into a draft
//! Varaads campaign with its ad groups and the ads that can run here. Images are
//! downloaded into the advertiser's Asset library first (outside the database
//! transaction); everything else is written in one transaction. One-time copy:
//! later changes in Google Ads don't touch the draft.

use std::collections::HashMap;

use chrono::Utc;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::Row;

use super::{
    copy_map::{self, AdPlan, SourceAd, SourceCampaign, SourceImage},
    images::{Downloaded, ImageFetcher},
};
use crate::{
    dto::{campaign::WizardAdGroup, creative_content::{CreativeContent, NativeFields}},
    entities::Campaign,
    enums::{CampaignStatus, Pacing, Vertical},
    error::{AppError, AppResult},
    helpers::{self, creative_insert, creatives::Dims, wizard_ad_group},
    ledger::Tx,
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

/// Each planned ad with its group index, after downloading its images.
struct Ready {
    group: usize,
    plan: AdPlan,
}

async fn prepare_ads(src: &Source, fetcher: &ImageFetcher, notes: &mut Vec<String>) -> (Vec<Ready>, HashMap<String, Downloaded>) {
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
            None => ready.push(Ready { group, plan }),
        }
    }
    (ready, files)
}

async fn folder(tx: &mut Tx<'_>, advertiser: &str) -> AppResult<String> {
    let id: String = sqlx::query_scalar(
        r#"INSERT INTO asset_folder (id, "advertiserId", name, "createdAt", "updatedAt") VALUES ($1, $2, $3, NOW(), NOW())
           ON CONFLICT ("advertiserId", name) DO UPDATE SET "updatedAt" = NOW() RETURNING id"#,
    )
    .bind(helpers::cuid())
    .bind(advertiser)
    .bind(FOLDER)
    .fetch_one(&mut **tx)
    .await?;
    Ok(id)
}

/// Saves the downloaded images in the Asset library; returns url -> asset id.
async fn save_images(tx: &mut Tx<'_>, advertiser: &str, (files, campaign): (&HashMap<String, Downloaded>, &str)) -> AppResult<HashMap<String, String>> {
    let folder = folder(tx, advertiser).await?;
    let mut ids = HashMap::new();
    for (n, (url, d)) in files.iter().enumerate() {
        let id = helpers::cuid();
        let name: String = format!("{campaign} · image {}", n + 1).chars().take(120).collect();
        sqlx::query(
            r#"INSERT INTO asset (id, "advertiserId", "type", status, name, "folderId", "fileUrl", "fileMimeType",
                                  "fileBytes", width, height, "createdAt", "updatedAt")
               VALUES ($1, $2, 'IMAGE', 'PENDING_REVIEW', $3, $4, $5, $6, $7, $8, $9, NOW(), NOW())"#,
        )
        .bind(&id).bind(advertiser).bind(&name).bind(&folder).bind(format!("/api/assets/{id}/content"))
        .bind(d.mime).bind(d.bytes.len() as i32).bind(d.size.0).bind(d.size.1)
        .execute(&mut **tx)
        .await?;
        let digest: String = Sha256::digest(&d.bytes).iter().map(|b| format!("{b:02x}")).collect();
        sqlx::query(r#"INSERT INTO asset_blob ("assetId", data, sha256) VALUES ($1, $2, $3)"#)
            .bind(&id).bind(&d.bytes).bind(digest)
            .execute(&mut **tx)
            .await?;
        ids.insert(url.clone(), id);
    }
    Ok(ids)
}

pub struct CopyRequest {
    pub vertical: Vertical,
    pub budget_micros: i64,
}

async fn insert_campaign(tx: &mut Tx<'_>, advertiser: &str, (src, plan, req): (&Source, &copy_map::CampaignPlan, &CopyRequest)) -> AppResult<Campaign> {
    let name: String = src.campaign.name.trim().chars().take(120).collect();
    let name = if name.chars().count() < 2 { format!("Google campaign {}", src.google_id) } else { name };
    let campaign = sqlx::query_as::<_, Campaign>(
        r#"INSERT INTO campaign (id, "advertiserId", name, description, vertical, objective, status, "pricingModel",
             "bidStrategy", pacing, "budgetMicros", "dailyCapMicros", "bidMicros", "startDate", "endDate",
             "brandSafetyKeywords", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, '{}', NOW(), NOW()) RETURNING *"#,
    )
    .bind(helpers::cuid()).bind(advertiser).bind(&name)
    .bind(format!("Copied from Google Ads ({}, campaign {}).", src.account, src.google_id))
    .bind(req.vertical).bind(plan.objective).bind(CampaignStatus::Draft).bind(plan.pricing).bind(plan.strategy)
    .bind(Pacing::Standard).bind(req.budget_micros).bind(plan.daily_cap_micros).bind(plan.bid_micros)
    .bind(plan.start).bind(plan.end)
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query(r#"INSERT INTO targeting (id, "campaignId", geos, "deviceTypes") VALUES ($1, $2, $3, $4)"#)
        .bind(helpers::cuid()).bind(&campaign.id).bind(&plan.geos).bind(&plan.devices)
        .execute(&mut **tx)
        .await?;
    Ok(campaign)
}

fn content(plan: &AdPlan, assets: &HashMap<String, String>) -> CreativeContent {
    CreativeContent {
        size: Some(format!("{}x{}", plan.slot.width, plan.slot.height)),
        asset_url: String::new(),
        asset_id: assets.get(&plan.image_url).cloned(),
        native: plan.native.as_ref().map(|n| NativeFields {
            headline: n.headline.clone(),
            description: n.description.clone(),
            cta_text: n.cta.clone(),
            brand_name: n.brand.clone(),
            logo_url: String::new(),
            logo_asset_id: assets.get(&n.logo_url).cloned(),
        }),
    }
}

/// Creates the draft. Returns the new campaign id, counts and notes.
pub async fn copy(state: &AppState, advertiser: &str, (id, req): (&str, CopyRequest)) -> AppResult<Value> {
    let src = load(state, advertiser, id).await?;
    if copy_map::is_search(&src.campaign.channel) {
        return Err(AppError::Validation("Search campaigns can't run on Varaads, so they can't be copied.".into()));
    }
    let plan = copy_map::plan_campaign(&src.campaign, req.budget_micros, Utc::now().date_naive());
    let mut notes = plan.notes.clone();
    let (ready, files) = prepare_ads(&src, &ImageFetcher::from_env(), &mut notes).await;
    let mut tx = state.db.begin().await?;
    let campaign = insert_campaign(&mut tx, advertiser, (&src, &plan, &req)).await?;
    let assets = save_images(&mut tx, advertiser, (&files, &campaign.name)).await?;
    let mut group_ids = Vec::new();
    for g in &src.groups {
        let name: String = g.name.trim().chars().take(120).collect();
        let name = if name.chars().count() < 2 { "Ad group".to_string() } else { name };
        let targeting = wizard_ad_group::WizardTargeting { geos: &plan.geos, device_types: &plan.devices };
        let group = WizardAdGroup { name, audience_id: None };
        group_ids.push(wizard_ad_group::create(&mut tx, &campaign, &group, targeting).await?);
    }
    let mut ads = 0;
    for r in &ready {
        let new = creative_insert::NewCreative {
            campaign_id: &campaign.id,
            ad_group_id: group_ids.get(r.group).map(String::as_str),
            name: &r.plan.name,
            format: r.plan.format,
            click_url: &r.plan.click_url,
        };
        match creative_insert::insert(&mut tx, advertiser, (new, &content(&r.plan, &assets))).await {
            Ok(_) => ads += 1,
            Err(AppError::Validation(why)) => notes.push(format!("{}: {why}", r.plan.name)),
            Err(e) => return Err(e),
        }
    }
    sqlx::query(r#"UPDATE google_ads_campaign SET "copiedCampaignId" = $2, "copiedAt" = NOW() WHERE id = $1"#)
        .bind(id).bind(&campaign.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(json!({ "campaignId": campaign.id, "adGroups": group_ids.len(), "ads": ads, "notes": notes }))
}
