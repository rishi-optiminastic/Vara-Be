use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::creative::CreateCreativeInput,
    entities::Creative,
    error::{AppError, AppResult},
    helpers::{self, creatives::format_dims},
    state::AppState,
};

pub async fn create(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<CreateCreativeInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;
    let owns: Option<String> = sqlx::query_scalar(
        r#"SELECT id FROM campaign WHERE id = $1 AND "advertiserId" = $2"#,
    )
    .bind(&input.campaign_id)
    .bind(&ctx.advertiser.id)
    .fetch_optional(&state.db)
    .await?;
    if owns.is_none() {
        return Err(AppError::NotFound);
    }
    let dims = format_dims(input.format);
    let creative = sqlx::query_as::<_, Creative>(
        r#"INSERT INTO creative (id, "campaignId", name, format, width, height, "assetUrl", "clickUrl", "walletConnectCta", "createdAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NOW()) RETURNING *"#,
    )
    .bind(helpers::cuid())
    .bind(&input.campaign_id)
    .bind(&input.name)
    .bind(input.format)
    .bind(dims.width)
    .bind(dims.height)
    .bind(&input.asset_url)
    .bind(&input.click_url)
    .bind(input.wallet_connect_cta)
    .fetch_one(&state.db)
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "creative": creative }))))
}

pub async fn delete(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let owned: Option<String> = sqlx::query_scalar(
        r#"SELECT cr.id FROM creative cr
           JOIN campaign c ON c.id = cr."campaignId"
           WHERE cr.id = $1 AND c."advertiserId" = $2"#,
    )
    .bind(&id)
    .bind(&ctx.advertiser.id)
    .fetch_optional(&state.db)
    .await?;
    if owned.is_none() {
        return Err(AppError::NotFound);
    }
    sqlx::query("DELETE FROM creative WHERE id = $1")
        .bind(&id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}
