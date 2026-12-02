//! Wallet escrow lifecycle for advertiser ad spend.
//!
//! Owns the invariant: at any moment, `wallet.reservedMicros` equals the
//! sum of `campaign.reservedMicros` across that advertiser's campaigns, and
//! every ACTIVE campaign has `reservedMicros == max(0, budget - spent)`.
//!
//! When a campaign goes ACTIVE we reserve its remaining budget from the
//! wallet's available pool; when it leaves ACTIVE we release the remainder.
//! `reconcile_advertiser_reservations` repairs drift authoritatively (used
//! both as a self-heal on wallet reads and as a guard against stale data
//! from before this code shipped).

use sqlx::Postgres;

use crate::error::{AppError, AppResult};

/// Reserve `max(0, budget - spent)` for the given campaign against its
/// advertiser's wallet. Idempotent: a campaign that's already holding a
/// non-zero reservation is left alone. Returns `Err(PaymentRequired)` when
/// the wallet's available balance is too low to cover the target.
pub async fn reserve_for_campaign(
    db: &sqlx::PgPool,
    campaign_id: &str,
) -> AppResult<()> {
    let mut tx = db.begin().await?;

    let row: (String, i64, i64, i64) = sqlx::query_as(
        r#"SELECT "advertiserId", "budgetMicros", "spentMicros", "reservedMicros"
           FROM campaign WHERE id = $1"#,
    )
    .bind(campaign_id)
    .fetch_one(&mut *tx)
    .await?;
    let (advertiser_id, budget, spent, already_reserved) = row;

    if already_reserved > 0 {
        return Ok(());
    }
    let target = (budget - spent).max(0);
    if target == 0 {
        return Ok(());
    }

    let wallet: (String, i64, i64) = sqlx::query_as(
        r#"SELECT id, "balanceMicros", "reservedMicros" FROM wallet WHERE "advertiserId" = $1"#,
    )
    .bind(&advertiser_id)
    .fetch_one(&mut *tx)
    .await?;
    let (wallet_id, balance, reserved) = wallet;
    let available = balance - reserved;
    if available < target {
        return Err(AppError::PaymentRequired(format!(
            "Insufficient funds to activate. Need ₹{:.2}, available ₹{:.2}.",
            target as f64 / 1_000_000.0,
            available as f64 / 1_000_000.0
        )));
    }

    sqlx::query(
        r#"UPDATE wallet SET "reservedMicros" = "reservedMicros" + $2, "updatedAt" = NOW()
           WHERE id = $1"#,
    )
    .bind(&wallet_id)
    .bind(target)
    .execute(&mut *tx)
    .await?;

    sqlx::query(r#"UPDATE campaign SET "reservedMicros" = $2 WHERE id = $1"#)
        .bind(campaign_id)
        .bind(target)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(())
}

/// Release the remaining reservation (if any) for a campaign back to the
/// advertiser's available balance.
pub async fn release_from_campaign(
    db: &sqlx::PgPool,
    campaign_id: &str,
) -> AppResult<()> {
    let mut tx = db.begin().await?;

    let row: (String, i64) = sqlx::query_as(
        r#"SELECT "advertiserId", "reservedMicros" FROM campaign WHERE id = $1"#,
    )
    .bind(campaign_id)
    .fetch_one(&mut *tx)
    .await?;
    let (advertiser_id, reserved) = row;
    if reserved <= 0 {
        return Ok(());
    }

    sqlx::query(
        r#"UPDATE wallet SET "reservedMicros" = GREATEST(0, "reservedMicros" - $2),
                             "updatedAt" = NOW()
           WHERE "advertiserId" = $1"#,
    )
    .bind(&advertiser_id)
    .bind(reserved)
    .execute(&mut *tx)
    .await?;

    sqlx::query(r#"UPDATE campaign SET "reservedMicros" = 0 WHERE id = $1"#)
        .bind(campaign_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(())
}

/// Authoritative reconciler. Snaps every campaign's `reservedMicros` and
/// the wallet's `reservedMicros` to truth derived from each campaign's
/// status and budget vs. spend. Safe to run on every wallet read.
pub async fn reconcile_advertiser_reservations(
    db: &sqlx::PgPool,
    advertiser_id: &str,
) -> AppResult<()> {
    let mut tx: sqlx::Transaction<'_, Postgres> = db.begin().await?;

    let wallet_id: Option<String> =
        sqlx::query_scalar(r#"SELECT id FROM wallet WHERE "advertiserId" = $1"#)
            .bind(advertiser_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(wallet_id) = wallet_id else {
        return Ok(());
    };

    let campaigns: Vec<(String, String, i64, i64, i64)> = sqlx::query_as(
        r#"SELECT id, status::text, "budgetMicros", "spentMicros", "reservedMicros"
           FROM campaign WHERE "advertiserId" = $1"#,
    )
    .bind(advertiser_id)
    .fetch_all(&mut *tx)
    .await?;

    let mut total_reserved: i64 = 0;
    for (id, status, budget, spent, current_reserved) in campaigns {
        let truth = if status == "ACTIVE" { (budget - spent).max(0) } else { 0 };
        total_reserved += truth;
        if current_reserved != truth {
            sqlx::query(r#"UPDATE campaign SET "reservedMicros" = $2 WHERE id = $1"#)
                .bind(&id)
                .bind(truth)
                .execute(&mut *tx)
                .await?;
        }
    }

    sqlx::query(
        r#"UPDATE wallet SET "reservedMicros" = $2, "updatedAt" = NOW()
           WHERE id = $1 AND "reservedMicros" <> $2"#,
    )
    .bind(&wallet_id)
    .bind(total_reserved)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(())
}
