//! Daily reconciliation of Razorpay settlements against the ledger.
//!
//! For every payment Razorpay settled on a day:
//!   * our order is paid and amounts agree -> post settlement + gateway fee
//!     (razorpay_clearing is emptied for that payment)            "matched"
//!   * our order exists but was never credited (missed webhook) -> credit it
//!     now through the normal path, then settle                   "credited_late"
//!   * Razorpay's amount differs from our order -> nothing posted  "amount_mismatch"
//!   * not one of our top-ups                                      "unknown_payment"
//! Paid top-ups older than 3 days with no settlement are listed as "unsettled".
//! Every transfer id is derived from the payment id, so re-running a day is safe.

use chrono::{Duration, NaiveDate};
use serde_json::{json, Value};

use crate::{
    error::{AppError, AppResult},
    handlers::payments,
    helpers,
    ledger::{self, Transfer, BANK_SETTLEMENT, GATEWAY_FEES, MICROS_PER_PAISE, RAZORPAY_CLEARING},
    razorpay::{valid_order_id, valid_payment_id, RzpReconItem},
    state::AppState,
};

struct Outcome {
    kind: &'static str,
    detail: Option<String>,
}

impl Outcome {
    fn new(kind: &'static str, detail: Option<String>) -> Self {
        Self { kind, detail }
    }
    fn flagged(&self) -> bool {
        self.kind != "matched"
    }
}

pub async fn run(state: &AppState, day: NaiveDate) -> AppResult<Value> {
    let rzp = state.razorpay.as_deref().ok_or(AppError::ServiceUnavailable)?;
    let run_id = helpers::cuid();
    sqlx::query(r#"INSERT INTO recon_run (id, day) VALUES ($1, $2)"#).bind(&run_id).bind(day).execute(&state.db).await?;
    let items = match rzp.settlement_recon(day).await {
        Ok(items) => items,
        Err(e) => {
            finish(state, &run_id, "failed", (0, 0), Some(&e.to_string())).await?;
            return Err(e);
        }
    };
    let (mut matched, mut flagged): (i32, i32) = (0, 0);
    for item in items.iter().filter(|i| i.kind == "payment") {
        let outcome = match settle_item(state, item).await {
            Ok(o) => o,
            Err(e) => Outcome::new("amount_mismatch", Some(format!("error: {e}"))),
        };
        if outcome.flagged() { flagged += 1 } else { matched += 1 }
        record(state, &run_id, item, &outcome).await?;
    }
    flagged += i32::try_from(unsettled(state, &run_id, day).await?).unwrap_or(i32::MAX);
    let status = if flagged == 0 { "ok" } else { "flagged" };
    finish(state, &run_id, status, (matched, flagged), None).await?;
    tracing::info!(%day, matched, flagged, "razorpay settlement reconciliation finished");
    Ok(json!({ "runId": run_id, "day": day, "status": status, "matched": matched, "flagged": flagged }))
}

async fn settle_item(state: &AppState, item: &RzpReconItem) -> AppResult<Outcome> {
    if !valid_payment_id(&item.entity_id) {
        return Ok(Outcome::new("unknown_payment", Some("not a payment id".into())));
    }
    let order: Option<(String, i64, String)> = sqlx::query_as(
        r#"SELECT "providerOrderId", "amountMicros", status FROM payment_order
           WHERE "providerPaymentId" = $1 OR ("providerOrderId" = $2 AND $2 IS NOT NULL) LIMIT 1"#,
    )
    .bind(&item.entity_id)
    .bind(item.order_id.as_deref().filter(|o| valid_order_id(o)))
    .fetch_optional(&state.db)
    .await?;
    let Some((order_id, amount, status)) = order else {
        return Ok(Outcome::new("unknown_payment", None));
    };
    if item.amount * MICROS_PER_PAISE != amount {
        return Ok(Outcome::new("amount_mismatch", Some(format!("razorpay {} paise, order {} micros", item.amount, amount))));
    }
    let mut kind = "matched";
    if status != "paid" {
        let rzp = state.razorpay.as_deref().ok_or(AppError::ServiceUnavailable)?;
        payments::settle(state, rzp, &order_id, &item.entity_id).await?;
        kind = "credited_late";
    }
    post_settlement(state, item).await?;
    Ok(Outcome::new(kind, None))
}

/// razorpay_clearing -> bank (amount - fee) and -> gateway_fees (fee).
async fn post_settlement(state: &AppState, item: &RzpReconItem) -> AppResult<()> {
    let gross = item.amount * MICROS_PER_PAISE;
    let fee = item.fee.unwrap_or(0).clamp(0, item.amount) * MICROS_PER_PAISE;
    let mut tx = state.db.begin().await?;
    let (settle_id, fee_id) = (format!("settlement:{}", item.entity_id), format!("gateway_fee:{}", item.entity_id));
    let reference = item.settlement_id.as_deref().or(Some(item.entity_id.as_str()));
    if gross - fee > 0 {
        ledger::post(&mut tx, Transfer { id: &settle_id, debit: BANK_SETTLEMENT, credit: RAZORPAY_CLEARING, amount: gross - fee, code: "settlement", reference }).await?;
    }
    if fee > 0 {
        ledger::post(&mut tx, Transfer { id: &fee_id, debit: GATEWAY_FEES, credit: RAZORPAY_CLEARING, amount: fee, code: "gateway_fee", reference }).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Paid top-ups more than 3 days before `day` that no settlement covered yet.
async fn unsettled(state: &AppState, run_id: &str, day: NaiveDate) -> AppResult<usize> {
    let cutoff = (day - Duration::days(3)).and_hms_opt(0, 0, 0).unwrap_or_default();
    let rows: Vec<(String, String, i64)> = sqlx::query_as(
        r#"SELECT p."providerPaymentId", p."providerOrderId", p."amountMicros" FROM payment_order p
           WHERE p.status = 'paid' AND p."updatedAt" < $1 AND p."providerPaymentId" IS NOT NULL
             AND NOT EXISTS (SELECT 1 FROM ledger_transfer t WHERE t.id IN
                   ('settlement:' || p."providerPaymentId", 'gateway_fee:' || p."providerPaymentId"))"#,
    )
    .bind(cutoff)
    .fetch_all(&state.db)
    .await?;
    for (payment_id, order_id, amount) in &rows {
        sqlx::query(
            r#"INSERT INTO recon_item (id, "runId", "providerPaymentId", "providerOrderId", "amountMicros", outcome)
               VALUES ($1, $2, $3, $4, $5, 'unsettled')"#,
        )
        .bind(helpers::cuid()).bind(run_id).bind(payment_id).bind(order_id).bind(amount)
        .execute(&state.db)
        .await?;
    }
    Ok(rows.len())
}

async fn record(state: &AppState, run_id: &str, item: &RzpReconItem, o: &Outcome) -> AppResult<()> {
    sqlx::query(
        r#"INSERT INTO recon_item (id, "runId", "providerPaymentId", "providerOrderId", "settlementId", "amountMicros", "feeMicros", outcome, detail)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)"#,
    )
    .bind(helpers::cuid())
    .bind(run_id)
    .bind(&item.entity_id)
    .bind(&item.order_id)
    .bind(&item.settlement_id)
    .bind(item.amount * MICROS_PER_PAISE)
    .bind(item.fee.unwrap_or(0) * MICROS_PER_PAISE)
    .bind(o.kind)
    .bind(&o.detail)
    .execute(&state.db)
    .await?;
    Ok(())
}

async fn finish(state: &AppState, run_id: &str, status: &str, counts: (i32, i32), error: Option<&str>) -> AppResult<()> {
    sqlx::query(
        r#"UPDATE recon_run SET status = $2, matched = $3, flagged = $4, error = $5, "finishedAt" = NOW() WHERE id = $1"#,
    )
    .bind(run_id).bind(status).bind(counts.0).bind(counts.1).bind(error)
    .execute(&state.db)
    .await?;
    Ok(())
}
