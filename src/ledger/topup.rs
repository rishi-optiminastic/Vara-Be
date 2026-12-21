//! Wallet top-ups: one Razorpay payment credits one wallet exactly once.

use sqlx::PgPool;

use super::{lock_wallet, post, Transfer, RAZORPAY_CLEARING};
use crate::{
    error::{AppError, AppResult},
    helpers,
};

/// A captured Razorpay payment to credit to the advertiser who owns the order.
pub struct TopupCredit<'a> {
    pub provider_order_id: &'a str,
    pub payment_id: &'a str,
    pub amount_micros: i64,
}

/// Credits a captured top-up exactly once. Returns true if this call credited
/// the wallet, false if the order was already paid (webhook + verify race,
/// retries, replays, reconciliation).
pub async fn credit_topup(db: &PgPool, c: TopupCredit<'_>) -> AppResult<bool> {
    let mut tx = db.begin().await?;
    // Row lock serialises the webhook, the checkout verify and reconciliation.
    let order: Option<(String, String, i64, String)> = sqlx::query_as(
        r#"SELECT id, "userId", "amountMicros", status FROM payment_order
           WHERE "providerOrderId" = $1 FOR UPDATE"#,
    )
    .bind(c.provider_order_id)
    .fetch_optional(&mut *tx)
    .await?;
    // The wallet is the one of the user who created the verified order.
    let (order_id, user_id, order_amount, status) = order.ok_or(AppError::NotFound)?;
    if status == "paid" {
        tx.commit().await?;
        return Ok(false);
    }
    if order_amount != c.amount_micros {
        return Err(AppError::Validation("Payment amount does not match the order".into()));
    }
    let (wallet_id, account) = lock_wallet(&mut tx, &user_id).await?;
    let transfer_id = format!("topup:razorpay:{}", c.payment_id);
    let t = Transfer { id: &transfer_id, debit: RAZORPAY_CLEARING, credit: &account, amount: c.amount_micros, code: "topup", reference: Some(c.payment_id) };
    if !post(&mut tx, t).await? {
        tx.commit().await?;
        return Ok(false);
    }
    sqlx::query(
        r#"UPDATE wallet SET "balanceMicros" = "balanceMicros" + $2,
           "totalDepositedMicros" = "totalDepositedMicros" + $2, "updatedAt" = NOW() WHERE id = $1"#,
    )
    .bind(&wallet_id)
    .bind(c.amount_micros)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        r#"INSERT INTO wallet_transaction (id, "walletId", type, status, "amountMicros", description, source, reference, "occurredAt")
           VALUES ($1, $2, 'DEPOSIT'::"WalletTxType", 'COMPLETED'::"WalletTxStatus", $3, 'Added funds via Razorpay', 'razorpay', $4, NOW())"#,
    )
    .bind(helpers::cuid())
    .bind(&wallet_id)
    .bind(c.amount_micros)
    .bind(c.payment_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        r#"UPDATE payment_order SET status = 'paid', "providerPaymentId" = $2, "transferId" = $3,
           "failureReason" = NULL, "updatedAt" = NOW() WHERE id = $1"#,
    )
    .bind(&order_id)
    .bind(c.payment_id)
    .bind(&transfer_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::info!(user_id = %user_id, payment_id = %c.payment_id, amount_micros = c.amount_micros, "wallet top-up credited");
    Ok(true)
}

/// Records a failed attempt on an order that has not been paid. Razorpay lets
/// the buyer retry on the same order, so a later success still credits.
pub async fn mark_order_failed(db: &PgPool, provider_order_id: &str, reason: &str) -> AppResult<()> {
    sqlx::query(
        r#"UPDATE payment_order SET status = 'failed', "failureReason" = $2, "updatedAt" = NOW()
           WHERE "providerOrderId" = $1 AND status <> 'paid'"#,
    )
    .bind(provider_order_id)
    .bind(reason.chars().take(200).collect::<String>())
    .execute(db)
    .await?;
    Ok(())
}
