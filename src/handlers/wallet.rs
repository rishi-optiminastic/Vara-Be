use axum::{extract::State, http::StatusCode, Json};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::deposit::DepositInput,
    entities::{Deposit, Wallet, WalletTransaction},
    enums::{Chain, DepositNetwork, DepositStatus, WalletTxStatus, WalletTxType},
    error::{AppError, AppResult},
    helpers::{self, sepolia, wallet as wallet_helpers, wallet_escrow},
    state::AppState,
};

pub async fn get(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    // Self-heal any reservation drift (e.g. campaigns created before escrow
    // shipped, or partial spend without matching wallet update) before the
    // FE renders. Cheap: one transaction touching one wallet + its campaigns.
    wallet_escrow::reconcile_advertiser_reservations(&state.db, &ctx.advertiser.id).await?;

    let data = wallet_helpers::load_page_data(&state, &ctx.advertiser.id).await?;
    Ok(Json(json!({ "wallet": data.wallet, "transactions": data.transactions })))
}

pub async fn create_deposit(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<DepositInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;

    let receiver = state.config.wallet_deposit_receiver_sepolia.clone().ok_or_else(|| {
        AppError::Internal(
            "Server is not configured to accept deposits. Set WALLET_DEPOSIT_RECEIVER_SEPOLIA."
                .into(),
        )
    })?;

    let existing: Option<String> =
        sqlx::query_scalar(r#"SELECT id FROM deposit WHERE "txHash" = $1"#)
            .bind(&input.tx_hash)
            .fetch_optional(&state.db)
            .await?;
    if existing.is_some() {
        return Err(AppError::Conflict("This transaction has already been credited".into()));
    }

    let verified = sepolia::verify_usdc_transfer(&state, &input.tx_hash, &receiver).await?;
    let wallet = wallet_helpers::get_or_create(&state, &ctx.advertiser.id).await?;

    let mut tx = state.db.begin().await?;
    let deposit = sqlx::query_as::<_, Deposit>(
        r#"INSERT INTO deposit (id, "walletId", chain, network, "txHash", "fromAddress", "toAddress",
            "amountUsdcCents", status, "blockNumber", "confirmedAt", "createdAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, NOW(), NOW()) RETURNING *"#,
    )
    .bind(helpers::cuid())
    .bind(&wallet.id)
    .bind(Chain::Ethereum)
    .bind(DepositNetwork::Sepolia)
    .bind(&input.tx_hash)
    .bind(&verified.from_address)
    .bind(&verified.to_address)
    .bind(verified.amount_usdc_cents)
    .bind(DepositStatus::Confirmed)
    .bind(verified.block_number)
    .fetch_one(&mut *tx)
    .await?;

    let short_from = format!(
        "Sepolia · {}…{}",
        &verified.from_address.get(..6).unwrap_or(""),
        &verified.from_address.get(verified.from_address.len().saturating_sub(4)..).unwrap_or(""),
    );
    let wallet_tx = sqlx::query_as::<_, WalletTransaction>(
        r#"INSERT INTO wallet_transaction (id, "walletId", "type", status, "amountUsdcCents",
            description, source, "txHash", "depositId", "occurredAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NOW()) RETURNING *"#,
    )
    .bind(helpers::cuid())
    .bind(&wallet.id)
    .bind(WalletTxType::Deposit)
    .bind(WalletTxStatus::Completed)
    .bind(verified.amount_usdc_cents)
    .bind("USDC deposit")
    .bind(short_from)
    .bind(&input.tx_hash)
    .bind(&deposit.id)
    .fetch_one(&mut *tx)
    .await?;

    let updated = sqlx::query_as::<_, Wallet>(
        r#"UPDATE wallet SET
            "balanceUsdcCents" = "balanceUsdcCents" + $2,
            "totalDepositedUsdcCents" = "totalDepositedUsdcCents" + $2,
            "updatedAt" = NOW()
           WHERE id = $1 RETURNING *"#,
    )
    .bind(&wallet.id)
    .bind(verified.amount_usdc_cents)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "deposit": deposit, "walletTx": wallet_tx, "wallet": updated })),
    ))
}
