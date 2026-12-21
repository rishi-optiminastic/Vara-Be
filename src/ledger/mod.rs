//! Double-entry ledger in Postgres, modelled on TigerBeetle.
//!
//! * Accounts keep posted and pending debit/credit totals.
//! * Transfers are append-only and keyed by an idempotency id. A pending
//!   transfer (a hold) can later be voided; nothing else may change.
//! * Accounts flagged `noNegative` (advertiser wallets, publisher balances)
//!   can never have `debits + pending debits > credits`: a CHECK constraint
//!   enforces it, so a bug here fails the transaction instead of overdrawing.
//!
//! Older tables (`wallet`, `publisher_wallet`, `campaign.reservedMicros`) are
//! kept as read models, updated in the same transaction as the ledger and
//! verified by `check::run`.

pub mod check;
pub mod holds;
pub mod publisher;
pub mod spend;
pub mod topup;

use sqlx::{Postgres, Transaction};

use crate::error::{AppError, AppResult};

pub type Tx<'a> = Transaction<'a, Postgres>;

pub const OPENING_BALANCE: &str = "la_sys_opening_balance";
pub const RAZORPAY_CLEARING: &str = "la_sys_razorpay_clearing";
pub const CAMPAIGN_HOLDS: &str = "la_sys_campaign_holds";
pub const AD_REVENUE: &str = "la_sys_ad_revenue";
pub const GATEWAY_FEES: &str = "la_sys_gateway_fees";
pub const BANK_SETTLEMENT: &str = "la_sys_bank_settlement";
pub const PAYOUT_CLEARING: &str = "la_sys_payout_clearing";

/// INR micros per paise (1 INR = 100 paise = 1_000_000 micros).
pub const MICROS_PER_PAISE: i64 = 10_000;

pub struct Transfer<'a> {
    pub id: &'a str,
    pub debit: &'a str,
    pub credit: &'a str,
    pub amount: i64,
    pub code: &'a str,
    pub reference: Option<&'a str>,
}

/// Id for a NEW user's wallet account. Accounts created before the
/// multi-account change keep their old `la_wallet_<advertiserId>` id, so
/// always look the account up by user (see ensure_wallet_account).
fn new_wallet_account_id(user_id: &str) -> String {
    format!("la_wallet_u_{user_id}")
}

pub fn publisher_available(publisher_id: &str) -> String {
    format!("la_pub_avail_{publisher_id}")
}

pub fn publisher_pending(publisher_id: &str) -> String {
    format!("la_pub_pend_{publisher_id}")
}

/// Turns the no-negative CHECK into a clean 402 instead of a 500.
fn map_overdraw(e: sqlx::Error) -> AppError {
    match &e {
        sqlx::Error::Database(db) if db.constraint() == Some("ledger_account_no_negative_check") => {
            AppError::PaymentRequired("Insufficient funds".into())
        }
        _ => AppError::from(e),
    }
}

async fn insert(tx: &mut Tx<'_>, t: &Transfer<'_>, status: &str) -> AppResult<bool> {
    if t.amount <= 0 {
        return Err(AppError::Internal(format!("ledger transfer {} has amount {}", t.id, t.amount)));
    }
    let rows = sqlx::query(
        r#"INSERT INTO ledger_transfer (id, "debitAccountId", "creditAccountId", "amountMicros", status, code, reference)
           VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (id) DO NOTHING"#,
    )
    .bind(t.id)
    .bind(t.debit)
    .bind(t.credit)
    .bind(t.amount)
    .bind(status)
    .bind(t.code)
    .bind(t.reference)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    Ok(rows == 1)
}

/// Adds `delta` to one total column of an account. Column names are fixed
/// strings chosen in this module, never user input.
async fn bump(tx: &mut Tx<'_>, account: &str, column: &str, delta: i64) -> AppResult<()> {
    let sql = format!(r#"UPDATE ledger_account SET "{column}" = "{column}" + $2, "updatedAt" = NOW() WHERE id = $1"#);
    let rows = sqlx::query(&sql).bind(account).bind(delta).execute(&mut **tx).await.map_err(map_overdraw)?.rows_affected();
    if rows != 1 {
        return Err(AppError::Internal(format!("ledger account {account} missing")));
    }
    Ok(())
}

/// Posts a transfer. Returns false if this id was already recorded.
pub async fn post(tx: &mut Tx<'_>, t: Transfer<'_>) -> AppResult<bool> {
    if !insert(tx, &t, "posted").await? {
        return Ok(false);
    }
    bump(tx, t.debit, "debitsPostedMicros", t.amount).await?;
    bump(tx, t.credit, "creditsPostedMicros", t.amount).await?;
    Ok(true)
}

/// Creates a pending transfer (a hold). Fails with 402 if the debit account
/// cannot cover it. Returns false if this id was already recorded.
pub async fn pend(tx: &mut Tx<'_>, t: Transfer<'_>) -> AppResult<bool> {
    if !insert(tx, &t, "pending").await? {
        return Ok(false);
    }
    bump(tx, t.debit, "debitsPendingMicros", t.amount).await?;
    bump(tx, t.credit, "creditsPendingMicros", t.amount).await?;
    Ok(true)
}

/// Voids a pending transfer and returns its amount (0 if it was not pending).
pub async fn void(tx: &mut Tx<'_>, id: &str) -> AppResult<i64> {
    let row: Option<(String, String, i64)> = sqlx::query_as(
        r#"UPDATE ledger_transfer SET status = 'voided' WHERE id = $1 AND status = 'pending'
           RETURNING "debitAccountId", "creditAccountId", "amountMicros""#,
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((debit, credit, amount)) = row else { return Ok(0) };
    bump(tx, &debit, "debitsPendingMicros", -amount).await?;
    bump(tx, &credit, "creditsPendingMicros", -amount).await?;
    Ok(amount)
}

/// Amount of a transfer if it is still pending.
pub async fn pending_amount(tx: &mut Tx<'_>, id: &str) -> AppResult<i64> {
    let amount: Option<i64> =
        sqlx::query_scalar(r#"SELECT "amountMicros" FROM ledger_transfer WHERE id = $1 AND status = 'pending'"#)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    Ok(amount.unwrap_or(0))
}

/// The user's wallet account (shared by all their advertising accounts),
/// created on first use. A wallet that already holds money gets one opening
/// transfer so the ledger matches it. Caller must hold the wallet row lock.
pub async fn ensure_wallet_account(tx: &mut Tx<'_>, user_id: &str, wallet: (&str, i64)) -> AppResult<String> {
    let existing: Option<String> = sqlx::query_scalar(
        r#"SELECT id FROM ledger_account WHERE "userId" = $1 AND code = 'advertiser_wallet'"#,
    )
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(account) = existing {
        return Ok(account);
    }
    let account = new_wallet_account_id(user_id);
    let created = sqlx::query(
        r#"INSERT INTO ledger_account (id, code, "userId", "noNegative")
           VALUES ($1, 'advertiser_wallet', $2, true) ON CONFLICT ("userId", code) DO NOTHING"#,
    )
    .bind(&account)
    .bind(user_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    let (wallet_id, balance) = wallet;
    if created == 1 && balance > 0 {
        let id = format!("opening:{wallet_id}");
        post(tx, Transfer { id: &id, debit: OPENING_BALANCE, credit: &account, amount: balance, code: "opening_balance", reference: None }).await?;
    }
    Ok(account)
}

/// Locks the user's INR wallet row (shared by all their advertising
/// accounts) and makes sure its ledger account exists. A user who never
/// opened Billing has no wallet row yet: create an empty one, so activating
/// says "Insufficient funds" instead of failing. Every money movement takes
/// this lock first, so activations from different accounts of the same user
/// are serialised and can't overspend. Returns (wallet id, ledger account id).
pub async fn lock_wallet(tx: &mut Tx<'_>, user_id: &str) -> AppResult<(String, String)> {
    sqlx::query(
        r#"INSERT INTO wallet (id, "userId", currency, "createdAt", "updatedAt")
           VALUES ($1, $2, 'INR', NOW(), NOW())
           ON CONFLICT ("userId", currency) DO NOTHING"#,
    )
    .bind(crate::helpers::cuid())
    .bind(user_id)
    .execute(&mut **tx)
    .await?;
    let wallet: (String, i64) = sqlx::query_as(
        r#"SELECT id, "balanceMicros" FROM wallet WHERE "userId" = $1 AND currency = 'INR' FOR UPDATE"#,
    )
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| AppError::Internal("wallet missing".into()))?;
    let account = ensure_wallet_account(tx, user_id, (&wallet.0, wallet.1)).await?;
    Ok((wallet.0, account))
}

/// The owner of a campaign's advertising account: the user whose wallet pays.
pub async fn campaign_payer<'e, E: sqlx::PgExecutor<'e>>(db: E, campaign_id: &str) -> AppResult<(String, String)> {
    sqlx::query_as(
        r#"SELECT a."userId", a.id FROM campaign c JOIN advertiser a ON a.id = c."advertiserId" WHERE c.id = $1"#,
    )
    .bind(campaign_id)
    .fetch_optional(db)
    .await?
    .ok_or(AppError::NotFound)
}
