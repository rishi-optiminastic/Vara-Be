//! Ad spend. The ad server reports spend in batches (e.g. one per campaign
//! per minute). Each batch is charged once, only from the campaign's hold,
//! and split between the publisher (their rev share) and Varaads.

use chrono::{DateTime, Utc};
use sqlx::PgPool;

use super::{holds, lock_wallet, post, publisher, Transfer, Tx, AD_REVENUE};
use crate::{error::{AppError, AppResult}, helpers};

pub struct SpendBatch {
    pub batch_id: String,
    pub campaign_id: String,
    pub placement_id: Option<String>,
    pub window_start: DateTime<Utc>,
    pub window_end: DateTime<Utc>,
    pub impressions: i32,
    pub clicks: i32,
    pub spend_micros: i64,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpendResult {
    pub duplicate: bool,
    pub billed_micros: i64,
    pub publisher_micros: i64,
    pub platform_micros: i64,
    pub overdelivery_micros: i64,
    pub remaining_micros: i64,
    pub budget_exhausted: bool,
}

struct Split {
    billed: i64,
    publisher: i64,
    platform: i64,
}

/// Records one spend batch. Replaying a batch id returns the original result
/// and charges nothing.
pub async fn record(db: &PgPool, b: &SpendBatch) -> AppResult<SpendResult> {
    let advertiser_id: String = sqlx::query_scalar(r#"SELECT "advertiserId" FROM campaign WHERE id = $1"#)
        .bind(&b.campaign_id)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound)?;
    let mut tx = db.begin().await?;
    let (wallet_id, account) = lock_wallet(&mut tx, &advertiser_id).await?;
    if let Some(done) = existing(&mut tx, &b.batch_id).await? {
        return Ok(done);
    }
    let payee = match &b.placement_id {
        Some(p) => Some(publisher::payee_for_placement(&mut tx, p).await?),
        None => None,
    };
    let h = holds::CampaignHold { campaign_id: b.campaign_id.clone(), wallet_id: wallet_id.clone(), account };
    let (_, held) = holds::current(&mut tx, &b.campaign_id).await?;
    let billed = b.spend_micros.min(held).max(0);
    let rev_share = payee.as_ref().map_or(0, |p| i64::from(p.rev_share_bps));
    let pub_cut = billed * rev_share / 10_000;
    let split = Split { billed, publisher: pub_cut, platform: billed - pub_cut };
    if billed > 0 {
        holds::set(&mut tx, &h, held - billed).await?;
        charge(&mut tx, b, &h, &split, payee.as_ref()).await?;
    }
    save_batch(&mut tx, b, &split, payee.as_ref().map(|p| p.publisher_id.as_str())).await?;
    tx.commit().await?;
    let remaining = held - billed;
    Ok(SpendResult {
        duplicate: false,
        billed_micros: billed,
        publisher_micros: split.publisher,
        platform_micros: split.platform,
        overdelivery_micros: b.spend_micros - billed,
        remaining_micros: remaining,
        budget_exhausted: remaining == 0,
    })
}

async fn existing(tx: &mut Tx<'_>, batch_id: &str) -> AppResult<Option<SpendResult>> {
    let row: Option<(i64, i64, i64, i64)> = sqlx::query_as(
        r#"SELECT "billedMicros", "publisherMicros", "platformMicros", "overdeliveryMicros" FROM ad_spend_batch WHERE id = $1"#,
    )
    .bind(batch_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.map(|(billed, publisher, platform, over)| SpendResult {
        duplicate: true,
        billed_micros: billed,
        publisher_micros: publisher,
        platform_micros: platform,
        overdelivery_micros: over,
        remaining_micros: -1,
        budget_exhausted: false,
    }))
}

/// Posts the spend transfers and updates the read models.
async fn charge(tx: &mut Tx<'_>, b: &SpendBatch, h: &holds::CampaignHold, s: &Split, payee: Option<&publisher::Payee>) -> AppResult<()> {
    if let Some(p) = payee.filter(|_| s.publisher > 0) {
        let id = format!("spend:{}:pub", b.batch_id);
        let credit = super::publisher_pending(&p.publisher_id);
        post(tx, Transfer { id: &id, debit: &h.account, credit: &credit, amount: s.publisher, code: "spend_publisher", reference: Some(&b.campaign_id) }).await?;
    }
    if s.platform > 0 {
        let id = format!("spend:{}:fee", b.batch_id);
        post(tx, Transfer { id: &id, debit: &h.account, credit: AD_REVENUE, amount: s.platform, code: "spend_platform", reference: Some(&b.campaign_id) }).await?;
    }
    sqlx::query(r#"UPDATE campaign SET "spentMicros" = "spentMicros" + $2 WHERE id = $1"#)
        .bind(&b.campaign_id)
        .bind(s.billed)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        r#"UPDATE wallet SET "balanceMicros" = "balanceMicros" - $2, "totalSpentMicros" = "totalSpentMicros" + $2,
           "updatedAt" = NOW() WHERE id = $1"#,
    )
    .bind(&h.wallet_id)
    .bind(s.billed)
    .execute(&mut **tx)
    .await?;
    daily_activity(tx, &h.wallet_id, b, s.billed).await?;
    if let Some(p) = payee {
        let earning = publisher::Earning { placement_id: b.placement_id.as_deref(), date: b.window_end.date_naive(), impressions: b.impressions, clicks: b.clicks, gross: s.billed, net: s.publisher };
        publisher::add_earning(tx, p, &earning).await?;
    }
    Ok(())
}

/// One "Ad spend" activity row per campaign per day, growing as batches land.
async fn daily_activity(tx: &mut Tx<'_>, wallet_id: &str, b: &SpendBatch, amount: i64) -> AppResult<()> {
    let reference = format!("spend:{}:{}", b.campaign_id, b.window_end.date_naive());
    let updated = sqlx::query(
        r#"UPDATE wallet_transaction SET "amountMicros" = "amountMicros" + $3, "occurredAt" = NOW()
           WHERE "walletId" = $1 AND reference = $2 AND type = 'AD_SPEND'::"WalletTxType""#,
    )
    .bind(wallet_id)
    .bind(&reference)
    .bind(amount)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if updated == 0 {
        sqlx::query(
            r#"INSERT INTO wallet_transaction (id, "walletId", type, status, "amountMicros", description, source, reference, "occurredAt")
               SELECT $1, $2, 'AD_SPEND'::"WalletTxType", 'COMPLETED'::"WalletTxStatus", $3, 'Ad spend · ' || name, 'campaign', $4, NOW()
               FROM campaign WHERE id = $5"#,
        )
        .bind(helpers::cuid())
        .bind(wallet_id)
        .bind(amount)
        .bind(&reference)
        .bind(&b.campaign_id)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn save_batch(tx: &mut Tx<'_>, b: &SpendBatch, s: &Split, publisher_id: Option<&str>) -> AppResult<()> {
    sqlx::query(
        r#"INSERT INTO ad_spend_batch (id, "campaignId", "placementId", "publisherId", "windowStart", "windowEnd",
             impressions, clicks, "reportedMicros", "billedMicros", "publisherMicros", "platformMicros", "overdeliveryMicros")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)"#,
    )
    .bind(&b.batch_id)
    .bind(&b.campaign_id)
    .bind(&b.placement_id)
    .bind(publisher_id)
    .bind(b.window_start.naive_utc())
    .bind(b.window_end.naive_utc())
    .bind(b.impressions)
    .bind(b.clicks)
    .bind(b.spend_micros)
    .bind(s.billed)
    .bind(s.publisher)
    .bind(s.platform)
    .bind(b.spend_micros - s.billed)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
