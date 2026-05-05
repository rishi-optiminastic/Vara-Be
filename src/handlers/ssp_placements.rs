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
    helpers,
    state::AppState,
};

pub async fn list(
    State(state): State<AppState>,
    ctx: PublisherCtx,
) -> AppResult<Json<Value>> {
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
        r#"INSERT INTO placement (id, "publisherId", name, format, chains, status, width, height,
            "floorPriceUsdcCents", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, 'LIVE', $6, $7, $8, NOW(), NOW()) RETURNING *"#,
    )
    .bind(helpers::cuid())
    .bind(&ctx.publisher.id)
    .bind(&input.name)
    .bind(input.format)
    .bind(&input.chains)
    .bind(input.width)
    .bind(input.height)
    .bind(input.floor_price_usdc_cents)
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
