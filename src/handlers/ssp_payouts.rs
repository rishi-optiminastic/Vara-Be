use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{NaiveDate, Utc};
use serde_json::{json, Value};
use sqlx::Row;

use crate::{
    auth::{AdminCtx, InternalCaller, PublisherCtx},
    dto::payout::{ConfirmPayoutInput, CreditEarningInput, FinalizeStatementInput, WithdrawInput},
    entities::{Payout, PublisherStatement, PublisherWallet},
    enums::{EarningStatus, PayoutStatus, StatementStatus},
    error::{AppError, AppResult},
    helpers::{self, money::inr_to_micros, publisher_wallet::get_or_create},
    ledger,
    state::AppState,
};

pub async fn withdraw(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Json(input): Json<WithdrawInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;
    let amount_micros = inr_to_micros(input.amount_inr);
    let wallet = get_or_create(&state, &ctx.publisher.id).await?;

    if amount_micros > wallet.available_micros {
        return Err(AppError::Validation("Insufficient balance".into()));
    }

    let mut tx = state.db.begin().await?;
    let fresh = sqlx::query_as::<_, PublisherWallet>(
        r#"SELECT * FROM publisher_wallet WHERE id = $1 FOR UPDATE"#,
    )
    .bind(&wallet.id)
    .fetch_one(&mut *tx)
    .await?;
    if amount_micros > fresh.available_micros {
        return Err(AppError::Validation("Insufficient balance".into()));
    }

    // Bank / UPI payouts are queued as PENDING; the transfer reference is
    // recorded when the payout is confirmed.
    let payout = sqlx::query_as::<_, Payout>(
        r#"INSERT INTO payout (id, "publisherWalletId", "amountMicros", "feeMicros", status,
            "initiatedAt")
           VALUES ($1, $2, $3, 0, $4, NOW()) RETURNING *"#,
    )
    .bind(helpers::cuid())
    .bind(&wallet.id)
    .bind(amount_micros)
    .bind(PayoutStatus::Pending)
    .fetch_one(&mut *tx)
    .await?;
    // Ledger: available -> payout clearing. The no-negative rule is a second
    // guard against withdrawing more than is available.
    ledger::publisher::payout(&mut tx, &ctx.publisher.id, &payout.id, amount_micros).await?;

    sqlx::query(
        r#"UPDATE publisher_wallet SET
            "availableMicros" = "availableMicros" - $2,
            "lifetimePaidMicros" = "lifetimePaidMicros" + $2,
            "updatedAt" = NOW()
           WHERE id = $1"#,
    )
    .bind(&wallet.id)
    .bind(amount_micros)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "payout": payout }))))
}

/// Confirms a PENDING or SUBMITTED payout, moving it to CONFIRMED. If the body
/// carries a bank / UPI `reference` it is recorded; otherwise any existing
/// reference is kept. Admin-only (checked in AdminCtx against the DB): called
/// by an operator once the bank / UPI transfer has actually been sent.
pub async fn confirm(
    State(state): State<AppState>,
    admin: AdminCtx,
    Path(id): Path<String>,
    input: Option<Json<ConfirmPayoutInput>>,
) -> AppResult<Json<Value>> {
    let input = input.map(|Json(i)| i).unwrap_or_default();
    input.validate()?;
    let reference =
        input.reference.as_deref().map(str::trim).filter(|r| !r.is_empty()).map(str::to_string);
    let mut tx = state.db.begin().await?;
    let payout = sqlx::query_as::<_, Payout>(
        r#"UPDATE payout SET
            status      = $2,
            reference   = COALESCE($3, reference),
            "settledAt" = NOW()
           WHERE id = $1 AND status IN ($4, $5)
           RETURNING *"#,
    )
    .bind(&id)
    .bind(PayoutStatus::Confirmed)
    .bind(reference)
    .bind(PayoutStatus::Pending)
    .bind(PayoutStatus::Submitted)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| match &e {
        // `payout.reference` is unique: the same bank/UPI reference can't
        // settle two payouts.
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            AppError::Conflict("This payout reference is already recorded".into())
        }
        _ => AppError::from(e),
    })?
    .ok_or(AppError::NotFound)?;
    ledger::publisher::payout_sent(&mut tx, &payout.id, payout.amount_micros).await?;
    tx.commit().await?;
    tracing::info!(admin = %admin.session.user.id, payout = %payout.id, "payout confirmed by admin");
    Ok(Json(json!({ "payout": payout })))
}

/// Closes the books for the current period: rolls every unassigned PENDING
/// or CLEARED earning into a new FINALIZED statement, marks the earnings
/// CLEARED + linked, and moves the net amount from `pendingMicros` into
/// `availableMicros` so the publisher can withdraw it. Admin-only: closing
/// the books makes money withdrawable, so a publisher can't do it themselves.
pub async fn finalize_statement(
    State(state): State<AppState>,
    admin: AdminCtx,
    Json(input): Json<FinalizeStatementInput>,
) -> AppResult<Json<Value>> {
    input.validate()?;
    let publisher_exists: Option<String> =
        sqlx::query_scalar(r#"SELECT id FROM publisher WHERE id = $1"#)
            .bind(input.publisher_id.trim())
            .fetch_optional(&state.db)
            .await?;
    let publisher_id = publisher_exists.ok_or(AppError::NotFound)?;
    let wallet = get_or_create(&state, &publisher_id).await?;
    let today = Utc::now().date_naive();

    let mut tx = state.db.begin().await?;
    let agg = sqlx::query(
        r#"SELECT
             COALESCE(MIN(date), $2)::date  AS period_start,
             COALESCE(MAX(date), $2)::date  AS period_end,
             COALESCE(SUM(impressions), 0)::int     AS impressions,
             COALESCE(SUM(clicks), 0)::int          AS clicks,
             COALESCE(SUM("grossMicros"), 0)::bigint AS gross,
             COALESCE(SUM("feeMicros"), 0)::bigint   AS fee,
             COALESCE(SUM("netMicros"), 0)::bigint   AS net,
             COUNT(*)::int                           AS n
           FROM publisher_earning
           WHERE "publisherWalletId" = $1
             AND "statementId" IS NULL
             AND status IN ($3, $4)"#,
    )
    .bind(&wallet.id)
    .bind(today)
    .bind(EarningStatus::Pending)
    .bind(EarningStatus::Cleared)
    .fetch_one(&mut *tx)
    .await?;

    let n: i32 = agg.try_get("n").unwrap_or(0);
    if n == 0 {
        return Err(AppError::Validation("No earnings to finalize".into()));
    }

    let period_start: NaiveDate = agg.try_get("period_start")?;
    let period_end: NaiveDate = agg.try_get("period_end")?;
    let impressions: i32 = agg.try_get("impressions").unwrap_or(0);
    let clicks: i32 = agg.try_get("clicks").unwrap_or(0);
    let gross: i64 = agg.try_get("gross").unwrap_or(0);
    let fee: i64 = agg.try_get("fee").unwrap_or(0);
    let net: i64 = agg.try_get("net").unwrap_or(0);

    let statement = sqlx::query_as::<_, PublisherStatement>(
        r#"INSERT INTO publisher_statement (
            id, "publisherWalletId", "periodStart", "periodEnd",
            impressions, clicks, "grossMicros", "feeMicros", "netMicros",
            status, "createdAt", "finalizedAt"
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, NOW(), NOW())
        RETURNING *"#,
    )
    .bind(helpers::cuid())
    .bind(&wallet.id)
    .bind(period_start)
    .bind(period_end)
    .bind(impressions)
    .bind(clicks)
    .bind(gross)
    .bind(fee)
    .bind(net)
    .bind(StatementStatus::Finalized)
    .fetch_one(&mut *tx)
    .await?;
    ledger::publisher::statement(&mut tx, &publisher_id, &statement.id, net).await?;

    sqlx::query(
        r#"UPDATE publisher_earning SET
            "statementId" = $2,
            status        = $3
           WHERE "publisherWalletId" = $1 AND "statementId" IS NULL"#,
    )
    .bind(&wallet.id)
    .bind(&statement.id)
    .bind(EarningStatus::Cleared)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        r#"UPDATE publisher_wallet SET
            "availableMicros"      = "availableMicros" + $2,
            "pendingMicros"        = GREATEST("pendingMicros" - $3, 0),
            "lifetimeEarnedMicros" = "lifetimeEarnedMicros" + $2,
            "updatedAt"            = NOW()
           WHERE id = $1"#,
    )
    .bind(&wallet.id)
    .bind(net)
    .bind(gross)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    tracing::info!(admin = %admin.session.user.id, publisher = %publisher_id, "statement finalized by admin");
    Ok(Json(json!({ "statement": statement })))
}

/// Credits a publisher's wallet with earnings. Server-to-server only: requires
/// the INTERNAL_API_TOKEN header (ad server), never a browser session.
///
/// Net = gross * revShareBps / 10000.
pub async fn credit_earning(
    State(state): State<AppState>,
    _caller: InternalCaller,
    Json(input): Json<CreditEarningInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;
    let wallet = sqlx::query_as::<_, PublisherWallet>(
        r#"SELECT * FROM publisher_wallet WHERE "publisherId" = $1"#,
    )
    .bind(&input.publisher_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;

    let gross = inr_to_micros(input.gross_inr);
    let net = gross * i64::from(wallet.rev_share_bps) / 10_000;
    let fee = gross - net;
    let today = Utc::now().date_naive();
    let impressions = i32::try_from(input.impressions).unwrap_or(i32::MAX);
    let clicks = i32::try_from(input.clicks).unwrap_or(i32::MAX);

    let mut tx = state.db.begin().await?;
    let row = sqlx::query(
        r#"INSERT INTO publisher_earning (
            id, "publisherWalletId", "placementId", date, impressions, clicks,
            "grossMicros", "feeMicros", "netMicros", status, "createdAt"
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, NOW())
        RETURNING id"#,
    )
    .bind(helpers::cuid())
    .bind(&wallet.id)
    .bind(&input.placement_id)
    .bind(today)
    .bind(impressions)
    .bind(clicks)
    .bind(gross)
    .bind(fee)
    .bind(net)
    .bind(EarningStatus::Pending)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        r#"UPDATE publisher_wallet SET
            "pendingMicros" = "pendingMicros" + $2,
            "updatedAt"     = NOW()
           WHERE id = $1"#,
    )
    .bind(&wallet.id)
    .bind(gross)
    .execute(&mut *tx)
    .await?;

    let id: String = row.get("id");
    ledger::publisher::legacy_earning(&mut tx, &input.publisher_id, &id, net).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "earningId": id, "netMicros": net }))))
}
