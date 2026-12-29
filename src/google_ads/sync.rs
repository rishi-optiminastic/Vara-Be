//! Imports one Google Ads account: campaigns with 30-day metrics, ad groups,
//! ads, image assets, locations and devices, plus the results in stats.rs.
//! Ten or eleven read-only searches per import. The stored copy is
//! replaced in one transaction, so a failed import leaves the last good copy.

use std::collections::HashMap;

use serde_json::{json, Value};
use sqlx::{PgPool, Row};

use super::{
    client::{GResult, GoogleError},
    rows, stats_save, store, GoogleAds,
};
use crate::{error::AppResult, helpers::cuid};

/// The import result shown to the advertiser.
pub enum Outcome {
    Imported { campaigns: usize, ad_groups: usize, ads: usize, assets: usize },
    /// Another import of this account started less than 2 minutes ago.
    Busy,
    Reconnect,
    Failed(String),
}

struct Target {
    id: String,
    customer: String,
    login: Option<String>,
    advertiser: String,
    connection: String,
    token_enc: String,
}

/// Claims the account for import (at most one import per 2 minutes) and
/// loads what's needed to call Google. None if busy, missing or disconnected.
async fn claim(db: &PgPool, account: &str, advertiser: &str) -> AppResult<Option<Target>> {
    let row = sqlx::query(
        r#"UPDATE google_ads_account a SET "lastSyncAttemptAt" = NOW()
           FROM google_ads_connection c
           WHERE a.id = $1 AND c.id = a."connectionId" AND c."advertiserId" = $2 AND c.status = 'ACTIVE'
             AND ("lastSyncAttemptAt" IS NULL OR "lastSyncAttemptAt" < NOW() - INTERVAL '2 minutes')
           RETURNING a.id, a."customerId", a."loginCustomerId", c."advertiserId", c.id, c."refreshTokenEnc""#,
    )
    .bind(account)
    .bind(advertiser)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|r| Target {
        id: r.get(0),
        customer: r.get(1),
        login: r.get(2),
        advertiser: r.get(3),
        connection: r.get(4),
        token_enc: r.get(5),
    }))
}

struct Fetched {
    campaigns: Vec<rows::Campaign>,
    metrics: HashMap<String, rows::Metrics>,
    ad_groups: Vec<rows::AdGroup>,
    ads: Vec<rows::Ad>,
    assets: Vec<rows::Asset>,
    /// Per campaign: locations as {name, countryCode, negative}, and devices switched off.
    locations: HashMap<String, Vec<Value>>,
    devices_off: HashMap<String, Vec<String>>,
    stats: stats_save::Stats,
}

type Targeting = (HashMap<String, Vec<Value>>, HashMap<String, Vec<String>>);

/// Locations and switched-off devices per campaign. Location names come from a
/// second lookup; if that fails the ids are still kept (shown as "Location 123").
async fn targeting(g: &GoogleAds, access: &str, t: &Target) -> GResult<Targeting> {
    let crit: Vec<rows::Criterion> =
        g.client.search(access, &t.customer, t.login.as_deref(), rows::Q_CRITERIA).await?.iter().filter_map(rows::criterion).collect();
    let geo_ids: Vec<String> = crit
        .iter()
        .filter_map(|c| match c {
            rows::Criterion::Location { geo_id, .. } => Some(geo_id.clone()),
            rows::Criterion::DeviceOff { .. } => None,
        })
        .collect();
    let mut names: HashMap<String, (String, String)> = HashMap::new();
    if let Some(q) = rows::q_geo(&geo_ids) {
        match g.client.search(access, &t.customer, t.login.as_deref(), &q).await {
            Ok(r) => names.extend(r.iter().filter_map(rows::geo).map(|(id, n, cc)| (id, (n, cc)))),
            Err(GoogleError::Reconnect) => return Err(GoogleError::Reconnect),
            Err(GoogleError::Failed(_)) => {}
        }
    }
    let (mut locations, mut devices): Targeting = (HashMap::new(), HashMap::new());
    for c in crit {
        match c {
            rows::Criterion::Location { campaign, geo_id, negative } => {
                let (name, cc) = names.get(&geo_id).cloned().unwrap_or_else(|| (format!("Location {geo_id}"), String::new()));
                locations.entry(campaign).or_default().push(json!({ "name": name, "countryCode": cc, "negative": negative }));
            }
            rows::Criterion::DeviceOff { campaign, device } => devices.entry(campaign).or_default().push(device),
        }
    }
    Ok((locations, devices))
}

async fn fetch(g: &GoogleAds, t: &Target) -> GResult<Fetched> {
    let refresh = g
        .cipher
        .decrypt(&t.token_enc, &t.advertiser)
        .ok_or(GoogleError::Reconnect)?;
    let access = g.client.access_token(&refresh).await?;
    let login = t.login.as_deref();
    let q = |query: &'static str| g.client.search(&access, &t.customer, login, query);
    let campaigns = q(rows::Q_CAMPAIGNS).await?.iter().filter_map(rows::campaign).collect();
    let mut metrics: HashMap<String, rows::Metrics> = HashMap::new();
    // Metric rows are per day: add them up per campaign.
    for (cid, m) in q(rows::Q_METRICS).await?.iter().filter_map(rows::metrics) {
        let e = metrics.entry(cid).or_default();
        e.impressions += m.impressions;
        e.clicks += m.clicks;
        e.cost_micros += m.cost_micros;
        e.conversions += m.conversions;
    }
    let ad_groups = q(rows::Q_AD_GROUPS).await?.iter().filter_map(rows::ad_group).collect();
    let ads = q(rows::Q_ADS).await?.iter().filter_map(rows::ad).collect();
    let assets = q(rows::Q_ASSETS).await?.iter().filter_map(rows::asset).collect();
    let (locations, devices_off) = targeting(g, &access, t).await?;
    let stats = stats_save::fetch(&g.client, &stats_save::Scope { access: &access, customer: &t.customer, login }).await?;
    Ok(Fetched { campaigns, metrics, ad_groups, ads, assets, locations, devices_off, stats })
}

fn campaign_rows(f: &Fetched) -> Value {
    Value::Array(
        f.campaigns
            .iter()
            .map(|c| {
                let m = f.metrics.get(&c.google_id).copied().unwrap_or_default();
                json!({ "id": cuid(), "googleId": c.google_id, "name": c.name, "status": c.status,
                    "channel": c.channel, "bidding": c.bidding, "budget": c.budget_micros,
                    "period": c.budget_period, "start": c.start, "end": c.end, "impressions": m.impressions,
                    "clicks": m.clicks, "cost": m.cost_micros, "conversions": m.conversions,
                    "locations": f.locations.get(&c.google_id).cloned().unwrap_or_default(),
                    "devicesOff": f.devices_off.get(&c.google_id).cloned().unwrap_or_default() })
            })
            .collect(),
    )
}

/// Writes the fetched copy over the previous one, in one transaction.
async fn save(db: &PgPool, account: &str, f: &Fetched) -> AppResult<()> {
    let mut tx = db.begin().await?;
    let saved = sqlx::query(
        r#"INSERT INTO google_ads_campaign AS gc (id, "accountId", "googleId", name, status, "channelType",
             "biddingStrategyType", "budgetMicros", "budgetPeriod", "startDate", "endDate", impressions, clicks,
             "costMicros", conversions, locations, "excludedDevices")
           SELECT r.id, $1, r."googleId", r.name, r.status, r.channel, r.bidding, r.budget, r.period, r.start, r."end",
                  r.impressions, r.clicks, r.cost, r.conversions, COALESCE(r.locations, '[]'), COALESCE(r."devicesOff", '{}')
           FROM jsonb_to_recordset($2) AS r(id text, "googleId" text, name text, status text, channel text,
                bidding text, budget bigint, period text, start text, "end" text, impressions bigint, clicks bigint,
                cost bigint, conversions double precision, locations jsonb, "devicesOff" text[])
           ON CONFLICT ("accountId", "googleId") DO UPDATE SET name = EXCLUDED.name, status = EXCLUDED.status,
             "channelType" = EXCLUDED."channelType", "biddingStrategyType" = EXCLUDED."biddingStrategyType",
             "budgetMicros" = EXCLUDED."budgetMicros", "budgetPeriod" = EXCLUDED."budgetPeriod",
             locations = EXCLUDED.locations, "excludedDevices" = EXCLUDED."excludedDevices",
             "startDate" = EXCLUDED."startDate",
             "endDate" = EXCLUDED."endDate", impressions = EXCLUDED.impressions, clicks = EXCLUDED.clicks,
             "costMicros" = EXCLUDED."costMicros", conversions = EXCLUDED.conversions
           RETURNING gc.id, gc."googleId""#,
    )
    .bind(account)
    .bind(campaign_rows(f))
    .fetch_all(&mut *tx)
    .await?;
    let campaign_ids: HashMap<String, String> = saved.iter().map(|r| (r.get(1), r.get(0))).collect();
    let keep: Vec<String> = campaign_ids.keys().cloned().collect();
    sqlx::query(r#"DELETE FROM google_ads_campaign WHERE "accountId" = $1 AND NOT ("googleId" = ANY($2))"#)
        .bind(account)
        .bind(&keep)
        .execute(&mut *tx)
        .await?;
    // Ad groups and ads are shown inside their campaign, so they're simply replaced.
    let ids: Vec<String> = campaign_ids.values().cloned().collect();
    sqlx::query(r#"DELETE FROM google_ads_ad_group WHERE "campaignId" = ANY($1)"#)
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
    let group_ids = insert_ad_groups(&mut tx, f, &campaign_ids).await?;
    insert_ads(&mut tx, f, &group_ids).await?;
    sqlx::query(r#"DELETE FROM google_ads_asset WHERE "accountId" = $1"#).bind(account).execute(&mut *tx).await?;
    insert_assets(&mut tx, account, f).await?;
    stats_save::replace(&mut tx, account, &f.stats).await?;
    sqlx::query(r#"UPDATE google_ads_account SET "lastSyncedAt" = NOW(), "lastSyncError" = NULL WHERE id = $1"#)
        .bind(account)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

type Tx<'a> = sqlx::Transaction<'a, sqlx::Postgres>;

async fn insert_ad_groups(tx: &mut Tx<'_>, f: &Fetched, campaigns: &HashMap<String, String>) -> AppResult<HashMap<String, String>> {
    let mut ids = HashMap::new();
    let rows: Vec<Value> = f
        .ad_groups
        .iter()
        .filter_map(|g| {
            let campaign = campaigns.get(&g.campaign_google_id)?;
            let id = cuid();
            ids.insert(g.google_id.clone(), id.clone());
            Some(json!({ "id": id, "campaignId": campaign, "googleId": g.google_id, "name": g.name,
                "status": g.status, "type": g.kind, "cpc": g.cpc_bid_micros, "cpm": g.cpm_bid_micros }))
        })
        .collect();
    sqlx::query(
        r#"INSERT INTO google_ads_ad_group (id, "campaignId", "googleId", name, status, type, "cpcBidMicros", "cpmBidMicros")
           SELECT r.id, r."campaignId", r."googleId", r.name, r.status, r.type, r.cpc, r.cpm
           FROM jsonb_to_recordset($1) AS r(id text, "campaignId" text, "googleId" text, name text, status text, type text,
                                            cpc bigint, cpm bigint)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(Value::Array(rows))
    .execute(&mut **tx)
    .await?;
    Ok(ids)
}

async fn insert_ads(tx: &mut Tx<'_>, f: &Fetched, groups: &HashMap<String, String>) -> AppResult<()> {
    let rows: Vec<Value> = f
        .ads
        .iter()
        .filter_map(|a| {
            let group = groups.get(&a.ad_group_google_id)?;
            Some(json!({ "id": cuid(), "adGroupId": group, "googleId": a.google_id, "name": a.name,
                "type": a.kind, "status": a.status, "headlines": a.headlines, "descriptions": a.descriptions,
                "finalUrls": a.final_urls, "imageUrl": a.image_url, "w": a.width, "h": a.height,
                "business": a.business_name, "cta": a.cta_text, "long": a.long_headline,
                "images": a.image_asset_ids, "squares": a.square_image_asset_ids, "logos": a.logo_asset_ids }))
        })
        .collect();
    sqlx::query(
        r#"INSERT INTO google_ads_ad (id, "adGroupId", "googleId", name, type, status, headlines, descriptions,
                                      "finalUrls", "imageUrl", width, height, "businessName", "ctaText", "longHeadline",
                                      "imageAssetIds", "squareImageAssetIds", "logoAssetIds")
           SELECT r.id, r."adGroupId", r."googleId", r.name, r.type, r.status, r.headlines, r.descriptions,
                  r."finalUrls", r."imageUrl", r.w, r.h, r.business, r.cta, r.long, r.images, r.squares, r.logos
           FROM jsonb_to_recordset($1) AS r(id text, "adGroupId" text, "googleId" text, name text, type text,
                status text, headlines text[], descriptions text[], "finalUrls" text[], "imageUrl" text, w int, h int,
                business text, cta text, long text, images text[], squares text[], logos text[])
           ON CONFLICT DO NOTHING"#,
    )
    .bind(Value::Array(rows))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn insert_assets(tx: &mut Tx<'_>, account: &str, f: &Fetched) -> AppResult<()> {
    let rows: Vec<Value> = f
        .assets
        .iter()
        .map(|a| json!({ "id": cuid(), "googleId": a.google_id, "name": a.name, "url": a.url,
            "w": a.width, "h": a.height }))
        .collect();
    sqlx::query(
        r#"INSERT INTO google_ads_asset (id, "accountId", "googleId", name, "imageUrl", width, height)
           SELECT r.id, $1, r."googleId", r.name, r.url, r.w, r.h
           FROM jsonb_to_recordset($2) AS r(id text, "googleId" text, name text, url text, w int, h int)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(account)
    .bind(Value::Array(rows))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn record_failure(db: &PgPool, account: &str, message: &str) -> AppResult<()> {
    sqlx::query(r#"UPDATE google_ads_account SET "lastSyncError" = $2 WHERE id = $1"#)
        .bind(account)
        .bind(message)
        .execute(db)
        .await?;
    Ok(())
}

/// Imports one account of this advertiser.
pub async fn import_account(db: &PgPool, g: &GoogleAds, account: &str, advertiser: &str) -> AppResult<Outcome> {
    let Some(t) = claim(db, account, advertiser).await? else { return Ok(Outcome::Busy) };
    match fetch(g, &t).await {
        Ok(f) => {
            save(db, &t.id, &f).await?;
            Ok(Outcome::Imported {
                campaigns: f.campaigns.len(),
                ad_groups: f.ad_groups.len(),
                ads: f.ads.len(),
                assets: f.assets.len(),
            })
        }
        Err(GoogleError::Reconnect) => {
            store::mark_needs_reconnect(db, &t.connection).await?;
            Ok(Outcome::Reconnect)
        }
        Err(GoogleError::Failed(msg)) => {
            record_failure(db, &t.id, &msg).await?;
            Ok(Outcome::Failed(msg))
        }
    }
}
