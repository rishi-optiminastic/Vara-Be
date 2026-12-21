use crate::{
    entities::{Wallet, WalletPageData, WalletTransaction},
    error::AppResult,
    helpers::{self, wallet_escrow},
    state::AppState,
};

/// The user's INR wallet, shared by all their advertising accounts.
pub async fn get_or_create(state: &AppState, user_id: &str) -> AppResult<Wallet> {
    sqlx::query(
        r#"INSERT INTO wallet (id, "userId", currency, "createdAt", "updatedAt")
           VALUES ($1, $2, 'INR', NOW(), NOW()) ON CONFLICT ("userId", currency) DO NOTHING"#,
    )
    .bind(helpers::cuid())
    .bind(user_id)
    .execute(&state.db)
    .await?;
    let row = sqlx::query_as::<_, Wallet>(r#"SELECT * FROM wallet WHERE "userId" = $1 AND currency = 'INR'"#)
        .bind(user_id)
        .fetch_one(&state.db)
        .await?;
    Ok(row)
}

pub async fn load_page_data(state: &AppState, user_id: &str) -> AppResult<WalletPageData> {
    // Snap reservation state to truth before reading so the FE never renders
    // stale escrow numbers (e.g. campaigns activated before escrow shipped).
    wallet_escrow::reconcile_user_reservations(&state.db, user_id).await?;

    let wallet = get_or_create(state, user_id).await?;
    let transactions = sqlx::query_as::<_, WalletTransaction>(
        r#"SELECT * FROM wallet_transaction
           WHERE "walletId" = $1
           ORDER BY "occurredAt" DESC LIMIT 25"#,
    )
    .bind(&wallet.id)
    .fetch_all(&state.db)
    .await?;
    Ok(WalletPageData { wallet, transactions })
}
