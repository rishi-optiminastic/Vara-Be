//! Saved targeting audiences, scoped to the signed-in advertiser.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::NaiveDateTime;
use serde::Serialize;
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::audience::CreateAudienceInput,
    error::{AppError, AppResult},
    helpers,
    state::AppState,
};

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct AudienceRow {
    pub id: String,
    pub name: String,
    pub rules: Value,
    #[serde(rename = "createdAt")]
    #[sqlx(rename = "createdAt")]
    pub created_at: NaiveDateTime,
}

pub async fn list(State(state): State<AppState>, ctx: AdvertiserCtx) -> AppResult<Json<Value>> {
    let rows = sqlx::query_as::<_, AudienceRow>(
        r#"SELECT id, name, rules, "createdAt" FROM audience
           WHERE "advertiserId" = $1 ORDER BY "createdAt" DESC LIMIT 200"#,
    )
    .bind(&ctx.advertiser.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "audiences": rows })))
}

pub async fn create(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<CreateAudienceInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;
    let rules = serde_json::to_value(&input.rules).map_err(|e| AppError::Validation(e.to_string()))?;
    let row = sqlx::query_as::<_, AudienceRow>(
        r#"INSERT INTO audience (id, "advertiserId", name, rules, "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, NOW(), NOW())
           RETURNING id, name, rules, "createdAt""#,
    )
    .bind(helpers::cuid())
    .bind(&ctx.advertiser.id)
    .bind(input.name.trim())
    .bind(rules)
    .fetch_one(&state.db)
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "audience": row }))))
}

pub async fn update(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
    Json(input): Json<CreateAudienceInput>,
) -> AppResult<Json<Value>> {
    input.validate()?;
    let rules = serde_json::to_value(&input.rules).map_err(|e| AppError::Validation(e.to_string()))?;
    let row = sqlx::query_as::<_, AudienceRow>(
        r#"UPDATE audience SET name = $3, rules = $4, "updatedAt" = NOW()
           WHERE id = $1 AND "advertiserId" = $2
           RETURNING id, name, rules, "createdAt""#,
    )
    .bind(&id)
    .bind(&ctx.advertiser.id)
    .bind(input.name.trim())
    .bind(rules)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok(Json(json!({ "audience": row })))
}

pub async fn delete(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let done = sqlx::query(r#"DELETE FROM audience WHERE id = $1 AND "advertiserId" = $2"#)
        .bind(&id)
        .bind(&ctx.advertiser.id)
        .execute(&state.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(Json(json!({ "ok": true })))
}
