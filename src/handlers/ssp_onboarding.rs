use axum::{extract::State, Json};
use serde_json::{json, Value};

use crate::{
    auth::PublisherCtx,
    dto::onboarding::SspOnboardingInput,
    entities::{Publisher, PublisherWallet},
    error::AppResult,
    helpers::publisher_wallet,
    state::AppState,
};

pub async fn submit(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Json(input): Json<SspOnboardingInput>,
) -> AppResult<Json<Value>> {
    input.validate()?;

    let publisher = sqlx::query_as::<_, Publisher>(
        r#"UPDATE publisher SET
            "siteName"   = $2,
            "primaryUrl" = $3,
            category     = $4,
            "updatedAt"  = NOW()
           WHERE id = $1
           RETURNING *"#,
    )
    .bind(&ctx.publisher.id)
    .bind(input.site_name.trim())
    .bind(input.primary_url.trim())
    .bind(input.inventory_category)
    .fetch_one(&state.db)
    .await?;

    let wallet = publisher_wallet::get_or_create(&state, &publisher.id).await?;
    let wallet = sqlx::query_as::<_, PublisherWallet>(
        r#"UPDATE publisher_wallet SET
            "payoutAddress" = $2,
            "payoutChain"   = $3,
            "updatedAt"     = NOW()
           WHERE id = $1
           RETURNING *"#,
    )
    .bind(&wallet.id)
    .bind(input.payout_wallet_address.trim())
    .bind(input.payout_chain)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(json!({ "publisher": publisher, "wallet": wallet })))
}
