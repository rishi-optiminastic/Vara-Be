use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{NaiveDate, Utc};
use serde_json::{json, Value};
use sqlx::Row;

use crate::{
    auth::{PublisherCtx, SessionCtx},
    dto::payout::{ConfirmPayoutInput, CreditEarningInput, PayoutAddressInput, WithdrawInput},
    entities::{Payout, PublisherStatement, PublisherWallet},
    enums::{DepositNetwork, EarningStatus, PayoutStatus, StatementStatus},
    error::{AppError, AppResult},
    helpers::{
        self,
        publisher_wallet::{get_or_create, PAYOUT_NETWORK_FEE_USDC_CENTS},
    },
    state::AppState,
};

pub async fn withdraw(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Json(input): Json<WithdrawInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;
    let wallet = get_or_create(&state, &ctx.publisher.id).await?;

    if input.amount_usdc_cents <= PAYOUT_NETWORK_FEE_USDC_CENTS {
        return Err(AppError::Validation("Amount must exceed network fee".into()));
    }
    if input.amount_usdc_cents > wallet.available_usdc_cents {
        return Err(AppError::Validation("Insufficient balance".into()));
    }

    let mut tx = state.db.begin().await?;
    let fresh = sqlx::query_as::<_, PublisherWallet>(
        r#"SELECT * FROM publisher_wallet WHERE id = $1 FOR UPDATE"#,
    )
    .bind(&wallet.id)
    .fetch_one(&mut *tx)
    .await?;
    if input.amount_usdc_cents > fresh.available_usdc_cents {
        return Err(AppError::Validation("Insufficient balance".into()));
    }

    let payout = sqlx::query_as::<_, Payout>(
        r#"INSERT INTO payout (id, "publisherWalletId", chain, network, "amountUsdcCents",
            "feeUsdcCents", "toAddress", status, "initiatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NOW()) RETURNING *"#,
    )
    .bind(helpers::cuid())
    .bind(&wallet.id)
    .bind(input.chain)
    .bind(DepositNetwork::Sepolia)
    .bind(input.amount_usdc_cents)
    .bind(PAYOUT_NETWORK_FEE_USDC_CENTS)
    .bind(&input.to_address)
    .bind(PayoutStatus::Submitted)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        r#"UPDATE publisher_wallet SET
            "availableUsdcCents" = "availableUsdcCents" - $2,
            "lifetimePaidUsdcCents" = "lifetimePaidUsdcCents" + $2,
            "updatedAt" = NOW()
           WHERE id = $1"#,
    )
    .bind(&wallet.id)
    .bind(input.amount_usdc_cents)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "payout": payout }))))
}

pub async fn update_address(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Json(input): Json<PayoutAddressInput>,
) -> AppResult<Json<Value>> {
    input.validate()?;
    let existing = get_or_create(&state, &ctx.publisher.id).await?;
    let wallet = sqlx::query_as::<_, PublisherWallet>(
        r#"UPDATE publisher_wallet SET
            "payoutAddress" = $2,
            "payoutChain" = $3,
            "updatedAt" = NOW()
           WHERE id = $1 RETURNING *"#,
    )
    .bind(&existing.id)
    .bind(&input.payout_address)
    .bind(input.payout_chain)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(json!({ "wallet": wallet })))
}

/// Confirms a SUBMITTED payout by recording the on-chain tx hash and moving
/// it to CONFIRMED. Called by an admin tool or future indexer.
pub async fn confirm(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Path(id): Path<String>,
    Json(input): Json<ConfirmPayoutInput>,
) -> AppResult<Json<Value>> {
    input.validate()?;
    let wallet = get_or_create(&state, &ctx.publisher.id).await?;
    let payout = sqlx::query_as::<_, Payout>(
        r#"UPDATE payout SET
            status      = $3,
            "txHash"    = $4,
            "settledAt" = NOW()
           WHERE id = $1 AND "publisherWalletId" = $2 AND status = $5
           RETURNING *"#,
    )
    .bind(&id)
    .bind(&wallet.id)
    .bind(PayoutStatus::Confirmed)
    .bind(input.tx_hash.trim())
    .bind(PayoutStatus::Submitted)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok(Json(json!({ "payout": payout })))
}

/// Closes the books for the current period: rolls every unassigned PENDING
/// or CLEARED earning into a new FINALIZED statement, marks the earnings
/// CLEARED + linked, and moves the net amount from `pendingUsdcCents` into
/// `availableUsdcCents` so the publisher can withdraw it.
pub async fn finalize_statement(
    State(state): State<AppState>,
    ctx: PublisherCtx,
) -> AppResult<Json<Value>> {
    let wallet = get_or_create(&state, &ctx.publisher.id).await?;
    let today = Utc::now().date_naive();

    let mut tx = state.db.begin().await?;
    let agg = sqlx::query(
        r#"SELECT
             COALESCE(MIN(date), $2)::date  AS period_start,
             COALESCE(MAX(date), $2)::date  AS period_end,
             COALESCE(SUM(impressions), 0)::int     AS impressions,
             COALESCE(SUM(clicks), 0)::int          AS clicks,
             COALESCE(SUM("grossUsdcCents"), 0)::int AS gross,
             COALESCE(SUM("feeUsdcCents"), 0)::int   AS fee,
             COALESCE(SUM("netUsdcCents"), 0)::int   AS net,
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
    let gross: i32 = agg.try_get("gross").unwrap_or(0);
    let fee: i32 = agg.try_get("fee").unwrap_or(0);
    let net: i32 = agg.try_get("net").unwrap_or(0);

    let statement = sqlx::query_as::<_, PublisherStatement>(
        r#"INSERT INTO publisher_statement (
            id, "publisherWalletId", "periodStart", "periodEnd",
            impressions, clicks, "grossUsdcCents", "feeUsdcCents", "netUsdcCents",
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
            "availableUsdcCents"      = "availableUsdcCents" + $2,
            "pendingUsdcCents"        = GREATEST("pendingUsdcCents" - $3, 0),
            "lifetimeEarnedUsdcCents" = "lifetimeEarnedUsdcCents" + $2,
            "updatedAt"               = NOW()
           WHERE id = $1"#,
    )
    .bind(&wallet.id)
    .bind(net)
    .bind(gross)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(Json(json!({ "statement": statement })))
}

/// Credits a publisher's wallet with synthetic earnings. Used until RTB →
/// earnings is wired up. Any authenticated user can call this; tighten with
/// an admin role before prod.
///
/// Net = gross * revShareBps / 10000.
pub async fn credit_earning(
    State(state): State<AppState>,
    _session: SessionCtx,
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

    let net = (i64::from(input.gross_usdc_cents) * i64::from(wallet.rev_share_bps) / 10_000) as i32;
    let fee = input.gross_usdc_cents - net;
    let today = Utc::now().date_naive();
    let impressions = i32::try_from(input.impressions).unwrap_or(i32::MAX);
    let clicks = i32::try_from(input.clicks).unwrap_or(i32::MAX);

    let mut tx = state.db.begin().await?;
    let row = sqlx::query(
        r#"INSERT INTO publisher_earning (
            id, "publisherWalletId", "placementId", date, impressions, clicks,
            "grossUsdcCents", "feeUsdcCents", "netUsdcCents", status, "createdAt"
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, NOW())
        RETURNING id"#,
    )
    .bind(helpers::cuid())
    .bind(&wallet.id)
    .bind(&input.placement_id)
    .bind(today)
    .bind(impressions)
    .bind(clicks)
    .bind(input.gross_usdc_cents)
    .bind(fee)
    .bind(net)
    .bind(EarningStatus::Pending)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        r#"UPDATE publisher_wallet SET
            "pendingUsdcCents" = "pendingUsdcCents" + $2,
            "updatedAt"        = NOW()
           WHERE id = $1"#,
    )
    .bind(&wallet.id)
    .bind(input.gross_usdc_cents)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    let id: String = row.get("id");
    Ok((StatusCode::CREATED, Json(json!({ "earningId": id, "netUsdcCents": net }))))
}
