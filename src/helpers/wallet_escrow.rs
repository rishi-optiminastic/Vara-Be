//! Wallet escrow for advertiser ad spend, backed by ledger holds.
//!
//! Invariant: every ACTIVE campaign holds `max(0, budget - spent)` as one
//! pending ledger transfer; every other campaign holds nothing.
//! `campaign.reservedMicros` and `wallet.reservedMicros` mirror the holds.
//! The wallet belongs to the account owner (a user) and is shared by all of
//! their advertising accounts, so holds are checked and repaired per user.

use sqlx::PgPool;

use crate::{
    error::{AppError, AppResult},
    helpers::money::format_inr,
    ledger::{self, holds},
};

/// Campaigns paid by this user's wallet, i.e. of every account they own.
const PAID_BY: &str = r#"c."advertiserId" IN (SELECT id FROM advertiser WHERE "userId" = $1)"#;

async fn hold_ctx(
    tx: &mut ledger::Tx<'_>,
    payer: &str,
    campaign_id: &str,
) -> AppResult<holds::CampaignHold> {
    let (wallet_id, account) = ledger::lock_wallet(tx, payer).await?;
    Ok(holds::CampaignHold { campaign_id: campaign_id.to_string(), wallet_id, account })
}

/// Holds `max(0, budget - spent)` for the campaign. Idempotent: a campaign
/// already holding funds is left alone. 402 when the wallet can't cover it.
pub async fn reserve_for_campaign(db: &PgPool, campaign_id: &str) -> AppResult<()> {
    let (payer, _) = ledger::campaign_payer(db, campaign_id).await?;
    let mut tx = db.begin().await?;
    let h = hold_ctx(&mut tx, &payer, campaign_id).await?;
    let (_, held) = holds::current(&mut tx, campaign_id).await?;
    if held > 0 {
        return Ok(());
    }
    let (budget, spent): (i64, i64) =
        sqlx::query_as(r#"SELECT "budgetMicros", "spentMicros" FROM campaign WHERE id = $1"#)
            .bind(campaign_id)
            .fetch_one(&mut *tx)
            .await?;
    let target = (budget - spent).max(0);
    if target == 0 {
        return Ok(());
    }
    let available = holds::available(&mut tx, &h.account).await?;
    if available < target {
        return Err(AppError::PaymentRequired(format!(
            "Insufficient funds to activate. Need {}, available {}.",
            format_inr(target),
            format_inr(available.max(0))
        )));
    }
    holds::set(&mut tx, &h, target).await?;
    tx.commit().await?;
    Ok(())
}

/// Releases the campaign's remaining hold back to the wallet.
pub async fn release_from_campaign(db: &PgPool, campaign_id: &str) -> AppResult<()> {
    let (payer, _) = ledger::campaign_payer(db, campaign_id).await?;
    let mut tx = db.begin().await?;
    let h = hold_ctx(&mut tx, &payer, campaign_id).await?;
    holds::set(&mut tx, &h, 0).await?;
    tx.commit().await?;
    Ok(())
}

/// True when any hold or mirror column disagrees with the campaign states.
/// Read-only, so the 3-second wallet poll stays cheap when nothing drifted.
async fn has_drift(db: &PgPool, user_id: &str) -> AppResult<bool> {
    let sql = format!(
        r#"SELECT EXISTS (
             SELECT 1 FROM campaign c
             LEFT JOIN ledger_transfer t ON t.id = c."holdTransferId" AND t.status = 'pending'
             WHERE {PAID_BY} AND (
               COALESCE(t."amountMicros", 0) <> CASE WHEN c.status = 'ACTIVE'
                   THEN GREATEST(c."budgetMicros" - c."spentMicros", 0) ELSE 0 END
               OR c."reservedMicros" <> COALESCE(t."amountMicros", 0))
           ) OR EXISTS (
             SELECT 1 FROM wallet w
             LEFT JOIN ledger_account a ON a."userId" = w."userId" AND a.code = 'advertiser_wallet'
             WHERE w."userId" = $1 AND (a.id IS NULL OR w."reservedMicros" <> a."debitsPendingMicros")
           )"#
    );
    let drift: bool = sqlx::query_scalar(&sql).bind(user_id).fetch_one(db).await?;
    Ok(drift)
}

/// Repairs holds so they match campaign states. If the wallet can no longer
/// cover an active campaign's full remaining budget, the hold is capped at
/// what is available and a warning is logged.
pub async fn reconcile_user_reservations(db: &PgPool, user_id: &str) -> AppResult<()> {
    let has_wallet: bool =
        sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM wallet WHERE "userId" = $1)"#)
            .bind(user_id)
            .fetch_one(db)
            .await?;
    if !has_wallet || !has_drift(db, user_id).await? {
        return Ok(());
    }
    let mut tx = db.begin().await?;
    let (wallet_id, account) = ledger::lock_wallet(&mut tx, user_id).await?;
    let sql = format!(
        r#"SELECT c.id, c.status::text, c."budgetMicros", c."spentMicros" FROM campaign c WHERE {PAID_BY} ORDER BY c.id"#
    );
    let campaigns: Vec<(String, String, i64, i64)> =
        sqlx::query_as(&sql).bind(user_id).fetch_all(&mut *tx).await?;
    for (id, status, budget, spent) in campaigns {
        let truth = if status == "ACTIVE" { (budget - spent).max(0) } else { 0 };
        let h = holds::CampaignHold {
            campaign_id: id.clone(),
            wallet_id: wallet_id.clone(),
            account: account.clone(),
        };
        let (_, held) = holds::current(&mut tx, &id).await?;
        let room = held + holds::available(&mut tx, &account).await?.max(0);
        let target = truth.min(room);
        if target < truth {
            tracing::warn!(campaign_id = %id, truth, target, "active campaign hold capped by wallet balance");
        }
        holds::set(&mut tx, &h, target).await?;
    }
    sync_mirrors(&mut tx, user_id, &wallet_id).await?;
    tx.commit().await?;
    Ok(())
}

/// Snaps the read-model columns to the ledger.
async fn sync_mirrors(
    tx: &mut ledger::Tx<'_>,
    user_id: &str,
    wallet_id: &str,
) -> AppResult<()> {
    let sql = format!(
        r#"UPDATE campaign c SET "reservedMicros" = COALESCE(t."amountMicros", 0)
           FROM campaign c2 LEFT JOIN ledger_transfer t ON t.id = c2."holdTransferId" AND t.status = 'pending'
           WHERE c.id = c2.id AND {PAID_BY} AND c."reservedMicros" <> COALESCE(t."amountMicros", 0)"#
    );
    sqlx::query(&sql).bind(user_id).execute(&mut **tx).await?;
    sqlx::query(
        r#"UPDATE wallet w SET "reservedMicros" = a."debitsPendingMicros", "updatedAt" = NOW()
           FROM ledger_account a WHERE w.id = $1 AND a."userId" = w."userId" AND a.code = 'advertiser_wallet'
             AND w."reservedMicros" <> a."debitsPendingMicros""#,
    )
    .bind(wallet_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
