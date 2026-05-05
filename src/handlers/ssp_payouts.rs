use axum::{extract::State, http::StatusCode, Json};
use serde_json::{json, Value};

use crate::{
    auth::PublisherCtx,
    dto::payout::{PayoutAddressInput, WithdrawInput},
    entities::{Payout, PublisherWallet},
    enums::{DepositNetwork, PayoutStatus},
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
