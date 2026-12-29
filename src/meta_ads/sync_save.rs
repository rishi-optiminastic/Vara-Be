//! Writes a fetched Meta account over the previous copy, in one transaction.

use std::collections::HashMap;

use serde_json::{json, Value};
use sqlx::{PgPool, Row};

use super::{
    fetch::{Fetched, Image},
    rows,
};
use crate::{error::AppResult, helpers::cuid};

type Tx<'a> = sqlx::Transaction<'a, sqlx::Postgres>;

pub async fn save(db: &PgPool, account: &str, (f, campaigns, currency): (&Fetched, Value, &str)) -> AppResult<()> {
    let mut tx = db.begin().await?;
    let saved = sqlx::query(
        r#"INSERT INTO meta_ads_campaign AS mc (id, "accountId", "metaId", name, status, objective, "bidStrategy",
             "budgetMicros", "budgetIsTotal", "startDate", "endDate", impressions, clicks, "costMicros", conversions,
             locations, "excludedDevices", "unsupportedTargeting")
           SELECT r.id, $1, r."metaId", r.name, r.status, r.objective, r.bid, r.budget, COALESCE(r.total, false),
                  r.start, r."end", r.impressions, r.clicks, r.cost, r.conversions, COALESCE(r.locations, '[]'),
                  COALESCE(r."devicesOff", '{}'), COALESCE(r.unsupported, '{}')
           FROM jsonb_to_recordset($2) AS r(id text, "metaId" text, name text, status text, objective text, bid text,
                budget bigint, total boolean, start text, "end" text, impressions bigint, clicks bigint, cost bigint,
                conversions double precision, locations jsonb, "devicesOff" text[], unsupported text[])
           ON CONFLICT ("accountId", "metaId") DO UPDATE SET name = EXCLUDED.name, status = EXCLUDED.status,
             objective = EXCLUDED.objective, "bidStrategy" = EXCLUDED."bidStrategy",
             "budgetMicros" = EXCLUDED."budgetMicros", "budgetIsTotal" = EXCLUDED."budgetIsTotal",
             "startDate" = EXCLUDED."startDate", "endDate" = EXCLUDED."endDate", impressions = EXCLUDED.impressions,
             clicks = EXCLUDED.clicks, "costMicros" = EXCLUDED."costMicros", conversions = EXCLUDED.conversions,
             locations = EXCLUDED.locations, "excludedDevices" = EXCLUDED."excludedDevices",
             "unsupportedTargeting" = EXCLUDED."unsupportedTargeting"
           RETURNING mc.id, mc."metaId""#,
    )
    .bind(account)
    .bind(campaigns)
    .fetch_all(&mut *tx)
    .await?;
    let campaign_ids: HashMap<String, String> = saved.iter().map(|r| (r.get(1), r.get(0))).collect();
    let keep: Vec<String> = campaign_ids.keys().cloned().collect();
    sqlx::query(r#"DELETE FROM meta_ads_campaign WHERE "accountId" = $1 AND NOT ("metaId" = ANY($2))"#)
        .bind(account)
        .bind(&keep)
        .execute(&mut *tx)
        .await?;
    // Ad sets and ads are shown inside their campaign, so they're simply replaced.
    let ids: Vec<String> = campaign_ids.values().cloned().collect();
    sqlx::query(r#"DELETE FROM meta_ads_ad_set WHERE "campaignId" = ANY($1)"#).bind(&ids).execute(&mut *tx).await?;
    let set_ids = insert_ad_sets(&mut tx, f, (&campaign_ids, currency)).await?;
    insert_ads(&mut tx, f, &set_ids).await?;
    replace_daily(&mut tx, account, &f.daily).await?;
    sqlx::query(r#"UPDATE meta_ads_account SET "lastSyncedAt" = NOW(), "lastSyncError" = NULL, "dailyStatsAt" = NOW() WHERE id = $1"#)
        .bind(account)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

async fn insert_ad_sets(tx: &mut Tx<'_>, f: &Fetched, (campaigns, currency): (&HashMap<String, String>, &str)) -> AppResult<HashMap<String, String>> {
    let mut ids = HashMap::new();
    let rows: Vec<Value> = f
        .ad_sets
        .iter()
        .filter_map(|s| {
            let campaign = campaigns.get(&s.campaign_meta_id)?;
            let id = cuid();
            ids.insert(s.meta_id.clone(), id.clone());
            Some(json!({ "id": id, "campaignId": campaign, "metaId": s.meta_id, "name": s.name, "status": s.status,
                "goal": s.optimization_goal, "billing": s.billing_event, "bid": s.bid_strategy,
                "amount": s.bid_amount.map(|b| rows::to_micros(b, currency)),
                "budget": s.budget.map(|(b, _)| rows::to_micros(b, currency)), "total": s.budget.is_some_and(|(_, t)| t),
                "start": s.start, "end": s.end, "targeting": rows::targeting_summary(&s.targeting) }))
        })
        .collect();
    sqlx::query(
        r#"INSERT INTO meta_ads_ad_set (id, "campaignId", "metaId", name, status, "optimizationGoal", "billingEvent",
                                        "bidStrategy", "bidAmountMicros", "budgetMicros", "budgetIsTotal",
                                        "startDate", "endDate", targeting)
           SELECT r.id, r."campaignId", r."metaId", r.name, r.status, r.goal, r.billing, r.bid, r.amount, r.budget,
                  COALESCE(r.total, false), r.start, r."end", COALESCE(r.targeting, '{}')
           FROM jsonb_to_recordset($1) AS r(id text, "campaignId" text, "metaId" text, name text, status text,
                                            goal text, billing text, bid text, amount bigint, budget bigint,
                                            total boolean, start text, "end" text, targeting jsonb)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(Value::Array(rows))
    .execute(&mut **tx)
    .await?;
    Ok(ids)
}

/// An image hash, if known, else the creative's own link (size unknown).
fn picture(f: &Fetched, hash: &Option<String>, url: &Option<String>) -> Option<Image> {
    hash.as_ref()
        .and_then(|h| f.images.get(h).cloned())
        .or_else(|| url.clone().map(|url| Image { url, width: None, height: None }))
}

fn ad_row(f: &Fetched, a: &rows::Ad, set: &str) -> Value {
    let img = picture(f, &a.image_hash, &a.image_url);
    let (page_name, logo) = a.page_id.as_ref().and_then(|p| f.pages.get(p).cloned()).unwrap_or((None, None));
    let cards: Vec<Value> = a
        .cards
        .iter()
        .map(|c| {
            let i = picture(f, &c.image_hash, &c.image_url);
            json!({ "headline": c.headline, "description": c.description, "link": c.link,
                "imageUrl": i.as_ref().map(|i| i.url.clone()), "width": i.as_ref().and_then(|i| i.width),
                "height": i.as_ref().and_then(|i| i.height) })
        })
        .collect();
    json!({ "id": cuid(), "adSetId": set, "metaId": a.meta_id, "name": a.name, "status": a.status, "kind": a.kind,
        "headlines": a.headlines, "bodies": a.bodies, "descriptions": a.descriptions, "link": a.link, "cta": a.cta,
        "imageUrl": img.as_ref().map(|i| i.url.clone()), "w": img.as_ref().and_then(|i| i.width),
        "h": img.as_ref().and_then(|i| i.height), "page": page_name, "logo": logo, "cards": cards,
        "video": video(f, a) })
}

/// A video ad's video: Meta's details when they could be read, else its id and still.
fn video(f: &Fetched, a: &rows::Ad) -> Option<Value> {
    let id = a.video_id.as_ref()?;
    Some(f.videos.get(id).cloned().unwrap_or_else(|| json!({ "id": id, "title": null, "url": null, "thumbUrl": a.video_thumb, "seconds": null })))
}

async fn insert_ads(tx: &mut Tx<'_>, f: &Fetched, sets: &HashMap<String, String>) -> AppResult<()> {
    let rows: Vec<Value> = f.ads.iter().filter_map(|a| Some(ad_row(f, a, sets.get(&a.ad_set_meta_id)?))).collect();
    sqlx::query(
        r#"INSERT INTO meta_ads_ad (id, "adSetId", "metaId", name, status, kind, headlines, bodies, descriptions,
                                    "linkUrl", "ctaType", "imageUrl", width, height, "pageName", "logoUrl", cards, video)
           SELECT r.id, r."adSetId", r."metaId", r.name, r.status, r.kind, r.headlines, r.bodies, r.descriptions,
                  r.link, r.cta, r."imageUrl", r.w, r.h, r.page, r.logo, COALESCE(r.cards, '[]'), r.video
           FROM jsonb_to_recordset($1) AS r(id text, "adSetId" text, "metaId" text, name text, status text, kind text,
                headlines text[], bodies text[], descriptions text[], link text, cta text, "imageUrl" text, w int, h int,
                page text, logo text, cards jsonb, video jsonb)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(Value::Array(rows))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The account's daily results are replaced as a whole, like its campaigns.
async fn replace_daily(tx: &mut Tx<'_>, account: &str, daily: &[rows::Daily]) -> AppResult<()> {
    sqlx::query(r#"DELETE FROM meta_ads_daily_stat WHERE "accountId" = $1"#).bind(account).execute(&mut **tx).await?;
    for chunk in daily.chunks(2000) {
        let rows: Vec<Value> = chunk
            .iter()
            .map(|d| json!({ "date": d.date, "c": d.campaign, "s": d.ad_set, "a": d.ad, "i": d.m.impressions,
                "k": d.m.clicks, "cost": d.m.cost_micros, "conv": d.m.conversions }))
            .collect();
        sqlx::query(
            r#"INSERT INTO meta_ads_daily_stat ("accountId", date, "campaignMetaId", "adSetMetaId", "adMetaId",
                                                impressions, clicks, "costMicros", conversions)
               SELECT $1, r.date::date, r.c, r.s, r.a, r.i, r.k, r.cost, r.conv
               FROM jsonb_to_recordset($2) AS r(date text, c text, s text, a text, i bigint, k bigint, cost bigint,
                                                conv double precision)
               ON CONFLICT ("accountId", "adMetaId", date) DO NOTHING"#,
        )
        .bind(account)
        .bind(Value::Array(rows))
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}
