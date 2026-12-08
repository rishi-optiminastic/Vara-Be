use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};

use crate::{
    auth::PublisherCtx,
    dto::placement::{CreatePlacementInput, UpdatePlacementStatusInput},
    entities::Placement,
    error::{AppError, AppResult},
    helpers::{self, money::inr_to_micros},
    state::AppState,
};

pub async fn list(State(state): State<AppState>, ctx: PublisherCtx) -> AppResult<Json<Value>> {
    let placements = sqlx::query_as::<_, Placement>(
        r#"SELECT * FROM placement WHERE "publisherId" = $1 ORDER BY "createdAt" DESC"#,
    )
    .bind(&ctx.publisher.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "placements": placements })))
}

pub async fn create(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Json(input): Json<CreatePlacementInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;
    let placement = sqlx::query_as::<_, Placement>(
        r#"INSERT INTO placement (id, "publisherId", name, format, status, width, height,
            "floorCpmMicros", style, "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, 'LIVE', $5, $6, $7, $8::jsonb, NOW(), NOW()) RETURNING *"#,
    )
    .bind(helpers::cuid())
    .bind(&ctx.publisher.id)
    .bind(&input.name)
    .bind(input.format)
    .bind(input.width)
    .bind(input.height)
    .bind(inr_to_micros(input.floor_cpm_inr))
    .bind(input.style.as_ref().map(|st| serde_json::to_string(st).unwrap_or_default()))
    .fetch_one(&state.db)
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "placement": placement }))))
}

pub async fn update_status(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Path(id): Path<String>,
    Json(input): Json<UpdatePlacementStatusInput>,
) -> AppResult<Json<Value>> {
    let result = sqlx::query(
        r#"UPDATE placement SET status = $3, "updatedAt" = NOW()
           WHERE id = $1 AND "publisherId" = $2"#,
    )
    .bind(&id)
    .bind(&ctx.publisher.id)
    .bind(input.status)
    .execute(&state.db)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let result = sqlx::query(r#"DELETE FROM placement WHERE id = $1 AND "publisherId" = $2"#)
        .bind(&id)
        .bind(&ctx.publisher.id)
        .execute(&state.db)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(Json(json!({ "ok": true })))
}

/// GET /api/ssp/placements/:id/code: the snippet to paste where this ad should show.
pub async fn code(
    State(state): State<AppState>,
    ctx: PublisherCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let p = sqlx::query_as::<_, Placement>(r#"SELECT * FROM placement WHERE id = $1 AND "publisherId" = $2"#)
        .bind(&id)
        .bind(&ctx.publisher.id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let unit = helpers::ad_code::UnitCode { id: &p.id, name: &p.name, format: p.format, size: p.width.zip(p.height) };
    Ok(Json(json!({ "name": p.name, "snippet": helpers::ad_code::unit_snippet(&state.ad_tag_url, &ctx.publisher.id, &unit) })))
}
