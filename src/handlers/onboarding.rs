use axum::{extract::State, Json};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::onboarding::{non_blank, AdvertiserOnboardingInput},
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

    let advertiser = sqlx::query_as::<_, Advertiser>(
        r#"UPDATE advertiser SET
            "projectName" = $2,
            "websiteUrl" = $3,
            "contactEmail" = $4,
            "telegramHandle" = $5,
            "discordHandle" = $6,
            "businessType" = $7,
            "onboardedAt" = COALESCE("onboardedAt", NOW()),
            "updatedAt" = NOW()
           WHERE id = $1 RETURNING *"#,
    )
    .bind(&ctx.advertiser.id)
    .bind(input.project_name.trim())
    .bind(non_blank(&input.website_url))
    .bind(non_blank(&input.contact_email))
    .bind(non_blank(&input.telegram_handle))
    .bind(non_blank(&input.discord_handle))
    .bind(non_blank(&input.business_type))
    .fetch_one(&state.db)
    .await?;

    Ok(Json(json!({ "advertiser": advertiser })))
}
