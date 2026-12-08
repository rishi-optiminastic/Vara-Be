//! Publisher balances on the ledger. Two accounts per publisher, both
//! never negative:
//!   publisher_pending   - net earnings not yet on a finalized statement
//!   publisher_available - net earnings the publisher may withdraw
//! Flow: spend/earning -> pending --statement--> available --payout--> payout_clearing --sent--> bank.

use chrono::NaiveDate;

use super::{post, publisher_available, publisher_pending, Transfer, Tx, AD_REVENUE, BANK_SETTLEMENT, OPENING_BALANCE, PAYOUT_CLEARING};
use crate::{error::{AppError, AppResult}, helpers};

pub struct Payee {
    pub publisher_id: String,
    pub wallet_id: String,
    pub rev_share_bps: i32,
}

pub struct Earning<'a> {
    pub placement_id: Option<&'a str>,
    pub date: NaiveDate,
    pub impressions: i32,
    pub clicks: i32,
    pub gross: i64,
    pub net: i64,
}

/// Creates the publisher's two accounts if missing. A wallet that already
/// has an available balance gets one opening transfer so the ledger matches.
pub async fn ensure_accounts(tx: &mut Tx<'_>, publisher_id: &str) -> AppResult<()> {
    let avail = publisher_available(publisher_id);
    let created = sqlx::query(
        r#"INSERT INTO ledger_account (id, code, "publisherId", "noNegative") VALUES
             ($1, 'publisher_available', $3, true), ($2, 'publisher_pending', $3, true)
           ON CONFLICT (id) DO NOTHING"#,
    )
    .bind(&avail)
    .bind(publisher_pending(publisher_id))
    .bind(publisher_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if created == 0 {
        return Ok(());
    }
    let opening: Option<(String, i64)> =
        sqlx::query_as(r#"SELECT id, "availableMicros" FROM publisher_wallet WHERE "publisherId" = $1"#)
            .bind(publisher_id)
            .fetch_optional(&mut **tx)
            .await?;
    if let Some((wallet_id, amount)) = opening.filter(|(_, a)| *a > 0) {
        let id = format!("opening:pub_avail:{wallet_id}");
        post(tx, Transfer { id: &id, debit: OPENING_BALANCE, credit: &avail, amount, code: "opening_balance", reference: None }).await?;
    }
    Ok(())
}

/// Resolves who gets paid for a placement, creating their wallet and ledger
/// accounts if needed, and locks their wallet row.
pub async fn payee_for_placement(tx: &mut Tx<'_>, placement_id: &str) -> AppResult<Payee> {
    let publisher_id: String = sqlx::query_scalar(r#"SELECT "publisherId" FROM placement WHERE id = $1"#)
        .bind(placement_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| AppError::Validation("Unknown placement".into()))?;
    sqlx::query(
        r#"INSERT INTO publisher_wallet (id, "publisherId", "createdAt", "updatedAt") VALUES ($1, $2, NOW(), NOW())
           ON CONFLICT ("publisherId") DO NOTHING"#,
    )
    .bind(helpers::cuid())
    .bind(&publisher_id)
    .execute(&mut **tx)
    .await?;
    let (wallet_id, rev_share_bps): (String, i32) =
        sqlx::query_as(r#"SELECT id, "revShareBps" FROM publisher_wallet WHERE "publisherId" = $1 FOR UPDATE"#)
            .bind(&publisher_id)
            .fetch_one(&mut **tx)
            .await?;
    ensure_accounts(tx, &publisher_id).await?;
    Ok(Payee { publisher_id, wallet_id, rev_share_bps })
}

/// Adds spend to the publisher's open earning row for that placement and day
/// (one row per placement per day) and to `pendingMicros` (gross, as before).
pub async fn add_earning(tx: &mut Tx<'_>, p: &Payee, e: &Earning<'_>) -> AppResult<()> {
    let updated = sqlx::query(
        r#"UPDATE publisher_earning SET impressions = impressions + $4, clicks = clicks + $5,
             "grossMicros" = "grossMicros" + $6, "netMicros" = "netMicros" + $7, "feeMicros" = "feeMicros" + $6 - $7
           WHERE id = (SELECT id FROM publisher_earning WHERE "publisherWalletId" = $1 AND "placementId" IS NOT DISTINCT FROM $2
                       AND date = $3 AND "statementId" IS NULL AND status = 'PENDING' LIMIT 1)"#,
    )
    .bind(&p.wallet_id).bind(e.placement_id).bind(e.date).bind(e.impressions).bind(e.clicks).bind(e.gross).bind(e.net)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if updated == 0 {
        sqlx::query(
            r#"INSERT INTO publisher_earning (id, "publisherWalletId", "placementId", date, impressions, clicks,
                 "grossMicros", "feeMicros", "netMicros", status, "createdAt")
               VALUES ($1, $2, $3, $4, $5, $6, $7, $7 - $8, $8, 'PENDING', NOW())"#,
        )
        .bind(helpers::cuid()).bind(&p.wallet_id).bind(e.placement_id).bind(e.date).bind(e.impressions).bind(e.clicks).bind(e.gross).bind(e.net)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query(r#"UPDATE publisher_wallet SET "pendingMicros" = "pendingMicros" + $2, "updatedAt" = NOW() WHERE id = $1"#)
        .bind(&p.wallet_id)
        .bind(e.gross)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Earning credited directly by the ad server without an advertiser behind
/// it (legacy endpoint): funded from Varaads' ad revenue.
pub async fn legacy_earning(tx: &mut Tx<'_>, publisher_id: &str, earning_id: &str, net: i64) -> AppResult<()> {
    ensure_accounts(tx, publisher_id).await?;
    if net <= 0 {
        return Ok(());
    }
    let id = format!("earning:{earning_id}");
    let credit = publisher_pending(publisher_id);
    post(tx, Transfer { id: &id, debit: AD_REVENUE, credit: &credit, amount: net, code: "earning", reference: Some(earning_id) }).await?;
    Ok(())
}

/// A finalized statement moves its net from pending to available.
pub async fn statement(tx: &mut Tx<'_>, publisher_id: &str, statement_id: &str, net: i64) -> AppResult<()> {
    ensure_accounts(tx, publisher_id).await?;
    if net <= 0 {
        return Ok(());
    }
    let id = format!("statement:{statement_id}");
    let (debit, credit) = (publisher_pending(publisher_id), publisher_available(publisher_id));
    post(tx, Transfer { id: &id, debit: &debit, credit: &credit, amount: net, code: "statement", reference: Some(statement_id) }).await?;
    Ok(())
}

/// A withdrawal request: available -> payout clearing. 402 if it would overdraw.
pub async fn payout(tx: &mut Tx<'_>, publisher_id: &str, payout_id: &str, amount: i64) -> AppResult<()> {
    ensure_accounts(tx, publisher_id).await?;
    let id = format!("payout:{payout_id}");
    let debit = publisher_available(publisher_id);
    post(tx, Transfer { id: &id, debit: &debit, credit: PAYOUT_CLEARING, amount, code: "payout", reference: Some(payout_id) }).await?;
    Ok(())
}

/// The bank / UPI transfer was sent: payout clearing -> bank.
pub async fn payout_sent(tx: &mut Tx<'_>, payout_id: &str, amount: i64) -> AppResult<()> {
    if amount <= 0 {
        return Ok(());
    }
    let id = format!("payout_sent:{payout_id}");
    post(tx, Transfer { id: &id, debit: PAYOUT_CLEARING, credit: BANK_SETTLEMENT, amount, code: "payout_sent", reference: Some(payout_id) }).await?;
    Ok(())
}
