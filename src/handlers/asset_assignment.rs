//! GET/PUT of the library assets assigned to a campaign or an ad group.

use axum::{
    extract::{Path, State},
    Json,
};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::asset_assignment::AssetSelection,
    error::{AppError, AppResult},
    helpers::asset_assignment::{self, Target},
    state::AppState,
};

async fn owns_campaign(state: &AppState, id: &str, advertiser_id: &str) -> AppResult<()> {
    let found: Option<String> =
        sqlx::query_scalar(r#"SELECT id FROM campaign WHERE id = $1 AND "advertiserId" = $2"#)
            .bind(id)
            .bind(advertiser_id)
            .fetch_optional(&state.db)
            .await?;
    found.map(|_| ()).ok_or(AppError::NotFound)
}

async fn owns_ad_group(state: &AppState, id: &str, advertiser_id: &str) -> AppResult<()> {
    let found: Option<String> = sqlx::query_scalar(
        r#"SELECT g.id FROM ad_group g JOIN campaign c ON c.id = g."campaignId"
           WHERE g.id = $1 AND c."advertiserId" = $2"#,
    )
    .bind(id)
    .bind(advertiser_id)
    .fetch_optional(&state.db)
    .await?;
    found.map(|_| ()).ok_or(AppError::NotFound)
}

async fn put(state: &AppState, advertiser_id: &str, target: Target<'_>, sel: &AssetSelection) -> AppResult<Json<Value>> {
    let mut tx = state.db.begin().await?;
    let saved = asset_assignment::replace(&mut tx, advertiser_id, (target, sel)).await?;
    tx.commit().await?;
    Ok(Json(json!({ "assets": saved })))
}

pub async fn get_campaign(State(state): State<AppState>, ctx: AdvertiserCtx, Path(id): Path<String>) -> AppResult<Json<Value>> {
    owns_campaign(&state, &id, &ctx.advertiser.id).await?;
    Ok(Json(json!({ "assets": asset_assignment::load(&state.db, Target::Campaign(&id)).await? })))
}

pub async fn put_campaign(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(sel): Json<AssetSelection>,
) -> AppResult<Json<Value>> {
    owns_campaign(&state, &id, &ctx.advertiser.id).await?;
    put(&state, &ctx.advertiser.id, Target::Campaign(&id), &sel).await
}

pub async fn get_ad_group(State(state): State<AppState>, ctx: AdvertiserCtx, Path(id): Path<String>) -> AppResult<Json<Value>> {
    owns_ad_group(&state, &id, &ctx.advertiser.id).await?;
    Ok(Json(json!({ "assets": asset_assignment::load(&state.db, Target::AdGroup(&id)).await? })))
}

pub async fn put_ad_group(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(sel): Json<AssetSelection>,
) -> AppResult<Json<Value>> {
    owns_ad_group(&state, &id, &ctx.advertiser.id).await?;
    put(&state, &ctx.advertiser.id, Target::AdGroup(&id), &sel).await
}
