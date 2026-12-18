//! Imports one Meta ad account into Varaads' read-only copy. The stored copy
//! is replaced in one transaction, so a failed import leaves the last good copy.

use serde_json::{json, Value};
use sqlx::{PgPool, Row};

use super::{
    client::MetaError,
    fetch::{self, Fetched},
    rows, store, MetaAds,
};
use crate::{error::AppResult, helpers::cuid};

/// The import result shown to the advertiser.
pub enum Outcome {
    Imported { campaigns: usize, ad_sets: usize, ads: usize },
    /// Another import of this account started less than 2 minutes ago.
    Busy,
    Reconnect,
    Failed(String),
}

struct Target {
    id: String,
    account: String,
    currency: String,
    advertiser: String,
    connection: String,
    token_enc: String,
}

/// Claims the account for import (at most one import per 2 minutes).
async fn claim(db: &PgPool, account: &str, advertiser: &str) -> AppResult<Option<Target>> {
    let row = sqlx::query(
        r#"UPDATE meta_ads_account a SET "lastSyncAttemptAt" = NOW()
           FROM meta_ads_connection c
           WHERE a.id = $1 AND c.id = a."connectionId" AND c."advertiserId" = $2 AND c.status = 'ACTIVE'
             AND ("lastSyncAttemptAt" IS NULL OR "lastSyncAttemptAt" < NOW() - INTERVAL '2 minutes')
           RETURNING a.id, a."accountId", a."currencyCode", c."advertiserId", c.id, c."accessTokenEnc""#,
    )
    .bind(account)
    .bind(advertiser)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|r| Target {
        id: r.get(0),
        account: r.get(1),
        currency: r.get(2),
        advertiser: r.get(3),
        connection: r.get(4),
        token_enc: r.get(5),
    }))
}

/// Budget, dates and targeting of one campaign, from the campaign itself or,
/// when it has none, from its ad sets.
struct Summary {
    budget: Option<(i64, bool)>,
    start: Option<String>,
    end: Option<String>,
    locations: Vec<Value>,
    devices_off: Vec<String>,
    unsupported: Vec<String>,
}

fn summarise(c: &rows::Campaign, sets: &[&rows::AdSet]) -> Summary {
    let budget = c.budget.or_else(|| {
        let all: Vec<(i64, bool)> = sets.iter().filter_map(|s| s.budget).collect();
        let total = all.first()?.1;
        all.iter().all(|b| b.1 == total).then(|| (all.iter().map(|b| b.0).sum(), total))
    });
    let start = c.start.clone().or_else(|| sets.iter().filter_map(|s| s.start.clone()).min());
    let end = c.end.clone().or_else(|| {
        let ends: Vec<String> = sets.iter().filter_map(|s| s.end.clone()).collect();
        (ends.len() == sets.len()).then(|| ends.into_iter().max()).flatten()
    });
    let (mut locations, mut unsupported) = (Vec::<Value>::new(), Vec::<String>::new());
    for s in sets {
        for l in rows::locations(&s.targeting) {
            if !locations.contains(&l) {
                locations.push(l);
            }
        }
        for u in rows::unsupported(&s.targeting) {
            if !unsupported.contains(&u) {
                unsupported.push(u);
            }
        }
    }
    // A device type is off only if every ad set leaves it out.
    let offs: Vec<Vec<String>> = sets.iter().map(|s| rows::devices_off(&s.targeting)).collect();
    let devices_off = offs.first().cloned().unwrap_or_default().into_iter().filter(|d| offs.iter().all(|o| o.contains(d))).collect();
    Summary { budget, start, end, locations, devices_off, unsupported }
}

fn campaign_rows(f: &Fetched, currency: &str) -> Value {
    Value::Array(
        f.campaigns
            .iter()
            .map(|c| {
                let sets: Vec<&rows::AdSet> = f.ad_sets.iter().filter(|s| s.campaign_meta_id == c.meta_id).collect();
                let s = summarise(c, &sets);
                let m = f.metrics.get(&c.meta_id).copied().unwrap_or_default();
                json!({ "id": cuid(), "metaId": c.meta_id, "name": c.name, "status": c.status, "objective": c.objective,
                    "bid": c.bid_strategy, "budget": s.budget.map(|b| rows::to_micros(b.0, currency)),
                    "total": s.budget.is_some_and(|b| b.1), "start": s.start, "end": s.end,
                    "impressions": m.impressions, "clicks": m.clicks, "cost": m.cost_micros, "conversions": m.conversions,
                    "locations": s.locations, "devicesOff": s.devices_off, "unsupported": s.unsupported })
            })
            .collect(),
    )
}

#[path = "sync_save.rs"]
mod save;

async fn record_failure(db: &PgPool, account: &str, message: &str) -> AppResult<()> {
    sqlx::query(r#"UPDATE meta_ads_account SET "lastSyncError" = $2 WHERE id = $1"#)
        .bind(account)
        .bind(message)
        .execute(db)
        .await?;
    Ok(())
}

/// Imports one account of this advertiser.
pub async fn import_account(db: &PgPool, m: &MetaAds, account: &str, advertiser: &str) -> AppResult<Outcome> {
    let Some(t) = claim(db, account, advertiser).await? else { return Ok(Outcome::Busy) };
    let fetched = match m.cipher.decrypt(&t.token_enc, &t.advertiser) {
        Some(token) => fetch::fetch(&m.client, &token, &t.account).await,
        None => Err(MetaError::Reconnect),
    };
    match fetched {
        Ok(f) => {
            save::save(db, &t.id, (&f, campaign_rows(&f, &t.currency), &t.currency)).await?;
            Ok(Outcome::Imported { campaigns: f.campaigns.len(), ad_sets: f.ad_sets.len(), ads: f.ads.len() })
        }
        Err(MetaError::Reconnect) => {
            store::mark_needs_reconnect(db, &t.connection).await?;
            Ok(Outcome::Reconnect)
        }
        Err(MetaError::Failed(msg)) => {
            record_failure(db, &t.id, &msg).await?;
            Ok(Outcome::Failed(msg))
        }
    }
}
