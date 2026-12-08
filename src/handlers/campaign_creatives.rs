//! GET/PUT of the existing creatives a campaign reuses.

use axum::{
    extract::{Path, State},
    Json,
};
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::campaign_creative::CreativeSelection,
    error::{AppError, AppResult},
    helpers::campaign_creatives,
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

pub async fn get(State(state): State<AppState>, ctx: AdvertiserCtx, Path(id): Path<String>) -> AppResult<Json<Value>> {
    owns_campaign(&state, &id, &ctx.advertiser.id).await?;
    Ok(Json(json!({ "creativeIds": campaign_creatives::linked_ids(&state.db, &id).await? })))
}

pub async fn put(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(sel): Json<CreativeSelection>,
) -> AppResult<Json<Value>> {
    owns_campaign(&state, &id, &ctx.advertiser.id).await?;
    let mut tx = state.db.begin().await?;
    let saved = campaign_creatives::replace(&mut tx, &ctx.advertiser.id, (&id, &sel.creative_ids)).await?;
    tx.commit().await?;
    Ok(Json(json!({ "creativeIds": saved })))
}
