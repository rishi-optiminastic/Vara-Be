use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::creative::{CreateCreativeInput, SetAdGroupInput},
    error::{AppError, AppResult},
    helpers::creative_insert,
    state::AppState,
};

pub async fn create(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<CreateCreativeInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;
    let owns: Option<String> =
        sqlx::query_scalar(r#"SELECT id FROM campaign WHERE id = $1 AND "advertiserId" = $2"#)
            .bind(&input.campaign_id)
            .bind(&ctx.advertiser.id)
            .fetch_optional(&state.db)
            .await?;
    if owns.is_none() {
        return Err(AppError::NotFound);
    }
    let new = creative_insert::NewCreative {
        campaign_id: &input.campaign_id,
        ad_group_id: input.ad_group_id.as_deref().filter(|s| !s.is_empty()),
        name: &input.name,
        format: input.format,
        click_url: &input.click_url,
    };
    let mut conn = state.db.acquire().await?;
    let creative = creative_insert::insert(&mut conn, &ctx.advertiser.id, (new, &input.content)).await?;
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
    sqlx::query("DELETE FROM creative WHERE id = $1").bind(&id).execute(&state.db).await?;
    Ok(Json(json!({ "ok": true })))
}

/// `PUT /api/creatives/:id/ad-group`: move the ad into one ad group of its campaign,
/// or back to campaign-wide with `null` (audit #23).
pub async fn set_ad_group(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(input): Json<SetAdGroupInput>,
) -> AppResult<Json<Value>> {
    let mut conn = state.db.acquire().await?;
    let campaign_id: Option<String> = sqlx::query_scalar(
        r#"SELECT cr."campaignId" FROM creative cr
           JOIN campaign c ON c.id = cr."campaignId"
           WHERE cr.id = $1 AND c."advertiserId" = $2"#,
    )
    .bind(&id)
    .bind(&ctx.advertiser.id)
    .fetch_optional(&mut *conn)
    .await?;
    let campaign_id = campaign_id.ok_or(AppError::NotFound)?;
    let target = input.target();
    if let Some(group) = target {
        creative_insert::ensure_ad_group_in_campaign(&mut conn, group, &campaign_id).await?;
    }
    sqlx::query(r#"UPDATE creative SET "adGroupId" = $2 WHERE id = $1"#)
        .bind(&id)
        .bind(target)
        .execute(&mut *conn)
        .await?;
    Ok(Json(json!({ "adGroupId": target })))
}
