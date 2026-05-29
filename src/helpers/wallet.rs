use crate::{
    entities::{Wallet, WalletPageData, WalletTransaction},
    error::AppResult,
    helpers::{self, wallet_escrow},
    state::AppState,
};

pub async fn get_or_create(state: &AppState, advertiser_id: &str) -> AppResult<Wallet> {
    if let Some(existing) =
        sqlx::query_as::<_, Wallet>(r#"SELECT * FROM wallet WHERE "advertiserId" = $1"#)
            .bind(advertiser_id)
            .fetch_optional(&state.db)
            .await?
    {
        return Ok(existing);
    }
    let id = helpers::cuid();
    let row = sqlx::query_as::<_, Wallet>(
        r#"INSERT INTO wallet (id, "advertiserId", "createdAt", "updatedAt")
           VALUES ($1, $2, NOW(), NOW()) RETURNING *"#,
    )
    .bind(&id)
    .bind(advertiser_id)
    .fetch_one(&state.db)
    .await?;
    Ok(row)
}

pub async fn load_page_data(state: &AppState, advertiser_id: &str) -> AppResult<WalletPageData> {
    // Snap reservation state to truth before reading so the FE never renders
    // stale escrow numbers (e.g. campaigns activated before escrow shipped).
    wallet_escrow::reconcile_advertiser_reservations(&state.db, advertiser_id).await?;

    let wallet = get_or_create(state, advertiser_id).await?;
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
