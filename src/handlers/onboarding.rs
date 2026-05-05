use axum::{extract::State, Json};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::onboarding::AdvertiserOnboardingInput,
    entities::Advertiser,
    error::AppResult,
    state::AppState,
};

pub async fn submit(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<AdvertiserOnboardingInput>,
) -> AppResult<Json<Value>> {
    input.validate()?;

    // Combine token + nft + treasury + campaign wallets into the contractAddrs
    // column the schema currently exposes. (The richer Prisma fields the TS
    // route references — onboardedAt, businessType, etc. — don't exist in the
    // applied DB schema.)
    let mut combined: Vec<String> = Vec::new();
    combined.extend(input.token_contracts.iter().filter(|s| !s.is_empty()).cloned());
    combined.extend(input.nft_contracts.iter().filter(|s| !s.is_empty()).cloned());
    combined.extend(input.treasury_wallets.iter().filter(|s| !s.is_empty()).cloned());
    combined.extend(input.campaign_wallets.iter().filter(|s| !s.is_empty()).cloned());

    let primary_chain = input
        .supported_chains
        .first()
        .copied()
        .unwrap_or(ctx.advertiser.chain);

    let advertiser = sqlx::query_as::<_, Advertiser>(
        r#"UPDATE advertiser SET
            "projectName" = $2,
            "websiteUrl" = $3,
            chain = $4,
            "contractAddrs" = $5,
            "updatedAt" = NOW()
           WHERE id = $1 RETURNING *"#,
    )
    .bind(&ctx.advertiser.id)
    .bind(&input.project_name)
    .bind(&input.website_url)
    .bind(primary_chain)
    .bind(&combined)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(json!({ "advertiser": advertiser })))
}
