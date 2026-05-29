//! Asset CRUD for the multi-format ads pipeline. Assets are advertiser-scoped
//! reusable primitives — uploads and text snippets the wizard composes into
//! Ads. The v1 flow accepts already-hosted URLs (`fileUrl`) instead of a
//! presigned upload to ship without an S3 dependency; presigning lives in
//! `presign_upload` as a stub the FE can call once a bucket is wired up.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    auth::AdvertiserCtx,
    dto::asset::{CreateFileAssetInput, CreateTextAssetInput, PresignUploadInput},
    entities::Asset,
    enums::{AssetStatus, AssetType},
    error::{AppError, AppResult},
    helpers,
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    #[serde(default, rename = "type")]
    pub r#type: Option<AssetType>,
    #[serde(default)]
    pub status: Option<AssetStatus>,
    #[serde(default)]
    pub limit: Option<i64>,
}

pub async fn list(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Value>> {
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let rows = sqlx::query_as::<_, Asset>(
        r#"SELECT * FROM asset
           WHERE "advertiserId" = $1
             AND ($2::"AssetType" IS NULL OR "type" = $2)
             AND ($3::"AssetStatus" IS NULL OR status = $3)
           ORDER BY "createdAt" DESC
           LIMIT $4"#,
    )
    .bind(&ctx.advertiser.id)
    .bind(q.r#type)
    .bind(q.status)
    .bind(limit)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "assets": rows })))
}

pub async fn create_text(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<CreateTextAssetInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;
    // Auto-approve text assets — they go through brand-safety only once the
    // ad they're linked to is submitted for review.
    let asset = sqlx::query_as::<_, Asset>(
        r#"INSERT INTO asset
             (id, "advertiserId", "type", status, "textValue", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, 'APPROVED', $4, NOW(), NOW())
           RETURNING *"#,
    )
    .bind(helpers::cuid())
    .bind(&ctx.advertiser.id)
    .bind(input.r#type)
    .bind(input.text_value.trim())
    .fetch_one(&state.db)
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "asset": asset }))))
}

pub async fn create_file(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Json(input): Json<CreateFileAssetInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    input.validate()?;
    let asset = sqlx::query_as::<_, Asset>(
        r#"INSERT INTO asset
             (id, "advertiserId", "type", status,
              "fileUrl", "fileMimeType", "fileBytes",
              width, height, "durationMs", "aspectRatio",
              "gatedByContract", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, 'PENDING_REVIEW',
                   $4, $5, $6,
                   $7, $8, $9, $10,
                   $11, NOW(), NOW())
           RETURNING *"#,
    )
    .bind(helpers::cuid())
    .bind(&ctx.advertiser.id)
    .bind(input.r#type)
    .bind(&input.file_url)
    .bind(input.file_mime_type.as_deref())
    .bind(input.file_bytes)
    .bind(input.width)
    .bind(input.height)
    .bind(input.duration_ms)
    .bind(input.aspect_ratio.as_deref())
    .bind(input.gated_by_contract.as_deref())
    .fetch_one(&state.db)
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "asset": asset }))))
}

pub async fn delete_asset(
    State(state): State<AppState>,
    ctx: AdvertiserCtx,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let owned: Option<String> = sqlx::query_scalar(
        r#"SELECT id FROM asset WHERE id = $1 AND "advertiserId" = $2"#,
    )
    .bind(&id)
    .bind(&ctx.advertiser.id)
    .fetch_optional(&state.db)
    .await?;
    if owned.is_none() {
        return Err(AppError::NotFound);
    }
    // Soft-archive rather than hard-delete so historical Ads keep their
    // assets visible in reports. The link rows stay valid; the FE filters
    // ARCHIVED out of the library picker.
    sqlx::query(r#"UPDATE asset SET status = 'ARCHIVED', "updatedAt" = NOW() WHERE id = $1"#)
        .bind(&id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

/// Stub for S3/CloudFront direct-upload presigning. Returns a 501 today so
/// the FE can wire its upload UI behind a feature flag while the bucket is
/// being provisioned. When the bucket lands, implement this by signing a
/// PUT URL scoped to `assets/<advertiserId>/<uuid>/<filename>`.
pub async fn presign_upload(
    State(_state): State<AppState>,
    _ctx: AdvertiserCtx,
    Json(input): Json<PresignUploadInput>,
) -> AppResult<Json<Value>> {
    input.validate()?;
    Err(AppError::Internal("asset upload presigning not yet configured".to_string()))
}
